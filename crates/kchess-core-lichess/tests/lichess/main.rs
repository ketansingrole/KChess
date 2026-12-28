#![allow(
    clippy::disallowed_types,
    reason = "Lichess answers JSON; its tests write it so"
)]

use kchess_core_testkit::lichess_http as fixtures;

mod support {
    use std::sync::Arc;

    use kchess_core_lichess::lichess::accounts::Lichess;
    pub use kchess_core_testkit::waits::until;

    use crate::fixtures::{MemoryStore, MemoryTokens, Recording, lichess_service};

    pub fn alice_service(base: &str) -> Arc<Lichess> {
        lichess_service(
            base,
            &Arc::new(Recording::default()),
            MemoryStore::with_accounts(&[("Alice", true)]),
            MemoryTokens::with(&[("Alice", "lip_alice")]),
        )
    }

    pub fn signed_out_service(base: &str, host: &Arc<Recording>) -> Arc<Lichess> {
        lichess_service(
            base,
            host,
            MemoryStore::with_accounts(&[]),
            MemoryTokens::with(&[]),
        )
    }

    pub mod wire {
        kchess_core_testkit::wire_recordings!();
    }
}

mod lichess_accounts;
mod lichess_bad_networks;
mod lichess_client;
mod lichess_dropped_export;
mod lichess_dropped_sync;
mod lichess_fide;
mod lichess_lookups;
mod lichess_oauth;
mod lichess_online;
mod lichess_pictures;
mod lichess_play;
mod lichess_policy;
mod lichess_puzzles;
mod lichess_returns;
mod lichess_reviews;
mod lichess_sends;
mod lichess_small_lists;
mod lichess_social;
mod lichess_studies;
mod lichess_teams;
mod lichess_tournaments;
mod lichess_watch;
mod lichess_watch_games;
mod lichess_watch_reopens;
