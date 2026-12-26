use kchess_contracts::CoreEvent;
use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use serde::Deserialize;
use serde_json::{Value, json};

use crate::lichess::decode::{Loose, Object, object};

use crate::host::Host;
use kchess_contracts::error::{CoreError, Result as CoreResult};
pub use kchess_domain::records::challenge::{
    ChallengeEvent, ChallengeInfo, PlayerRef, TimeControl, read_challenge_event,
};

const LIVE_TTL_MS: i64 = 30 * 60_000;
const CORRESPONDENCE_TTL_MS: i64 = 14 * 86_400_000;
pub(crate) const MAX_CHALLENGES: usize = 50;

pub struct ChallengeInbox {
    entries: Mutex<Vec<ChallengeInfo>>,
    shown: Mutex<Vec<String>>,
    heard: Mutex<HashMap<String, Vec<String>>>,
    host: Arc<dyn Host>,
    now: Arc<dyn Fn() -> i64 + Send + Sync>,
}

use crate::tasks::lock;

impl ChallengeInbox {
    pub(crate) fn new(
        host: Arc<dyn Host>,
        now: Arc<dyn Fn() -> i64 + Send + Sync>,
    ) -> ChallengeInbox {
        ChallengeInbox {
            entries: Mutex::new(Vec::new()),
            shown: Mutex::new(Vec::new()),
            heard: Mutex::new(HashMap::new()),
            host,
            now,
        }
    }

    pub fn list(&self) -> Vec<ChallengeInfo> {
        let mut entries = lock(&self.entries);
        self.prune(&mut entries);
        sorted(&entries)
    }

    pub fn get(&self, id: &str) -> Option<ChallengeInfo> {
        let mut entries = lock(&self.entries);
        self.prune(&mut entries);
        entries.iter().find(|info| info.id == id).cloned()
    }

    pub(crate) fn ingest(&self, account: &str, raw: &Value) -> Option<ChallengeInfo> {
        let now = (self.now)();
        let event = read_challenge_event(account, raw, now)?;
        let mut entries = lock(&self.entries);
        let position = entries.iter().position(|info| info.id == event.info.id);
        let fresh = if event.kind == "challenge" {
            let known_time = position.map(|at| entries[at].received_at);
            let mut info = event.info.clone();
            match position {
                Some(at) => {
                    if let Some(time) = known_time {
                        info.received_at = time;
                    }
                    entries[at] = info;
                }
                None => entries.push(info),
            }
            while entries.len() > MAX_CHALLENGES {
                entries.remove(0);
            }
            known_time.is_none()
                && event.info.direction == kchess_contracts::types::ChallengeDirection::In
        } else {
            entries.retain(|info| info.id != event.info.id);
            lock(&self.shown).retain(|id| *id != event.info.id);
            false
        };
        self.heard(&event.info.id);
        self.emit(&entries);
        fresh.then_some(event.info)
    }

    pub(crate) fn sync(&self, account: &str, listed: &Value) -> Option<Vec<ChallengeInfo>> {
        let now = (self.now)();
        let listed: Listing = object(listed)?;
        let mut read = Vec::new();
        for item in listed.incoming.iter().chain(&listed.outgoing) {
            if let Some(event) = read_challenge_event(account, &as_event(item), now) {
                read.push(event.info);
            }
        }
        let mut entries = lock(&self.entries);
        let heard = lock(&self.heard)
            .get(&account.to_lowercase())
            .cloned()
            .unwrap_or_default();
        read.retain(|info| !heard.contains(&info.id));
        let listed_ids: Vec<String> = read.iter().map(|info| info.id.clone()).collect();
        let before = entries.clone();
        let mut fresh = Vec::new();
        for mut info in read {
            match entries.iter().position(|known| known.id == info.id) {
                Some(at) => {
                    info.received_at = entries[at].received_at;
                    entries[at] = info;
                }
                None => {
                    if info.direction == kchess_contracts::types::ChallengeDirection::In {
                        fresh.push(info.clone());
                    }
                    entries.push(info);
                }
            }
        }
        let mut shown = lock(&self.shown);
        entries.retain(|info| {
            !info.account.eq_ignore_ascii_case(account)
                || listed_ids.contains(&info.id)
                || shown.contains(&info.id)
                || heard.contains(&info.id)
        });
        shown.retain(|id| entries.iter().any(|info| info.id == *id));
        drop(shown);
        while entries.len() > MAX_CHALLENGES {
            entries.remove(0);
        }
        if *entries != before {
            self.emit(&entries);
        }
        Some(fresh)
    }

