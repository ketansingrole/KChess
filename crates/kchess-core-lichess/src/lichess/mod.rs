pub(crate) mod account;
pub mod accounts;
#[doc(hidden)]
pub mod adapters;
pub(crate) mod bulk_pairing;
#[doc(hidden)]
pub mod challenges;
pub mod client;
pub(crate) mod decode;
pub mod external_engine;
pub(crate) mod fide;
pub mod lookups;
pub mod oauth;
pub mod online;
pub mod pictures;
pub(crate) mod play;
pub mod policy;
pub(crate) mod puzzle_draws;
pub mod puzzles;
pub mod reviews;
pub mod services;
pub(crate) mod settle;
pub(crate) mod social;
pub mod stream;
pub mod studies;
pub mod teams;
pub mod tournaments;
pub mod watch;

pub(crate) fn is_lichess_id(text: &str) -> bool {
    text.len() == 8 && text.bytes().all(|byte| byte.is_ascii_alphanumeric())
}

pub(crate) use crate::tasks::aborted;
