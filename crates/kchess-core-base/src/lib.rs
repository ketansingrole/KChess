#![cfg_attr(not(test), deny(clippy::unwrap_used, clippy::expect_used))]
#![warn(unreachable_pub)]
#![cfg_attr(not(test), warn(clippy::too_many_lines))]
#![allow(
    clippy::disallowed_types,
    reason = "the core reads Lichess and Chess.com, and keeps the profile, as JSON; what it answers is typed by `core_api!`"
)]

use kchess_hack as _;

pub mod admission;
pub mod archive;
pub mod cache;
pub mod capabilities;
pub mod connection;
pub mod connectivity;
pub mod decode;
pub mod disk;
pub mod download;
pub mod external_engine;
pub mod host;
pub mod ids;
pub mod jobs;
pub mod loopback;
pub mod meter;
pub mod net;
pub mod panics;
pub mod power;
pub mod process;
pub mod profile_lock;
pub mod record;
pub mod retry;
pub mod secrets;
#[cfg(test)]
mod source_scan;
pub use kchess_upstream::sources;
pub mod tasks;
#[cfg(any(test, feature = "test-support"))]
pub mod test_host;
pub mod time;
pub mod zst;
