#![cfg_attr(not(test), deny(clippy::unwrap_used, clippy::expect_used))]
#![warn(unreachable_pub)]
#![cfg_attr(not(test), warn(clippy::too_many_lines))]
#![allow(
    clippy::disallowed_types,
    reason = "the core reads Lichess and Chess.com, and keeps the profile, as JSON; what it answers is typed by `core_api!`"
)]

use kchess_hack as _;

#[cfg(test)]
use kchess_core_base::test_host;
pub(crate) use kchess_core_base::{
    archive, capabilities, connection, download, external_engine, host, jobs, net, power, process,
    sources, tasks, time,
};

pub(crate) use kchess_core_store::{store, tablebase, usage};

pub mod engine;
pub mod human_model;
