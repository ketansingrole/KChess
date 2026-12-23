#![cfg_attr(not(test), deny(clippy::unwrap_used, clippy::expect_used))]
#![warn(unreachable_pub)]

use kchess_hack as _;

pub mod human_model;
pub mod sources;
pub mod stockfish;
pub mod tablebases;
