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

pub mod chart;
pub mod contrast;
pub mod dates;
pub mod dialog_size;
pub mod direction;
pub mod gallery;
#[cfg(target_os = "linux")]
mod gsettings;
pub mod keys;
pub mod locale;
pub mod motion;
pub mod name_dialog;
pub mod notice;
pub mod quick_pick;
pub mod relabel;
pub mod space;
pub mod text;
pub mod text_scale;
pub mod theme;
pub mod widgets;

use gpui_kit::component::Icon;
use gpui_kit::{App, Context, Global, Window};
use kchess_contracts::Level;

#[derive(Clone, Copy)]
pub struct Logger(pub fn(Level, &str, &str));

impl Global for Logger {}

pub fn icon(name: &'static str) -> Icon {
    Icon::empty().path(format!("icons/{}.svg", direction::mirrored_icon_name(name)))
}

pub fn with_window<V: 'static>(
    cx: &mut Context<V>,
    f: impl FnOnce(&mut V, &mut Window, &mut Context<V>) + 'static,
) {
    let view = cx.weak_entity();
    let id = cx.entity_id();
    let mut f = Some(f);
    let mut run = move |cx: &mut App| {
        cx.with_window(id, |window, cx| {
            if let Some(f) = f.take() {
                view.update(cx, |view, cx| f(view, window, cx)).ok();
            }
        })
    };
    cx.defer(move |cx| {
        if run(cx).is_none() {
            cx.defer(move |cx| {
                run(cx);
            });
        }
    });
}

pub(crate) fn log(cx: &App, level: Level, scope: &str, message: &str) {
    match cx.try_global::<Logger>() {
        Some(Logger(write)) => write(level, scope, message),
        None => {
            use std::io::Write as _;
            let _ = writeln!(std::io::stderr(), "{} [{scope}] {message}", level.name());
        }
    }
}
