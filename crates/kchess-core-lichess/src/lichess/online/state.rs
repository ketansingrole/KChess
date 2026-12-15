use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::time::Instant;

use kchess_contracts::types::OnlinePhase;
pub use kchess_contracts::types::{
    ChatLine, OngoingGame, OnlineAction, OnlineOptions, PresenceReport, Resumed, StartResult,
    UserPresence,
};
use tokio::task::JoinHandle;
use tokio_util::sync::CancellationToken;

use super::super::accounts::Lichess;
use super::super::challenges::ChallengeInbox;
use crate::host::Host;
use crate::lichess::stream::Backoff;

pub(crate) type Resuming = futures_util::future::Shared<
    futures_util::future::BoxFuture<'static, kchess_contracts::error::Result<Option<Resumed>>>,
>;

pub(crate) const MAX_RECONNECTS: u32 = 6;
pub(crate) const ONGOING_DEBOUNCE: Duration = Duration::from_millis(750);
pub(crate) const PRESENCE_TTL: Duration = Duration::from_millis(4000);
pub(crate) const PRESENCE_MAX: usize = 100;
pub(crate) const ANNOUNCED_MAX: usize = 200;
pub(crate) static SEEK_REJECTED: kchess_contracts::said::Said =
    kchess_contracts::said::LICHESS_REJECTED_THIS_PUBLIC_SEEK;
pub(crate) static LOST_CONNECTION: kchess_contracts::said::Said =
    kchess_contracts::said::LOST_CONNECTION_CHECK_YOUR_NETWORK;
pub(crate) const SUPERSEDED_WITHIN: Duration = Duration::from_secs(10);
pub(crate) const SUPERSEDED_TIMES: u32 = 2;
pub(crate) const PLAYED_ELSEWHERE: kchess_contracts::said::Said =
    kchess_contracts::said::THIS_GAME_IS_OPEN_ON_ANOTHER_DEVICE;
pub(crate) static LOST_STREAM: kchess_contracts::said::Said =
    kchess_contracts::said::LOST_CONNECTION_RECONNECT_TO_RECOVER;

pub use kchess_contracts::types::Lane;

const FINISHED_KEPT: usize = 64;

