#![allow(
    clippy::disallowed_types,
    reason = "Lichess answers JSON; its tests write it so"
)]

use kchess_core_testkit::lichess_http as fixtures;

mod support {
    pub use kchess_core_testkit::waits::until;

    pub mod wire {
        kchess_core_testkit::wire_recordings!();
    }
}

mod lichess_accounts;
mod lichess_bad_networks;
mod lichess_client;
mod lichess_dropped_sync;
mod lichess_fide;
mod lichess_lookups;
mod lichess_oauth;
mod lichess_online;
mod lichess_pictures;
mod lichess_play;
mod lichess_policy;
mod lichess_puzzles;
mod lichess_reviews;
mod lichess_social;
mod lichess_studies;
mod lichess_teams;
mod lichess_tournaments;
mod lichess_watch;
mod lichess_watch_games;
