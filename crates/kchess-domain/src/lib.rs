#![cfg_attr(not(test), deny(clippy::unwrap_used, clippy::expect_used))]
#![warn(unreachable_pub)]
#![cfg_attr(not(test), warn(clippy::too_many_lines))]
#![allow(
    clippy::disallowed_types,
    reason = "the domain reads stored documents and the rules corpus as JSON"
)]

use kchess_hack as _;

pub mod aloud;
pub mod between;
pub mod calendar;
pub mod chesscom;
pub mod coach;
pub mod color;
pub mod decode;
pub mod editor;
pub(crate) mod embedded;
pub mod gamedb;
pub mod games;
pub mod js;
pub mod keyed;
pub mod library;
pub mod links;
pub mod looks;
pub mod material;
pub mod misc;
pub mod named;
pub mod online_game;
pub mod pasted;
pub mod perf;
pub mod pgn;
pub mod position;
pub mod puzzle;
pub mod records;
pub mod refusal;
pub mod replay;
pub mod result;
pub mod review;
pub mod rules;
pub mod said;
pub mod squares;
pub mod tactics;
pub mod theme;
pub mod time_control;
pub mod time_use;
pub mod trainer;
pub mod training;
pub mod tree;
pub mod variant;
pub mod voice;
pub mod watch_chat;
mod wire;