pub(crate) struct State {
    pub(crate) controller: Option<Handle>,
    pub(crate) game_controller: Option<Handle>,
    pub(crate) next_handle: u64,
    pub(crate) live: Option<LiveGame>,
    pub(crate) ended: Option<(String, String)>,
    pub(crate) move_in_flight: bool,
    pub(crate) protected_game: String,
    pub(crate) protected_account: String,
    pub(crate) elsewhere: std::collections::BTreeMap<String, u64>,
    pub(crate) elsewhere_changes: u64,
    pub(crate) finished: std::collections::VecDeque<String>,
    pub(crate) recovery_unverified: bool,
    pub(crate) accounts_unchecked: bool,
    pub(crate) current_account: String,
    pub(crate) pending_challenge: Option<String>,
    pub(crate) epoch: u64,
    pub(crate) resume_attempt: u64,
    pub(crate) resuming: Option<(u64, Resuming)>,
    pub(crate) reported:
        kchess_contracts::types::Revised<Option<kchess_contracts::types::OnlineConnection>>,
    pub(crate) game_reported: Option<kchess_contracts::types::OnlineConnection>,
    pub(crate) attach_generation: u64,
    pub(crate) attaching_account: String,
    pub(crate) attaching_game: String,
    pub(crate) queued_game: String,
    pub(crate) arenas: Vec<tokio::time::Instant>,
    pub(crate) arenas_read: u64,
    pub(crate) arenas_applied: u64,
    pub(crate) arenas_expiry: Option<tokio::task::JoinHandle<()>>,
    pub(crate) announced: Vec<String>,
    pub(crate) lobby_account: String,
    pub(crate) watched: Vec<String>,
    pub(crate) streams: std::collections::BTreeMap<String, super::session::AccountStream>,
    pub(crate) watch_established: std::collections::BTreeSet<String>,
    pub(crate) watch_refused: std::collections::BTreeSet<String>,
    pub(crate) ongoing_timer: Option<JoinHandle<()>>,
    pub(crate) rechecks: u64,
    pub(crate) recheck: Option<JoinHandle<()>>,
    pub(crate) presence: Vec<(String, Instant, PresenceReport)>,
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Started {
    OnBoard,
    Opens,
    ListedOnly,
}

pub(crate) fn reports_live_game(phase: OnlinePhase, game_id: &str) -> bool {
    phase == OnlinePhase::Checking || (!game_id.is_empty() && phase != OnlinePhase::Idle)
}

pub(crate) struct LiveGame {
    pub(crate) id: String,
    pub(crate) correspondence: bool,
    pub(crate) plies: Option<u32>,
    pub(crate) full: Option<kchess_domain::online_game::server::ServerEvent>,
    pub(crate) state: Option<kchess_domain::online_game::server::ServerEvent>,
    pub(crate) unconfirmed: bool,
    pub(crate) pending_ply: Option<u32>,
}

impl LiveGame {
    pub(crate) fn replay(
        &self,
        clock: Option<&kchess_domain::online_game::model::ClockReading>,
    ) -> Option<kchess_domain::online_game::server::ServerEvent> {
        use kchess_domain::online_game::server::ServerEvent;
        let Some(ServerEvent::GameFull(full)) = &self.full else {
            return None;
        };
        let mut full = full.clone();
        if let Some(ServerEvent::GameState(state)) = &self.state {
            full.state = Some(state.clone());
        }
        if let (Some(state), Some(clock)) = (&mut full.state, clock) {
            state.wtime = Some(clock.white);
            state.btime = Some(clock.black);
        }
        Some(ServerEvent::GameFull(full))
    }
}

impl State {
    pub(crate) fn attached(&self) -> Option<(Resumed, &LiveGame)> {
        let game = self
            .live
            .as_ref()
            .filter(|game| !game.unconfirmed && game.id == self.protected_game)?;
        let streaming = [&self.controller, &self.game_controller]
            .into_iter()
            .all(|handle| {
                handle
                    .as_ref()
                    .is_some_and(|handle| !handle.token.is_cancelled())
            });
        let connected = self.game_reported.as_ref().is_some_and(|report| {
            matches!(
                report.phase,
                OnlinePhase::Connecting | OnlinePhase::Connected | OnlinePhase::Reconnecting
            ) && report.game_id == game.id
        });
        let verified = !self.recovery_unverified && !self.accounts_unchecked;
        (streaming && connected && verified && self.resuming.is_none()).then(|| {
            let resumed = Resumed {
                id: game.id.clone(),
                account: self.protected_account.clone(),
            };
            (resumed, game)
        })
    }

    pub(crate) fn is_live(&self, id: &str) -> bool {
        self.live.as_ref().is_some_and(|game| game.id == id)
    }

    pub(crate) fn live_id(&self) -> &str {
        self.live.as_ref().map_or("", |game| game.id.as_str())
    }

    pub(crate) fn live_plies(&self, id: &str) -> Option<u32> {
        self.live
            .as_ref()
            .filter(|game| game.id == id)
            .and_then(|game| game.plies)
    }

    pub(crate) fn waiting_for_opponent(&self) -> bool {
        self.live.is_none() && (self.game_controller.is_some() || self.pending_challenge.is_some())
    }

    pub(crate) fn realtime_live(&self) -> bool {
        self.live.as_ref().is_some_and(|game| !game.correspondence)
    }

    pub(crate) fn end_live(&mut self, id: &str) {
        if self.is_live(id) {
            self.live = None;
            self.ended = Some((id.to_string(), self.current_account.clone()));
        }
    }

    pub(crate) fn lane_game(&self, lane: Lane) -> &str {
        if lane == Lane::Game {
            self.live_id()
        } else {
            ""
        }
    }

    pub(crate) fn started(&self, id: &str, correspondence: bool) -> Started {
        if id == self.live_id() {
            Started::OnBoard
        } else if correspondence || self.realtime_live() {
            Started::ListedOnly
        } else {
            Started::Opens
        }
    }

