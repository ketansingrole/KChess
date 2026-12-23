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

pub mod microphone;
pub mod sound;
pub mod speech;
pub mod voice;

use gpui_kit::{App, Global};
use kchess_ui::{theme, widgets};
use kchess_ui_app::{core, log, settings, slow_calls};

#[derive(Clone, Copy)]
pub struct SpaceTalks(pub fn(&App) -> bool);

impl Global for SpaceTalks {}

pub fn space_talks(cx: &App) -> bool {
    cx.try_global::<SpaceTalks>()
        .is_some_and(|SpaceTalks(talks)| talks(cx))
}

#[derive(rust_embed::RustEmbed)]
#[folder = "../../apps/gpui/assets"]
#[include = "sounds/**/*.mp3"]
struct Sounds;

fn clip(name: &str) -> Option<std::borrow::Cow<'static, [u8]>> {
    Sounds::get(&format!("sounds/{name}")).map(|file| file.data)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[gpui_kit::test]
    fn space_is_the_voices_only_while_the_app_says_so(cx: &mut gpui_kit::TestAppContext) {
        cx.update(|cx| {
            assert!(!space_talks(cx));
            cx.set_global(SpaceTalks(|_| true));
            assert!(space_talks(cx));
            cx.set_global(SpaceTalks(|_| false));
            assert!(!space_talks(cx));
        });
    }

    #[test]
    fn the_clips_are_embedded() {
        assert!(clip("Move.mp3").is_some());
    }
}
