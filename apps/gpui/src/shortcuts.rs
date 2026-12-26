use crate::theme::font;
use gpui_kit::component::v_flex;
use gpui_kit::*;
use kchess_ui::dialog_size::DialogSize;
use kchess_ui::direction::h_flex;
use kchess_ui::space;
use kchess_ui::text::{self, Message};

use crate::theme::Palette;
use kchess_ui::keys::keystroke;

pub(crate) use kchess_ui_nav::page::PageKey;

fn rows<A>(keys: &[PageKey<A>]) -> impl Iterator<Item = (Message, String)> + '_ {
    keys.iter()
        .map(|entry| (entry.does, entry.shown.to_string()))
}

pub(crate) fn groups(cx: &App) -> Vec<(Message, Vec<(Message, String)>)> {
    use crate::menu::{self, *};
    use gpui_kit::component::input::{Redo, Undo};

    let keys = |action: &dyn Action| menu::keys(action, cx).unwrap_or_default();
    vec![
        (text::app::APP, app_rows(cx)),
        (
            text::app::BOARDS,
            vec![
                (text::app::PREVIOUS_NEXT_MOVE, "← →".to_string()),
                (text::app::FIRST_LAST_MOVE, text::app::HOME_END.to_string()),
                (text::FLIP_BOARD, keys(&FlipBoard)),
                (
                    text::app::AFTER_TAB_TO_THE_BOARD_MOVE,
                    format!("← ↑ → ↓ {} {}", keystroke("enter"), keystroke("escape")),
                ),
                (text::app::TAKE_BACK_AGAINST_THE_COMPUTER_OR, keys(&Undo)),
                (
                    text::app::SWITCH_SIDES_AGAINST_THE_COMPUTER,
                    "S".to_string(),
                ),
                (text::app::ZEN_MODE_2, keys(&ToggleZen)),
                (text::app::GAME_SOUNDS_OFF_ON, keys(&ToggleSound)),
                (text::app::UNDO_AN_EDIT_ON_THE_ANALYSIS, keys(&Undo)),
                (text::app::REDO_OR_PLAY_MOVES_TAKEN_BACK, keys(&Redo)),
            ],
        ),
        (
            text::PAGE_ANALYSIS,
            std::iter::once((
                text::app::INTO_OUT_OF_A_VARIATION,
                format!("{} {}", keystroke("shift-right"), keystroke("shift-left")),
            ))
            .chain(rows(crate::pages::analysis::KEYS))
            .collect(),
        ),
        (
            text::app::LICHESS_GAMES,
            vec![(
                text::app::CONFIRM_CANCEL_A_CORRESPONDENCE_MOVE,
                format!("{} {}", keystroke("enter"), keystroke("escape")),
            )],
        ),
        (
            text::PAGE_PUZZLES,
            rows(crate::pages::puzzles::KEYS)
                .chain([
                    (text::app::NEXT_PUZZLE_ONCE_ONE_IS_OVER, keystroke("enter")),
                    (
                        text::app::STORM_STREAK_OR_RUSH_AGAIN_ONCE,
                        keystroke("enter"),
                    ),
                    (text::app::NEXT_DUE_MISTAKE_ONCE_ONE_IS, keystroke("enter")),
                    (text::app::NEXT_LESSON_STEP_ONCE_ONE_IS, keystroke("enter")),
                ])
                .collect(),
        ),
        (
            text::app::CHESS_CLOCK,
            rows(crate::pages::local::CLOCK_KEYS).collect(),
        ),
        editor_keys(),
    ]
}

fn app_rows(cx: &App) -> Vec<(Message, String)> {
    use crate::menu::{self, *};
    use gpui_kit::component::input::{Copy, Paste};
    let keys = |action: &dyn Action| menu::keys(action, cx).unwrap_or_default();
    let [first, .., last] = menu::numbered_pages();
    vec![
        (text::app::SEARCH_2, keys(&Search)),
        (text::app::SEARCH_THIS_PAGE, keys(&Find)),
        (text::app::NEW_GAME_STUDY_OR_ANALYSIS, keys(&New)),
        (text::app::RUN_A_COMMAND_2, keys(&Commands)),
        (text::app::OPEN_A_COPIED_GAME_FEN_OR, keys(&Paste)),
        (text::app::COPY_THE_BOARDS_GAME_OR_POSITION, keys(&Copy)),
        (text::PAGE_SETTINGS, keys(&OpenSettings)),
        (text::GO_BACK, keys(&GoBack)),
        (text::GO_FORWARD, keys(&GoForward)),
        (
            text::app::NUMBERED_SIDEBAR_PAGES,
            format!("{} … {}", keys(&GoTo(first)), keys(&GoTo(last))),
        ),
        (text::app::SHOW_HIDE_THE_SIDEBAR, keys(&ToggleSidebar)),
        (text::app::NOTIFICATIONS, keys(&ShowNotifications)),
        (text::app::BACK_TO_THE_LIST, keystroke("escape")),
        (
            text::app::ZOOM_IN_OUT,
            format!("{} {}", keys(&ZoomIn), keys(&ZoomOut)),
        ),
        (text::app::ACTUAL_SIZE_2, keys(&ActualSize)),
        (text::app::KCHESS_HELP, keys(&crate::help::ShowHelp)),
        (
            text::app::KEYBOARD_SHORTCUTS_2,
            menu::all_keys(&ShowShortcuts, cx).join(" "),
        ),
    ]
    .into_iter()
    .chain(crate::primary_menu::SHOWN.then(|| menus_row(&keys)))
    .collect()
}

