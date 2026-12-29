#![cfg_attr(not(test), deny(clippy::unwrap_used, clippy::expect_used))]
#![warn(unreachable_pub)]
#![cfg_attr(not(test), warn(clippy::too_many_lines))]
#![allow(
    clippy::disallowed_types,
    reason = "the core reads Lichess and Chess.com, and keeps the profile, as JSON; what it answers is typed by `core_api!`"
)]

use kchess_hack as _;

pub(crate) mod ai;
mod background;
pub(crate) mod core;
pub(crate) mod downloads;
pub(crate) mod facade;
pub(crate) mod leftovers;
pub(crate) mod own_pictures;
pub mod puzzles;
pub(crate) mod themes;

#[cfg(test)]
use kchess_core_base::test_host;
pub(crate) use kchess_core_base::{
    admission, capabilities, connectivity, download, ids, jobs, panics, secrets, sources, zst,
};
pub use kchess_core_base::{
    connection, host, loopback, net, power, profile_lock, record, tasks, time,
};

pub(crate) use kchess_core_chesscom::chesscom;
pub(crate) use kchess_core_engine::{engine, human_model};
pub(crate) use kchess_core_gamedb::gamedb;
pub(crate) use kchess_core_lichess::lichess;
pub(crate) use kchess_core_store::{store, tablebase, usage};
pub(crate) use kchess_core_voice::voice;

pub use crate::core::Core;
pub use host::{Config, Host, Level, TestSwitches, TestVoiceModel};
