use futures::future::LocalBoxFuture;
use gpui_kit::component::WindowExt as _;
use gpui_kit::component::input::{InputState, TextareaState};
use gpui_kit::component::select::{Select, SelectState};
use gpui_kit::*;
use kchess_contracts::error::CoreError;
use kchess_contracts::types::{Reply, TournamentSummary};
use kchess_ui::direction::h_flex;
use kchess_ui::relabel::Placeholder as _;
use kchess_ui::space;
use kchess_ui::text;
use kchess_ui::theme::{Palette, font};
use kchess_ui_app::loading::{Loading, Turn};
use kchess_ui_board::widgets::{self, Choice, StatusBanner};

use super::TournamentsPage;

pub(super) type Choices = Entity<SelectState<Vec<Choice>>>;
pub(super) fn select<T: 'static>(
    items: Vec<Choice>,
    chosen: String,
    window: &mut Window,
    cx: &mut Context<T>,
) -> Choices {
    let state = cx.new(|cx| SelectState::new(items, None, window, cx));
    state.update(cx, |state, cx| {
        state.set_selected_value(&SharedString::from(chosen), window, cx)
    });
    state
}
pub(super) fn choice(label: text::Message, choices: &Choices, palette: &Palette) -> Div {
    widgets::field(
        label.as_str(),
        Select::new(choices).accessibility_label(label),
        None,
        palette,
    )
}
pub(super) fn pair(a: Div, b: Div) -> Div {
    h_flex().gap(space::L).child(a.flex_1()).child(b.flex_1())
}
pub(super) fn start_input<T: 'static>(
    starts_at: Option<i64>,
    window: &mut Window,
    cx: &mut Context<T>,
) -> Entity<InputState> {
    let start = match starts_at {
        Some(at) => kchess_ui::dates::start_field(at as f64),
        None => super::create::next_round_hour(&jiff::ZonedDateTime::now()),
    };
    cx.new(|cx| {
        InputState::new(window, cx)
            .placeholder_in_language(text::tournaments::YYYY_MM_DD_HH_MM, window, cx)
            .default_value(start)
    })
}
pub(super) fn future_start(input: &Entity<InputState>, cx: &App) -> Option<f64> {
    let soon = kchess_games::now_ms() as f64 + 60_000.;
    kchess_ui::dates::parse_start(&input.read(cx).value()).filter(|at| *at >= soon)
}
pub(super) fn text_fields<T: 'static>(
    name: String,
    description: Option<String>,
    window: &mut Window,
    cx: &mut Context<T>,
) -> (
    Entity<InputState>,
    Entity<InputState>,
    Entity<TextareaState>,
) {
    (
        cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder_in_language(
                    text::tournaments::LEAVE_EMPTY_FOR_A_RANDOM_NAME,
                    window,
                    cx,
                )
                .default_value(name)
        }),
        cx.new(|cx| {
            InputState::new(window, cx)
                .masked(true)
                .placeholder_in_language(text::tournaments::PLAYERS_NEED_IT_TO_JOIN, window, cx)
        }),
        cx.new(|cx| {
            let area = TextareaState::new(window, cx).rows(2);
            match description {
                Some(description) => area.default_value(description),
                None => area,
            }
        }),
    )
}
pub(super) fn filled(text: String) -> Option<String> {
    Some(text).filter(|text| !text.is_empty())
}
pub(super) fn rated_switch<T: 'static>(
    id: &'static str,
    checked: bool,
    rated: fn(&mut T) -> &mut bool,
    cx: &Context<T>,
) -> Div {
    widgets::switch_row(
        id,
        text::tournaments::RATED,
        checked,
        false,
        cx.listener(move |this, checked: &bool, _, cx| {
            *rated(this) = *checked;
            cx.notify();
        }),
    )
    .text_size(font::LARGE)
}
pub(super) fn reconnect(id: &'static str, account: &str) -> StatusBanner {
    widgets::reconnect_banner(
        id,
        text::tournaments::connect_again_to_allow_creating_tournaments(account),
        true,
    )
}
pub(super) fn settle_saved<T: 'static>(
    call: LocalBoxFuture<'static, Result<Reply<TournamentSummary>, CoreError>>,
    (turn, saving): (Turn, fn(&mut T) -> &mut Loading),
    editing: bool,
    page: WeakEntity<TournamentsPage>,
    window: &mut Window,
    cx: &mut Context<T>,
) {
    settle(
        call,
        (turn, saving),
        page,
        move |page, saved, window, cx| {
            if editing {
                page.edited(window, cx)
            } else {
                page.created(&saved, window, cx)
            }
        },
        window,
        cx,
    );
}
pub(super) fn settle<T: 'static, R: 'static>(
    call: impl Future<Output = Result<Reply<R>, CoreError>> + 'static,
    (turn, saving): (Turn, fn(&mut T) -> &mut Loading),
    page: WeakEntity<TournamentsPage>,
    done: impl FnOnce(&mut TournamentsPage, R, &mut Window, &mut Context<TournamentsPage>) + 'static,
    window: &mut Window,
    cx: &mut Context<T>,
) {
    cx.spawn_in(window, async move |this, cx| {
        let answer = call.await;
        this.update_in(cx, |this, window, cx| {
            if !saving(this).settle_reply(turn, "tournaments", &answer) {
                return;
            }
            if let Ok(Reply::Done(saved)) = answer {
                window.close_dialog(cx);
                page.update(cx, |page, cx| done(page, saved, window, cx))
                    .ok();
            }
            cx.notify();
        })
        .ok();
    })
    .detach();
}
