#![cfg_attr(not(test), deny(clippy::unwrap_used, clippy::expect_used))]
#![warn(unreachable_pub)]
#![cfg_attr(not(test), warn(clippy::too_many_lines))]
#![cfg_attr(
    test,
    allow(
        clippy::disallowed_types,
        reason = "tests write their fixtures as JSON"
    )
)]

use kchess_hack as _;

#[expect(
    clippy::disallowed_types,
    reason = "the typed calls' plumbing: arguments and answers travel as JSON"
)]
mod api;
mod api_puzzles;
#[expect(
    clippy::disallowed_types,
    reason = "the wire check reads what a caller sent as JSON, before it has a type"
)]
pub mod check;
#[expect(
    clippy::disallowed_types,
    reason = "core_api! declares the plumbing that turns JSON into typed calls"
)]
pub mod core_api;
pub mod defaults;
pub mod error;
#[expect(
    clippy::disallowed_types,
    reason = "an event travels as its name and a JSON payload"
)]
pub mod events;
#[expect(
    clippy::disallowed_types,
    reason = "a host request and its reply travel as JSON"
)]
pub mod host;
pub use kchess_domain::said;
pub mod setting_key;
pub mod subscription;
pub mod types;
pub mod voice;
#[expect(
    clippy::disallowed_types,
    reason = "the wire schema is a JSON Schema document, written and read as JSON"
)]
pub mod wire;

pub use core_api::calls;
pub use error::{CoreError, ErrorKind, Level};
pub use events::CoreEvent;
pub use host::{Capability, HostAsk, HostReply, HostRequest};
pub use kchess_domain::perf::{Perf, Speed};
pub use kchess_domain::variant::{Setup, Variant};

pub const USER_AGENT: &str = concat!(
    "KChess/",
    env!("CARGO_PKG_VERSION"),
    " (+https://github.com/ketansingrole/KChess)"
);
