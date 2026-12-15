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
    reason = "a call's arguments and answer travel as JSON frames, typed by `request` (kchess_contracts::api)"
)]
pub(crate) mod client;
pub mod discovery;
pub mod events;
#[expect(
    clippy::disallowed_types,
    reason = "`call` by name carries JSON for the plumbing in core.rs; typed calls go through `request`"
)]
pub(crate) mod handle;
#[cfg(feature = "test-support")]
pub mod launched;
pub mod layout;
#[expect(
    clippy::disallowed_types,
    reason = "the socket's frames are JSON: a call's arguments, its answer and an event's payload"
)]
pub mod protocol;
pub mod runtime;
pub mod transport;

pub use client::{
    Client, ClientEvent, ConnectError, Hello, Start, connect_or_start, connect_or_start_within,
};
pub use events::{Events, QUEUED_EVENTS};
pub use handle::{
    Answer, BoxFuture, CORE_STACK, CoreHandle, Embed, Embedding, InProcessCore, Log, Mode, Options,
    core_runtime,
};
pub use layout::Layout;
pub use protocol::Capability;