    pub fn shown(&self, account: &str, raw: &Value) -> CoreResult<ChallengeInfo> {
        let shown: ShownChallenge = object(raw).unwrap_or_default();
        let gone = match shown.status.0.as_deref().unwrap_or("") {
            "created" | "offline" => None,
            "accepted" => Some(kchess_contracts::said::THAT_CHALLENGE_WAS_ALREADY_ACCEPTED),
            "declined" => Some(kchess_contracts::said::THAT_CHALLENGE_WAS_DECLINED),
            "canceled" => Some(kchess_contracts::said::THAT_CHALLENGE_WAS_WITHDRAWN),
            _ => Some(kchess_contracts::said::THAT_CHALLENGE_IS_NO_LONGER_OPEN),
        };
        if let Some(message) = gone {
            return Err(CoreError::new(message));
        }
        let ours = |user: &Option<Object<UserId>>| {
            user.as_ref()
                .and_then(|user| user.0.as_ref())
                .and_then(|user| user.id.0.as_deref())
                .is_some_and(|id| id.eq_ignore_ascii_case(account))
        };
        let named = shown.dest_user.is_some();
        if named && !ours(&shown.dest_user) && !ours(&shown.challenger) {
            return Err(CoreError::new(
                kchess_contracts::said::that_challenge_is_for_another_player_not(
                    account.to_string(),
                ),
            ));
        }
        let event = as_event(raw);
        let Some(read) = read_challenge_event(account, &event, (self.now)()) else {
            return Err(CoreError::new(
                kchess_contracts::said::LICHESS_SENT_A_CHALLENGE_KCHESS_CANNOT_READ,
            ));
        };
        {
            let mut shown = lock(&self.shown);
            if !shown.contains(&read.info.id) {
                shown.push(read.info.id.clone());
            }
        }
        self.ingest(account, &event);
        Ok(self.get(&read.info.id).unwrap_or(read.info))
    }

    pub fn remove(&self, id: &str) {
        let mut entries = lock(&self.entries);
        let before = entries.len();
        entries.retain(|info| info.id != id);
        lock(&self.shown).retain(|shown| shown != id);
        self.heard(id);
        if entries.len() != before {
            self.emit(&entries);
        }
    }

    pub(crate) fn listing_started(&self, account: &str) {
        lock(&self.heard).insert(account.to_lowercase(), Vec::new());
    }

    pub(crate) fn listing_ended(&self, account: &str) {
        lock(&self.heard).remove(&account.to_lowercase());
    }

    fn heard(&self, id: &str) {
        for ids in lock(&self.heard).values_mut() {
            if !ids.iter().any(|known| known == id) {
                ids.push(id.to_string());
            }
        }
    }

    pub fn forget(&self, account: &str) {
        let mut entries = lock(&self.entries);
        let before = entries.len();
        entries.retain(|info| !info.account.eq_ignore_ascii_case(account));
        lock(&self.shown).retain(|id| entries.iter().any(|info| info.id == *id));
        if entries.len() != before {
            self.emit(&entries);
        }
    }

    fn prune(&self, entries: &mut Vec<ChallengeInfo>) {
        let now = (self.now)();
        entries.retain(|info| {
            let ttl = match info.time_control {
                TimeControl::Clock { .. } => LIVE_TTL_MS,
                _ => CORRESPONDENCE_TTL_MS,
            };
            now - info.received_at <= ttl
        });
    }

    fn emit(&self, entries: &[ChallengeInfo]) {
        self.host.emit(CoreEvent::ChallengesUpdate(sorted(entries)));
    }
}

