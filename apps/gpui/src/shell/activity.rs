use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::popover::Popover;
use gpui_kit::component::{Sizable as _, v_flex};
use gpui_kit::*;
use kchess_ui::direction::h_flex;
use kchess_ui::space;
use kchess_ui::text;
use kchess_ui::theme::font;
use kchess_ui::theme::icon_size;
use kchess_ui_data::game_db::GameDbHandle;

use crate::assets::icon;
use crate::pages::Page;
use crate::pages::settings::Section;
use crate::theme::Palette;

#[derive(Clone)]
pub(crate) struct Activity {
    pub(crate) id: &'static str,
    pub(crate) icon: &'static str,
    pub(crate) label: String,
    pub(crate) share: Option<f32>,
    pub(crate) open: fn(&mut Window, &mut App),
}

pub(crate) type Shown = Vec<(&'static str, String, Option<u8>)>;

pub(crate) fn shown(activities: &[Activity]) -> Shown {
    activities
        .iter()
        .map(|activity| {
            (
                activity.id,
                activity.label.clone(),
                activity
                    .share
                    .map(|share| (share.clamp(0., 1.) * 100.) as u8),
            )
        })
        .collect()
}

fn open_database(window: &mut Window, cx: &mut App) {
    crate::shell::open(Page::Database, window, cx);
}

fn open_storage(window: &mut Window, cx: &mut App) {
    crate::shell::open_settings(Section::Storage, window, cx);
}

fn open_accounts(window: &mut Window, cx: &mut App) {
    crate::shell::open_settings(Section::Accounts, window, cx);
}

fn open_online(window: &mut Window, cx: &mut App) {
    crate::shell::open(Page::Online, window, cx);
}

fn open_engine(window: &mut Window, cx: &mut App) {
    crate::shell::open_settings(Section::Engine, window, cx);
}

fn review_label(done: usize, total: usize, waiting: usize) -> String {
    let mut label = if total > 0 {
        text::activity_reviewing_move(done.min(total), total)
    } else {
        text::ACTIVITY_REVIEWING.to_string()
    };
    if waiting > 0 {
        label.push_str(" · ");
        label.push_str(&text::activity_waiting(waiting));
    }
    label
}

pub(crate) fn running(cx: &App) -> Vec<Activity> {
    let mut list = Vec::new();
    if let Some(handle) = cx.try_global::<GameDbHandle>() {
        let db = handle.0.read(cx);
        if db.busy(cx) {
            let (share, label) = db.progress_line();
            list.push(Activity {
                id: "activity-games",
                icon: "database",
                label,
                share,
                open: open_database,
            });
        }
    }
    if let Some(handle) = cx.try_global::<crate::puzzle_db::PuzzleDbHandle>() {
        let db = handle.0.read(cx);
        if db.busy(cx) {
            let (share, progress) = db.progress_line();
            list.push(Activity {
                id: "activity-puzzles",
                icon: "puzzle",
                label: text::activity_puzzles(progress),
                share,
                open: open_storage,
            });
        }
    }
    if let Some(handle) = cx.try_global::<kchess_ui_data::downloads::DownloadsHandle>() {
        list.extend(downloads(handle.0.read(cx)));
    }
    if let Some(handle) = cx.try_global::<crate::reviews::ReviewHandle>() {
        let status = &handle.0.read(cx).status;
        if let Some(current) = &status.current {
            list.push(Activity {
                id: "activity-review",
                icon: "microscope",
                label: review_label(current.done, current.total, status.waiting),
                share: (current.total > 0).then_some(current.done as f32 / current.total as f32),
                open: open_engine,
            });
        }
    }
    let accounts = crate::accounts::handle(cx).read(cx);
    {
        if accounts.syncing() {
            list.push(Activity {
                id: "activity-sync",
                icon: "refresh-cw",
                label: text::ACTIVITY_SYNCING_GAMES.to_string(),
                share: None,
                open: open_accounts,
            });
        }
        if accounts.busy {
            list.push(Activity {
                id: "activity-account",
                icon: "user",
                label: text::ACTIVITY_UPDATING_ACCOUNT.to_string(),
                share: None,
                open: open_accounts,
            });
        }
    }
    let online = crate::online::handle(cx).read(cx);
    if online.busy {
        let label = if online.phase() == crate::online::Phase::Seeking {
            text::ACTIVITY_FINDING_OPPONENT
        } else {
            text::ACTIVITY_WAITING_FOR_LICHESS
        };
        list.push(Activity {
            id: "activity-online",
            icon: "globe",
            label: label.to_string(),
            share: None,
            open: open_online,
        });
    }
    list
}

pub(crate) fn item(activities: Vec<Activity>, palette: &Palette) -> impl IntoElement {
    let first = activities[0].label.clone();
    let more = activities.len() - 1;
    let label = if more > 0 {
        text::activity_more(first, more)
    } else {
        first
    };
    let spoken = label.clone();
    let palette = *palette;
    Popover::new("activity")
        .anchor(Anchor::TopRight)
        .trigger(
            Button::new("activity-button")
                .ghost()
                .small()
                .icon(icon("refresh-cw"))
                .loading(true)
                .label(label)
                .max_w(px(280.))
                .accessibility_label(text::activity_named(spoken))
                .tooltip(text::ACTIVITY_SHOW_RUNNING),
        )
        .content(move |_, _, cx| panel(activities.clone(), palette, cx))
}

fn panel(
    activities: Vec<Activity>,
    palette: Palette,
    cx: &mut Context<gpui_kit::component::popover::PopoverState>,
) -> impl IntoElement + use<> {
    v_flex()
        .id("activity-panel")
        .test_support()
        .role(Role::List)
        .aria_label(text::ACTIVITY)
        .w(px(340.))
        .gap(space::M)
        .children(activities.into_iter().enumerate().map(|(index, activity)| {
            let open = activity.open;
            v_flex()
                .id(("activity-row", index))
                .role(Role::ListItem)
                .aria_label(activity.label.clone())
                .gap(space::S_NUDGE)
                .child(
                    h_flex()
                        .gap(space::S)
                        .child(
                            icon(activity.icon)
                                .size(icon_size::MEDIUM)
                                .text_color(palette.text_muted),
                        )
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .text_size(font::BODY)
                                .text_color(palette.text)
                                .child(activity.label.clone()),
                        )
                        .child(
                            Button::new(("activity-show", index))
                                .ghost()
                                .small()
                                .label(text::ACTIVITY_SHOW)
                                .on_click(cx.listener(move |state, _, window, cx| {
                                    state.dismiss(window, cx);
                                    open(window, cx);
                                })),
                        ),
                )
                .child(crate::widgets::progress_bar(
                    ("activity-progress", index),
                    activity.share,
                    &palette,
                ))
        }))
}