    pub(crate) fn started_elsewhere(&mut self, id: &str) -> bool {
        if id.is_empty() || self.finished.iter().any(|done| done == id) {
            return false;
        }
        self.elsewhere_changes += 1;
        let added = self.elsewhere_changes;
        self.elsewhere.insert(id.to_string(), added).is_none()
    }

    pub(crate) fn finished_elsewhere(&mut self, id: &str) -> bool {
        if id.is_empty() {
            return false;
        }
        self.elsewhere_changes += 1;
        if !self.finished.iter().any(|done| done == id) {
            if self.finished.len() == FINISHED_KEPT {
                self.finished.pop_front();
            }
            self.finished.push_back(id.to_string());
        }
        self.elsewhere.remove(id).is_some()
    }

    pub(crate) fn found_elsewhere(
        &mut self,
        found: std::collections::BTreeSet<String>,
        began: u64,
        complete: bool,
    ) {
        let mut next: std::collections::BTreeMap<String, u64> = self
            .elsewhere
            .iter()
            .filter(|(_, added)| !complete || **added > began)
            .map(|(id, added)| (id.clone(), *added))
            .collect();
        for id in found {
            if !self.finished.iter().any(|done| *done == id) && !next.contains_key(&id) {
                let added = match self.elsewhere.get(&id) {
                    Some(added) => *added,
                    None => {
                        self.elsewhere_changes += 1;
                        self.elsewhere_changes
                    }
                };
                next.insert(id, added);
            }
        }
        self.elsewhere = next;
    }

    pub(crate) fn concerns(&self, id: &str) -> bool {
        self.is_live(id) || self.protected_game == id
    }

    pub(crate) fn stream_ended(&mut self, id: &str, handle_id: u64, finished: bool) {
        if finished && super::ongoing::finished_check(self, handle_id) {
            self.end_live(id);
        }
    }

    pub(crate) fn new() -> State {
        State {
            controller: None,
            game_controller: None,
            next_handle: 0,
            live: None,
            ended: None,
            move_in_flight: false,
            protected_game: String::new(),
            protected_account: String::new(),
            elsewhere: std::collections::BTreeMap::new(),
            elsewhere_changes: 0,
            finished: std::collections::VecDeque::new(),
            recovery_unverified: true,
            accounts_unchecked: false,
            current_account: String::new(),
            pending_challenge: None,
            epoch: 0,
            resume_attempt: 0,
            resuming: None,
            game_reported: None,
            reported: kchess_contracts::types::Revised {
                revision: 0,
                value: None,
            },
            attach_generation: 0,
            attaching_account: String::new(),
            attaching_game: String::new(),
            queued_game: String::new(),
            arenas: Vec::new(),
            arenas_read: 0,
            arenas_applied: 0,
            arenas_expiry: None,
            announced: Vec::new(),
            lobby_account: String::new(),
            watched: Vec::new(),
            streams: std::collections::BTreeMap::new(),
            watch_established: std::collections::BTreeSet::new(),
            watch_refused: std::collections::BTreeSet::new(),
            ongoing_timer: None,
            rechecks: 0,
            recheck: None,
            presence: Vec::new(),
        }
    }
}

#[derive(Clone)]
pub(crate) struct Handle {
    pub(crate) id: u64,
    pub(crate) token: CancellationToken,
}

pub(crate) type StateHook = Arc<dyn Fn(bool, bool) + Send + Sync>;

pub(crate) struct Inner {
    pub(crate) lichess: Arc<Lichess>,
    pub(crate) host: Arc<dyn Host>,
    pub(crate) challenges: ChallengeInbox,
    pub(crate) listing_challenges: Mutex<std::collections::HashSet<String>>,
    pub(crate) state: Mutex<State>,
    pub(crate) backoff: Backoff,
    pub(crate) state_hook: Mutex<Option<StateHook>>,
    pub(crate) state_hook_turn: Mutex<()>,
    pub(crate) assistance_reported: Mutex<Option<kchess_contracts::types::Assistance>>,
    pub(crate) game: Mutex<kchess_domain::online_game::shared::Shared>,
}

#[derive(Clone)]
pub struct OnlineSession {
    pub(crate) inner: Arc<Inner>,
}

pub(crate) use crate::tasks::lock;

pub use kchess_domain::js::number_to_string as js_number;