#[derive(Deserialize)]
struct Listing {
    #[serde(rename = "in")]
    incoming: Vec<Value>,
    #[serde(rename = "out")]
    outgoing: Vec<Value>,
}

#[derive(Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
struct ShownChallenge {
    status: Loose<String>,
    dest_user: Option<Object<UserId>>,
    challenger: Option<Object<UserId>>,
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct UserId {
    id: Loose<String>,
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct ChallengeSpeed {
    speed: Loose<String>,
}

fn as_event(challenge: &Value) -> Value {
    let speed: ChallengeSpeed = object(challenge).unwrap_or_default();
    let board = !matches!(
        speed.speed.0.as_deref().unwrap_or(""),
        "bullet" | "ultraBullet"
    );
    json!({ "type": "challenge", "challenge": challenge, "compat": { "board": board } })
}

fn sorted(entries: &[ChallengeInfo]) -> Vec<ChallengeInfo> {
    let mut list = entries.to_vec();
    list.sort_by_key(|a| std::cmp::Reverse(a.received_at));
    list
}

#[cfg(test)]
mod tests {
    use super::*;

    use crate::test_host::TestHost;

    fn challenge(overrides: Value) -> Value {
        let mut challenge = json!({
            "id": "AbCd1234",
            "status": "created",
            "challenger": { "id": "bob", "name": "Bob", "rating": 1700 },
            "destUser": { "id": "alice", "name": "Alice", "rating": 1650 },
            "variant": { "key": "standard", "name": "Standard" },
            "rated": true,
            "speed": "rapid",
            "timeControl": { "type": "clock", "limit": 600, "increment": 5 },
            "color": "white",
        });
        for (key, value) in overrides.as_object().cloned().unwrap_or_default() {
            challenge[key] = value;
        }
        json!({ "type": "challenge", "challenge": challenge, "compat": { "board": true } })
    }

    #[test]
    fn a_challenge_opened_by_its_link_outlives_a_listing_without_it() {
        let host = TestHost::new();
        let inbox = ChallengeInbox::new(Arc::clone(&host) as Arc<dyn Host>, Arc::new(|| 1_000));
        let raw = challenge(json!({ "id": "Link1234" }))["challenge"].clone();
        inbox.shown("Alice", &raw).unwrap();
        inbox
            .sync("Alice", &json!({ "in": [], "out": [] }))
            .unwrap();
        assert!(inbox.get("Link1234").is_some(), "the listing dropped it");
        inbox.remove("Link1234");
        inbox.ingest("Alice", &challenge(json!({ "id": "Link1234" })));
        inbox
            .sync("Alice", &json!({ "in": [], "out": [] }))
            .unwrap();
        assert!(inbox.get("Link1234").is_none());
    }

    #[test]
    fn a_listing_keeps_what_changed_after_it_was_asked_for() {
        let host = TestHost::new();
        let inbox = ChallengeInbox::new(Arc::clone(&host) as Arc<dyn Host>, Arc::new(|| 1_000));
        let raw = |id: &str| challenge(json!({ "id": id }))["challenge"].clone();
        inbox.ingest("Alice", &challenge(json!({ "id": "Gone1234" })));
        inbox.ingest("Alice", &challenge(json!({ "id": "Took1234" })));
        inbox.listing_started("Alice");
        let listed = json!({ "in": [raw("Gone1234"), raw("Took1234")], "out": [] });
        inbox.ingest("Alice", &challenge(json!({ "id": "Late1234" })));
        inbox.ingest(
            "Alice",
            &json!({ "type": "challengeCanceled", "challenge": raw("Gone1234") }),
        );
        inbox.remove("Took1234");
        assert!(inbox.sync("Alice", &listed).unwrap().is_empty());
        inbox.listing_ended("Alice");
        let ids: Vec<String> = inbox.list().into_iter().map(|info| info.id).collect();
        assert_eq!(ids, ["Late1234"]);
        inbox.listing_started("Alice");
        inbox
            .sync("Alice", &json!({ "in": [], "out": [] }))
            .unwrap();
        inbox.listing_ended("Alice");
        assert!(inbox.list().is_empty());
    }
}
