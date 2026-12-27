use kchess_contracts::CoreEvent;
use std::sync::Arc;
use std::time::Duration;

pub use kchess_contracts::types::{
    BroadcastGame, BroadcastRoundPlace, BroadcastRoundRef, BroadcastSummary, BroadcastTourDetail,
    BroadcastUpdate, TvChannel, TvPastGame, WatchClock, WatchFrame, WatchPlayer, WatchState,
    WatchTarget, WatchTargetFields,
};

use crate::host::Host;

pub mod alerts;
mod feed;
pub mod following;
mod games;
mod listings;
mod organise;
mod spectator;

pub(crate) use feed::display_fen;
pub use feed::{
    GameDetails, TvGame, TvMoves, align_tv_moves, broadcast_game, live_game, parse_game_details,
    parse_tv_game, tv_moves, tv_moves_since,
};
#[doc(hidden)]
pub use games::GameStreams;
pub(crate) use listings::game_chat_in;
pub use listings::{
    broadcast_player_games, broadcast_players, broadcast_round, broadcast_summaries,
    broadcast_teams, broadcast_tour, broadcasts, current_game, current_simuls, game_chat,
    live_streamers, official_broadcasts, tv_channel_games, tv_channels, user_broadcasts,
};
pub use organise::{
    broadcast_games, create as create_broadcast, create_round as create_broadcast_round,
    my_rounds as my_broadcast_rounds, push as push_broadcast_round,
    reset_round as reset_broadcast_round, update as update_broadcast,
    update_round as update_broadcast_round,
};
#[doc(hidden)]
pub use spectator::Spectator;

#[doc(hidden)]
pub use kchess_domain::misc::constants::TV_CHANNELS;

const PAST_GAMES: usize = 6;
const MAX_BROADCAST_PGN: usize = 200_000;
const MAX_PGN: usize = 2_000_000;

#[doc(hidden)]
pub trait WatchSink: Send + Sync {
    fn frame(&self, frame: WatchFrame);
    fn state(&self, state: WatchState);
    fn broadcast(&self, update: BroadcastUpdate);
}

#[doc(hidden)]
pub struct HostSink {
    host: Arc<dyn Host>,
    connection: u64,
}

impl HostSink {
    #[doc(hidden)]
    pub fn to(host: Arc<dyn Host>, connection: u64) -> HostSink {
        HostSink { host, connection }
    }

    fn emit(&self, event: CoreEvent) {
        self.host.emit_to(self.connection, event);
    }
}

impl WatchSink for HostSink {
    fn frame(&self, frame: WatchFrame) {
        self.emit(CoreEvent::WatchFrame(Box::new(frame)));
    }

    fn state(&self, state: WatchState) {
        self.emit(CoreEvent::WatchState(state));
    }

    fn broadcast(&self, update: BroadcastUpdate) {
        self.emit(CoreEvent::WatchBroadcast(update));
    }
}

#[derive(Clone)]
pub struct Spectators {
    lichess: Arc<crate::lichess::accounts::Lichess>,
    host: Arc<dyn Host>,
    watches: Arc<std::sync::Mutex<std::collections::BTreeMap<u64, Spectator>>>,
    games: GameStreams,
}

impl Spectators {
    pub(crate) fn new(
        lichess: Arc<crate::lichess::accounts::Lichess>,
        host: Arc<dyn Host>,
    ) -> Spectators {
        Spectators {
            games: GameStreams::new(Arc::clone(&lichess), Arc::clone(&host)),
            lichess,
            host,
            watches: Arc::default(),
        }
    }

    pub fn mine(&self) -> Spectator {
        let connection = crate::connection::current_or_app();
        let mut watches = crate::tasks::lock(&self.watches);
        watches
            .entry(connection)
            .or_insert_with(|| {
                Spectator::new(
                    Arc::clone(&self.lichess),
                    Arc::new(HostSink::to(Arc::clone(&self.host), connection)),
                )
            })
            .clone()
    }

    fn all(&self) -> Vec<Spectator> {
        crate::tasks::lock(&self.watches)
            .values()
            .cloned()
            .collect()
    }

    pub fn games(&self) -> &GameStreams {
        &self.games
    }

    pub fn stop(&self) {
        for spectator in self.all() {
            spectator.stop();
        }
        self.games.stop_all();
    }

    pub fn stop_mine(&self, session: Option<u64>) {
        let connection = crate::connection::current_or_app();
        let spectator = crate::tasks::lock(&self.watches).get(&connection).cloned();
        if let Some(spectator) = spectator {
            match session {
                Some(session) => spectator.stop_session(session),
                None => spectator.stop(),
            }
        }
    }

    pub fn forget(&self, connection: u64) {
        self.games.forget(connection);
        let spectator = crate::tasks::lock(&self.watches).remove(&connection);
        if let Some(spectator) = spectator {
            spectator.stop();
        }
    }
}

#[derive(Clone, Copy, Debug)]
#[doc(hidden)]
pub struct LineUpTiming {
    pub delay: Duration,
    pub attempts: u32,
}

impl Default for LineUpTiming {
    fn default() -> LineUpTiming {
        LineUpTiming {
            delay: Duration::from_secs(5),
            attempts: 4,
        }
    }
}