fn editor_keys() -> (Message, Vec<(Message, String)>) {
    (
        text::PAGE_EDITOR,
        vec![
            (
                text::app::WHITES_KING_QUEEN_ROOK_BISHOP_KNIGHT,
                "K Q R B N P".to_string(),
            ),
            (
                text::app::BLACKS,
                format!("{} … {}", keystroke("shift-k"), keystroke("shift-p")),
            ),
            (text::app::ERASER, "X".to_string()),
            (text::app::POINTER, keystroke("escape")),
        ],
    )
}

pub(crate) fn open(window: &mut Window, cx: &mut App) {
    crate::widgets::open_dialog(window, cx, move |dialog, window, cx| {
        let palette = *cx.global::<Palette>();
        let room = (window.viewport_size().height - px(180.)).max(px(160.));
        dialog
            .title(text::app::KEYBOARD_SHORTCUTS_2)
            .w(DialogSize::Small)
            .child(list(&palette, room, cx))
    });
}

pub(crate) fn hints(palette: &Palette, cx: &App) -> impl IntoElement {
    let actions = [
        text::app::SEARCH_THIS_PAGE,
        text::app::NEW_GAME_STUDY_OR_ANALYSIS,
        text::app::RUN_A_COMMAND_2,
        text::PAGE_SETTINGS,
        text::GO_BACK,
        text::GO_FORWARD,
        text::app::SHOW_HIDE_THE_SIDEBAR,
        text::app::NOTIFICATIONS,
        text::app::ZOOM_IN_OUT,
        text::app::ACTUAL_SIZE_2,
        text::app::KEYBOARD_SHORTCUTS_2,
    ];
    v_flex()
        .id("held-shortcuts")
        .test_support()
        .overflow_y_scroll()
        .border_t_1()
        .border_color(palette.border)
        .p(space::M)
        .gap(space::S)
        .children(
            app_rows(cx)
                .into_iter()
                .filter(|(action, keys)| actions.contains(action) && !keys.is_empty())
                .map(|(action, keys)| shortcut_row(action, &keys, palette)),
        )
}

fn shortcut_row(action: Message, keys: &str, palette: &Palette) -> Div {
    h_flex()
        .justify_between()
        .gap(space::M)
        .text_size(font::BODY)
        .child(action)
        .child(crate::palette::kbd(keys, palette))
}

fn list(palette: &Palette, height: Pixels, cx: &App) -> impl IntoElement {
    v_flex()
        .id("shortcuts")
        .test_support()
        .max_h(height)
        .overflow_y_scroll()
        .gap(space::M)
        .children(groups(cx).into_iter().map(|(heading, rows)| {
            v_flex()
                .gap(space::XS)
                .child(
                    div()
                        .text_size(font::SMALL)
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(palette.text_muted)
                        .child(heading),
                )
                .children(
                    rows.into_iter()
                        .map(|(action, keys)| shortcut_row(action, &keys, palette)),
                )
        }))
}

fn menus_row(key_of: &dyn Fn(&dyn Action) -> String) -> (text::Message, String) {
    use crate::menu::{
        OpenEditMenu, OpenFileMenu, OpenGoMenu, OpenHelpMenu, OpenViewMenu, OpenWindowMenu,
        ShowMenu,
    };
    let menus: [&dyn Action; 7] = [
        &ShowMenu,
        &OpenFileMenu,
        &OpenEditMenu,
        &OpenViewMenu,
        &OpenGoMenu,
        &OpenWindowMenu,
        &OpenHelpMenu,
    ];
    let all: Vec<String> = menus.into_iter().map(key_of).collect();
    (text::app::THE_MENUS_OR_ONE_BY_ITS_LETTER, all.join(" "))
}
