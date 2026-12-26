#![cfg_attr(not(test), deny(clippy::unwrap_used, clippy::expect_used))]
#![cfg_attr(not(test), warn(clippy::too_many_lines))]
#![warn(unreachable_pub)]
#![cfg_attr(
    test,
    allow(
        clippy::disallowed_types,
        reason = "tests write their fixtures as JSON"
    )
)]

use kchess_hack as _;

pub mod accounts;
pub mod background;
pub mod board_size;
pub mod core;
pub mod crashes;
pub mod file_prompt;
#[cfg(any(test, feature = "test-support"))]
pub mod fixtures;
mod follow;
pub mod interface_language;
#[cfg(any(test, feature = "test-support"))]
mod jitter;
pub mod jobs;
pub mod lichess_engines;
pub mod live;
pub mod loading;
pub mod log;
pub mod main_window;
pub mod network;
pub mod notifications;
pub mod online_game;
pub mod played;
pub mod prefs;
pub mod quit;
pub mod reviews;
pub mod runs;
pub mod saves;
#[cfg(any(test, feature = "test-support"))]
#[allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::disallowed_types,
    reason = "test code other crates' tests build too; it records each call's arguments as JSON"
)]
pub mod scripted;
pub mod setting_notice;
pub mod settings;
pub mod slow_calls;
pub mod studies;
pub mod timer;
pub(crate) mod writer;

#[cfg(any(test, feature = "test-support"))]
#[allow(
    clippy::unwrap_used,
    clippy::expect_used,
    reason = "test code other crates' tests build too"
)]
pub mod tests;
