use serde::{Deserialize, Serialize};
use serde_json::{Number, Value};

use crate::decode::{Loose, Object, object, present};
use crate::js::within;
use crate::named::Named;
use crate::perf::Speed;
use crate::variant::Variant;

crate::wire_enum!(#[doc = "Which color the challenger requests."] ChallengeColor, CHALLENGE_COLORS {
    Random = "random",
    White = "white",
    Black = "black",
});

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct OnlineOptions {
    pub minutes: u32,
    pub increment: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub days: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub variant: Option<crate::variant::Variant>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fen: Option<String>,
    pub color: ChallengeColor,
    pub rated: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub target: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub account: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ai_level: Option<u8>,
}

fn is_game_id(text: &str) -> bool {
    (8..=12).contains(&text.len()) && text.bytes().all(|byte| byte.is_ascii_alphanumeric())
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct PlayerRef {
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rating: Option<Number>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub provisional: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub online: Option<bool>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(tag = "type", rename_all = "lowercase")]
pub enum TimeControl {
    Clock { limit: Number, increment: Number },
    Correspondence { days: Number },
    Unlimited,
}

crate::union!(
    ChallengeDirection {
        In = "in",
        Out = "out",
    }
);

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct ChallengeInfo {
    pub id: String,
    pub account: String,
    pub direction: ChallengeDirection,
    pub opponent: PlayerRef,
    pub variant: Named<Variant>,
    pub variant_name: String,
    pub rated: bool,
    pub speed: Named<Speed>,
    pub time_control: TimeControl,
    pub color: ChallengeColor,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rematch_of: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub initial_fen: Option<String>,
    pub playable: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub problem: Option<crate::said::Said>,
    pub received_at: i64,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct ChallengeEvent {
    pub kind: String,
    pub info: ChallengeInfo,
}

fn if_present<T, U>(value: Option<T>, check: impl FnOnce(T) -> Option<U>) -> Option<Option<U>> {
    match value {
        None => Some(None),
        Some(value) => check(value).map(Some),
    }
}

fn non_negative(number: Number) -> Option<Number> {
    number.as_f64().filter(|n| *n >= 0.0)?;
    Some(number)
}

#[derive(Deserialize)]
struct StreamEvent {
    #[serde(rename = "type")]
    kind: String,
    challenge: Object<StreamChallenge>,
    #[serde(default, deserialize_with = "present")]
    compat: Option<Object<Compat>>,
}

#[derive(Deserialize)]
struct Compat {
    #[serde(default, deserialize_with = "present")]
    board: Option<bool>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct StreamChallenge {
    id: String,
    #[serde(default, deserialize_with = "present")]
    status: Option<String>,
    #[serde(deserialize_with = "Option::deserialize")]
    challenger: Option<Object<StreamUser>>,
    #[serde(deserialize_with = "Option::deserialize")]
    dest_user: Option<Object<StreamUser>>,
    variant: Object<StreamVariant>,
    rated: bool,
    speed: String,
    time_control: Object<StreamTimeControl>,
    #[serde(default, deserialize_with = "present")]
    color: Option<String>,
    #[serde(default, deserialize_with = "present")]
    direction: Option<String>,
    #[serde(default, deserialize_with = "present")]
    initial_fen: Option<String>,
    #[serde(default, deserialize_with = "present")]
    rematch_of: Option<String>,
}

#[derive(Deserialize)]
struct StreamUser {
    id: String,
    name: String,
    #[serde(default, deserialize_with = "present")]
    rating: Option<Number>,
    #[serde(default)]
    title: Option<String>,
    #[serde(default, deserialize_with = "present")]
    provisional: Option<bool>,
    #[serde(default, deserialize_with = "present")]
    online: Option<bool>,
}

#[derive(Deserialize)]
struct StreamVariant {
    key: String,
    #[serde(default, deserialize_with = "present")]
    name: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct StreamTimeControl {
    #[serde(rename = "type")]
    kind: String,
    #[serde(default, deserialize_with = "present")]
    limit: Option<Loose<Number>>,
    #[serde(default, deserialize_with = "present")]
    increment: Option<Loose<Number>>,
    #[serde(default, deserialize_with = "present")]
    days_per_turn: Option<Loose<Number>>,
}

struct User {
    id: String,
    name: String,
    rating: Option<Number>,
    title: Option<String>,
    provisional: Option<bool>,
    online: Option<bool>,
}

fn user(raw: StreamUser) -> Option<User> {
    Some(User {
        id: within(raw.id, 40)?,
        name: within(raw.name, 40)?,
        rating: raw.rating,
        title: if_present(raw.title, |title| within(title, 8))?,
        provisional: raw.provisional,
        online: raw.online,
    })
}

fn nullable_user(raw: Option<Object<StreamUser>>) -> Option<Option<User>> {
    if_present(raw, |Object(raw)| user(raw?))
}

struct Challenge {
    id: String,
    challenger: Option<User>,
    dest_user: Option<User>,
    variant_key: String,
    variant_name: Option<String>,
    rated: bool,
    speed: Named<Speed>,
    time_control: TimeControl,
    color: Option<ChallengeColor>,
    direction: Option<ChallengeDirection>,
    initial_fen: Option<String>,
    rematch_of: Option<String>,
}

fn challenge(raw: StreamChallenge) -> Option<Challenge> {
    let id = Some(raw.id).filter(|id| is_game_id(id))?;
    if_present(raw.status, |status| within(status, 20))?;
    let challenger = nullable_user(raw.challenger)?;
    let dest_user = nullable_user(raw.dest_user)?;
    let variant = raw.variant.0?;
    let variant_key = within(variant.key, 30)?;
    let variant_name = if_present(variant.name, |name| within(name, 40))?;
    let speed = Named::from(within(raw.speed, 20)?.as_str());
    let time_control = time_control(raw.time_control.0?)?;
    let color = if_present(raw.color, |color| ChallengeColor::from_key(&color))?;
    let direction = if_present(raw.direction, |direction| {
        ChallengeDirection::from_key(&direction)
    })?;
    let initial_fen = if_present(raw.initial_fen, |fen| within(fen, 100))?;
    let rematch_of = if_present(raw.rematch_of, |id| Some(id).filter(|id| is_game_id(id)))?;
    Some(Challenge {
        id,
        challenger,
        dest_user,
        variant_key,
        variant_name,
        rated: raw.rated,
        speed,
        time_control,
        color,
        direction,
        initial_fen,
        rematch_of,
    })
}

fn time_control(raw: StreamTimeControl) -> Option<TimeControl> {
    let count = |number: Option<Loose<Number>>| {
        if_present(number, |Loose(number)| non_negative(number?))
            .map(|number| number.unwrap_or_else(|| Number::from(0)))
    };
    match raw.kind.as_str() {
        "clock" => Some(TimeControl::Clock {
            limit: count(raw.limit)?,
            increment: count(raw.increment)?,
        }),
        "correspondence" => Some(TimeControl::Correspondence {
            days: count(raw.days_per_turn)?,
        }),
        "unlimited" => Some(TimeControl::Unlimited),
        _ => None,
    }
}

pub fn read_challenge_event(account: &str, raw: &Value, now: i64) -> Option<ChallengeEvent> {
    let event: StreamEvent = object(raw)?;
    const KINDS: [&str; 3] = ["challenge", "challengeCanceled", "challengeDeclined"];
    if !KINDS.contains(&event.kind.as_str()) {
        return None;
    }
    let kind = event.kind;
    let parsed = challenge(event.challenge.0?)?;
    let board_ok = match event.compat {
        None => true,
        Some(Object(compat)) => compat?.board != Some(false),
    };

    let ours = account.to_lowercase();
    let outgoing = parsed.direction == Some(ChallengeDirection::Out)
        || (parsed.direction.is_none()
            && parsed
                .challenger
                .as_ref()
                .is_some_and(|challenger| challenger.id.to_lowercase() == ours));
    let other = if outgoing {
        parsed.dest_user.as_ref()
    } else {
        parsed.challenger.as_ref()
    };
    let variant_name = parsed
        .variant_name
        .clone()
        .unwrap_or_else(|| parsed.variant_key.clone());
    let variant = Named::<Variant>::from(parsed.variant_key);
    let problem = if variant.played().is_none() {
        Some(crate::said::kchess_cannot_play(&variant_name))
    } else if !board_ok {
        Some(crate::said::lichess_does_not_let_apps_play(
            parsed.speed.to_string(),
        ))
    } else {
        None
    };
    let opponent = PlayerRef {
        name: other
            .map(|user| user.name.clone())
            .unwrap_or_else(|| "Anyone".to_string()),
        rating: other.and_then(|user| user.rating.clone()),
        title: other.and_then(|user| user.title.clone()),
        provisional: other.and_then(|user| user.provisional),
        online: other.and_then(|user| user.online),
    };
    let initial_fen = parsed.initial_fen.clone().filter(|fen| fen != "startpos");
    let info = ChallengeInfo {
        id: parsed.id,
        account: account.to_string(),
        direction: if outgoing {
            ChallengeDirection::Out
        } else {
            ChallengeDirection::In
        },
        opponent,
        variant,
        variant_name,
        rated: parsed.rated,
        speed: parsed.speed,
        time_control: parsed.time_control,
        color: parsed.color.unwrap_or(ChallengeColor::Random),
        rematch_of: parsed.rematch_of,
        initial_fen,
        playable: problem.is_none(),
        problem,
        received_at: now,
    };
    Some(ChallengeEvent { kind, info })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{Number, json};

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
    fn reads_incoming_and_outgoing_challenges_from_either_accounts_point_of_view() {
        let incoming = read_challenge_event("Alice", &challenge(json!({})), 1000).unwrap();
        assert_eq!(incoming.info.direction, ChallengeDirection::In);
        assert_eq!(incoming.info.opponent.name, "Bob");
        assert_eq!(incoming.info.opponent.rating, Some(Number::from(1700)));
        assert_eq!(
            incoming.info.time_control,
            TimeControl::Clock {
                limit: Number::from(600),
                increment: Number::from(5)
            }
        );
        assert!(incoming.info.playable);
        assert_eq!(
            read_challenge_event("Bob", &challenge(json!({})), 1000)
                .unwrap()
                .info
                .direction,
            ChallengeDirection::Out
        );
        assert!(read_challenge_event("Alice", &json!({ "type": "gameStart" }), 0).is_none());
    }

    #[test]
    fn rejects_malformed_events_and_oversized_names() {
        assert!(read_challenge_event("Alice", &challenge(json!({ "id": "../../x" })), 0).is_none());
        let long = "x".repeat(200);
        assert!(
            read_challenge_event(
                "Alice",
                &challenge(json!({ "challenger": { "id": "b", "name": long } })),
                0
            )
            .is_none()
        );
    }

    #[test]
    fn marks_what_kchess_cannot_play() {
        let house = read_challenge_event(
            "Alice",
            &challenge(json!({ "variant": { "key": "crazyhouse", "name": "Crazyhouse" } })),
            0,
        )
        .unwrap()
        .info;
        assert!(
            house.playable,
            "Crazyhouse is played on the board's pockets"
        );
        let unknown = read_challenge_event(
            "Alice",
            &challenge(json!({ "variant": { "key": "bughouse", "name": "Bughouse" } })),
            0,
        )
        .unwrap()
        .info;
        assert!(!unknown.playable);
        assert!(unknown.problem.unwrap().english().contains("Bughouse"));
        let mut bullet = challenge(json!({}));
        bullet["compat"] = json!({ "board": false });
        assert!(
            !read_challenge_event("Alice", &bullet, 0)
                .unwrap()
                .info
                .playable
        );
    }

    fn event_of(overrides: Value) -> Option<ChallengeEvent> {
        read_challenge_event("Alice", &challenge(overrides), 0)
    }

    #[test]
    fn a_challenge_event_is_one_of_three_kinds() {
        for kind in ["challenge", "challengeCanceled", "challengeDeclined"] {
            let mut raw = challenge(json!({}));
            raw["type"] = json!(kind);
            let event = read_challenge_event("Alice", &raw, 0).unwrap();
            assert_eq!(event.kind, kind);
        }
        let mut raw = challenge(json!({}));
        raw["type"] = json!("challengeAccepted");
        assert!(read_challenge_event("Alice", &raw, 0).is_none());
    }

    #[test]
    fn a_game_id_is_eight_to_twelve_letters_and_digits() {
        for id in ["AbCd1234", "AbCd1234Ef56"] {
            assert!(event_of(json!({ "id": id })).is_some(), "{id}");
        }
        for id in ["abcd-fgh", "abc", "AbCd123", "AbCd1234Ef567"] {
            assert!(event_of(json!({ "id": id })).is_none(), "{id}");
        }
        let rematch = |id: &str| event_of(json!({ "rematchOf": id }));
        assert_eq!(
            rematch("AbCd5678").unwrap().info.rematch_of.as_deref(),
            Some("AbCd5678")
        );
        assert!(rematch("abcd-fgh").is_none());
        assert!(rematch("abc").is_none());
    }

    #[test]
    fn every_kind_of_time_control_is_read() {
        let control = |time_control: Value| {
            event_of(json!({ "timeControl": time_control })).map(|event| event.info.time_control)
        };
        assert_eq!(
            control(json!({ "type": "correspondence", "daysPerTurn": 3 })),
            Some(TimeControl::Correspondence {
                days: Number::from(3)
            })
        );
        assert_eq!(
            control(json!({ "type": "correspondence" })),
            Some(TimeControl::Correspondence {
                days: Number::from(0)
            })
        );
        assert_eq!(
            control(json!({ "type": "unlimited" })),
            Some(TimeControl::Unlimited)
        );
        assert_eq!(
            control(json!({ "type": "clock" })),
            Some(TimeControl::Clock {
                limit: Number::from(0),
                increment: Number::from(0)
            })
        );
        assert_eq!(control(json!({ "type": "blitz" })), None);
    }
}