pub(crate) fn downloads(downloads: &kchess_ui_data::downloads::Downloads) -> Vec<Activity> {
    let mut list = Vec::new();
    if let Some((share, line)) = downloads.tablebases_line() {
        list.push(Activity {
            id: "activity-tablebases",
            icon: "chess-king",
            label: text::app::endgame_tablebases_line(line),
            share,
            open: open_storage,
        });
    }
    if let Some((share, line)) = downloads.speech_line() {
        list.push(Activity {
            id: "activity-speech",
            icon: "mic",
            label: text::app::speech_model_line(line),
            share,
            open: open_storage,
        });
    }
    if downloads.stockfish() {
        list.push(Activity {
            id: "activity-stockfish",
            icon: "cpu",
            label: text::app::DOWNLOADING_STOCKFISH.to_string(),
            share: None,
            open: open_engine,
        });
    }
    list
}

#[cfg(test)]
mod tests {
    use super::review_label;

    #[test]
    fn a_review_counts_its_moves_and_the_queue() {
        assert_eq!(review_label(12, 40, 0), "Reviewing a game · move 12 of 40");
        assert_eq!(
            review_label(3, 30, 2),
            "Reviewing a game · move 3 of 30 · 2 waiting"
        );
        assert_eq!(review_label(0, 0, 0), "Reviewing a game…");
    }
}
