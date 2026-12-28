use gpui_kit::base::TestSupportExt as _;
use gpui_kit::component::Sizable as _;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::v_flex;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use kchess_contracts::calls;
use kchess_contracts::types::Puzzle;
use kchess_ui::direction::h_flex;
use kchess_ui::space;
use kchess_ui::text;

use super::{Theme, status_panel};
use crate::core::AppCore;
use crate::puzzle_board::PuzzleBoard;
use crate::theme::{Palette, radii};
use crate::widgets;
use kchess_ui::icon;
use kchess_ui_nav::play_layout::{PANEL_MAX, PANEL_MIN, PlayLayout, tab_bar_height};

pub(crate) enum DailyEvent {
    UseDownloaded,
}

impl EventEmitter<DailyEvent> for DailyPuzzle {}

pub(crate) struct DailyPuzzle {
    puzzle: Option<Puzzle>,
    error: Option<kchess_contracts::said::Said>,
    unanswered: bool,
    pub(crate) loading: bool,
    day: String,
    linked: Option<String>,
    request: kchess_ui_app::loading::Epoch,
    board: Entity<PuzzleBoard>,
    themes: Vec<Theme>,
    layout: PlayLayout,
    rollover: Option<Task<()>>,
    _subscriptions: Vec<Subscription>,
}

fn until_tomorrow() -> std::time::Duration {
    const DAY: i64 = 24 * 60 * 60;
    let into = jiff::Timestamp::now().as_second().rem_euclid(DAY);
    std::time::Duration::from_secs((DAY - into).unsigned_abs())
}

impl DailyPuzzle {
    pub(super) fn shown_board(&self) -> Option<Entity<PuzzleBoard>> {
        self.puzzle.as_ref().map(|_| self.board.clone())
    }

