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

pub mod ai;
pub mod analysis;
pub mod assets;
pub mod board;
pub mod broadcast_push;
pub mod engine_view;
pub mod export;
pub mod game;
pub mod game_image;
pub mod game_pdf;
pub mod game_rows;
pub mod live_game;
pub mod notation;
pub mod own_pictures;
pub mod position_engine;
pub mod puzzle_board;
#[cfg(any(test, feature = "test-support"))]
#[allow(clippy::unwrap_used, clippy::expect_used)]
pub mod testing;
pub mod widgets;

use kchess_ui_audio::space_talks;
pub use kchess_ui_audio::{SpaceTalks, microphone, sound, speech, voice};

use kchess_ui::{dates, theme};
use kchess_ui_app::{accounts, core, loading, log, network, played, quit, settings};

pub use actions::*;

#[expect(
    clippy::disallowed_types,
    reason = "GPUI builds an action from its JSON in a keymap (Action::build)"
)]
mod actions {
    gpui_kit::actions!(kchess, [ToggleZen, FlipBoard, ToggleSound]);
}
