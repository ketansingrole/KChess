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

pub mod engine_setup;
pub mod interface_zoom;
pub mod link;
pub mod page;
pub mod part;
pub mod play_layout;
mod returns;
pub mod sections;
pub mod shell;
pub mod size_class;
pub mod swipe;
pub mod window_state;

use kchess_ui::widgets;

#[cfg(any(test, feature = "test-support"))]
#[allow(clippy::unwrap_used, clippy::expect_used)]
pub mod testing;

#[cfg(test)]
mod tests;