    pub(crate) fn new(
        themes: Vec<Theme>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> DailyPuzzle {
        let board = cx.new(|cx| PuzzleBoard::new(true, window, cx));
        let mut daily = DailyPuzzle {
            puzzle: None,
            error: None,
            unanswered: false,
            loading: false,
            day: String::new(),
            linked: None,
            request: Default::default(),
            _subscriptions: vec![cx.observe(&board, |_, _, cx| cx.notify())],
            board,
            themes,
            layout: PlayLayout::under(tab_bar_height::<crate::Tab, _>, cx),
            rollover: None,
        };
        daily.load(false, cx);
        daily
    }

    pub(crate) fn load(&mut self, force: bool, cx: &mut Context<Self>) {
        if self.loading
            || self.linked.is_some()
            || (!force && self.error.is_some() && self.puzzle.is_none())
            || (self.puzzle.is_some() && !force && self.day == crate::dates::utc_today_iso())
        {
            return;
        }
        self.loading = true;
        self.error = None;
        cx.notify();
        let day = crate::dates::utc_today_iso();
        let daily = cx.global::<AppCore>().lookup(calls::PuzzleDaily {});
        self.fetch(daily, day, cx);
    }

    fn next_day(&mut self, cx: &mut Context<Self>) {
        let wait = until_tomorrow();
        self.rollover = Some(kchess_ui_app::timer::after(wait, cx, |this, cx| {
            this.load(false, cx)
        }));
    }

    pub(crate) fn open(&mut self, id: String, cx: &mut Context<Self>) {
        self.linked = Some(id.clone());
        self.loading = true;
        self.error = None;
        self.puzzle = None;
        cx.notify();
        let puzzle = cx.global::<AppCore>().lookup(calls::build(|| {
            Ok(calls::PuzzleById {
                id: kchess_contracts::check::PuzzleId::new(id)?,
            })
        }));
        self.fetch(puzzle, String::new(), cx);
    }

    fn today(&mut self, cx: &mut Context<Self>) {
        self.linked = None;
        self.puzzle = None;
        self.loading = false;
        self.load(true, cx);
    }

    pub(super) fn unanswered(&self) -> bool {
        self.puzzle.is_none() && self.error.is_some() && self.unanswered
    }

    pub(super) fn retry(&mut self, cx: &mut Context<Self>) {
        match self.linked.clone() {
            Some(id) => self.open(id, cx),
            None => self.load(true, cx),
        }
    }

    fn fetch(
        &mut self,
        request: impl std::future::Future<
            Output = Result<kchess_contracts::types::Puzzle, kchess_contracts::CoreError>,
        > + 'static,
        day: String,
        cx: &mut Context<Self>,
    ) {
        let asked = self.request.start();
        let task = cx.spawn(async move |this, cx| {
            let daily = request.await;
            this.update(cx, |this, cx| {
                if !this.request.is_current(asked) {
                    return;
                }
                this.loading = false;
                match daily {
                    Ok(puzzle) => {
                        this.board
                            .update(cx, |board, cx| board.start(puzzle.clone(), None, cx));
                        this.puzzle = Some(puzzle);
                        if !day.is_empty() {
                            this.day = day;
                            this.next_day(cx);
                        }
                    }
                    Err(cause) => {
                        crate::log::write(
                            kchess_contracts::Level::Warn,
                            "puzzles",
                            &format!("loading a puzzle failed: {}", cause.message),
                        );
                        this.unanswered = cause.is_unanswered();
                        this.error = Some(cause.said);
                    }
                }
                cx.notify();
            })
            .ok();
        });
        self.request.hold(task);
    }
}

impl Render for DailyPuzzle {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let palette = *cx.global::<Palette>();
        let (board_size, panel_height) =
            self.layout
                .board_and_panel(self.board.read(cx).around(), window, cx);
        let board_column = if self.puzzle.is_some() {
            div()
                .w(board_size)
                .flex_none()
                .child(self.board.clone())
                .into_any_element()
        } else {
            let content = match &self.error {
                Some(error) => widgets::empty_state(
                    icon("triangle-alert"),
                    if self.linked.is_some() {
                        text::puzzles::COULD_NOT_GET_THE_PUZZLE
                    } else {
                        text::puzzles::COULD_NOT_GET_THE_DAILY_PUZZLE
                    },
                    text::said(error),
                    &palette,
                )
                .child(
                    h_flex()
                        .mt(space::M)
                        .gap(space::S)
                        .child(
                            Button::new("daily-downloaded")
                                .outline()
                                .label(text::puzzles::USE_DOWNLOADED_PUZZLES)
                                .on_click(
                                    cx.listener(|_, _, _, cx| cx.emit(DailyEvent::UseDownloaded)),
                                ),
                        )
                        .child(
                            crate::widgets::try_again("daily-retry")
                                .on_click(cx.listener(|this, _, _, cx| this.retry(cx))),
                        ),
                )
                .into_any_element(),
                None => h_flex()
                    .gap(space::S)
                    .text_color(palette.text_muted)
                    .child(crate::widgets::spinner(
                        crate::widgets::SpinnerSize::BesideText,
                    ))
                    .child(if self.linked.is_some() {
                        text::puzzles::FETCHING_THE_PUZZLE
                    } else {
                        text::puzzles::FETCHING_TODAYS_PUZZLE
                    })
                    .into_any_element(),
            };
            v_flex()
                .w(board_size)
                .h(board_size)
                .flex_none()
                .items_center()
                .justify_center()
                .p(space::XXL)
                .border_1()
                .border_color(palette.border)
                .rounded(radii::BOX)
                .bg(palette.elevated)
                .child(content)
                .into_any_element()
        };
        let panel = widgets::side_panel(&palette)
            .id("daily-panel")
            .test_support()
            .h(panel_height)
            .flex_1()
            .min_w(PANEL_MIN)
            .max_w(PANEL_MAX)
            .gap(space::M)
            .when(self.linked.is_some(), |panel| {
                panel.child(
                    Button::new("daily-today")
                        .ghost()
                        .small()
                        .icon(icon("calendar-days"))
                        .label(text::puzzles::TODAYS_PUZZLE)
                        .on_click(cx.listener(|this, _, _, cx| this.today(cx))),
                )
            })
            .when_some(self.puzzle.as_ref(), |panel, _| {
                panel.child(status_panel(
                    &self.board,
                    &self.themes,
                    None,
                    false,
                    cx,
                    &palette,
                ))
            });
        self.layout
            .render("puzzle-daily", board_column, panel, window, cx)
    }
}
