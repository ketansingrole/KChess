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

use kchess_ui::theme;
use kchess_ui_app::{log, prefs};
use kchess_ui_board::{board, engine_view, game, notation, position_engine, widgets};

use std::collections::HashMap;
use std::path::PathBuf;

use gpui_kit::component::{ResizableState, h_resizable, resizable_panel, v_flex, v_resizable};
use gpui_kit::*;
use kchess_contracts::calls;
use kchess_ui_reader::book::{Book, Cover, DrawnPage};
use shakmaty::{Color, Square};

use crate::board::{BoardEvent, BoardState, ChessBoard};
use crate::engine::engine_of;
use crate::log::ResultExt as _;
use crate::pages::Then;
use crate::position_engine::PositionEngine;
use crate::prefs::ViewPreference;
use crate::study::Study;
use crate::theme::Palette;
use kchess_ui_app::core::{AppCore, ClientEvent, CoreEvent};
use kchess_ui_nav::page::PageView;

mod engine;
mod pages;
mod panel;
mod shelf;
mod study;

#[cfg(any(test, feature = "test-support"))]
pub mod testing;

const TOOLBAR: Pixels = px(48.);
const BOARD_MARGIN: Pixels = px(16.);
const DIAGRAM_GAP: Pixels = px(8.);
const DIAGRAM_ROW: Pixels = px(40.);
const BOOK_MIN: Pixels = px(240.);
const SIDE_MIN: Pixels = px(280.);
const ENGINE_MIN: Pixels = px(120.);

pub struct BooksPage {
    focus: FocusHandle,
    book: Option<(PathBuf, Book)>,
    redo: Option<PathBuf>,
    page: usize,
    list: ListState,
    drawn: HashMap<usize, DrawnPage>,
    drawing: HashMap<usize, Task<()>>,
    opening: Option<Task<()>>,
    reading: Option<Task<()>>,
    then: Option<(usize, Then)>,
    reading_diagram: Option<(usize, usize)>,
    last_chosen: Option<(usize, usize)>,
    restore: Option<(usize, usize)>,
    covers: HashMap<String, Cover>,
    covering: Option<Task<()>>,
    study: Option<Study>,
    unreadable_fen: Option<(String, Color, Vec<Square>)>,
    problem: Option<SharedString>,
    board: Entity<ChessBoard>,
    engine: PositionEngine,
    engine_ready: bool,
    engine_status: Option<Task<()>>,
    split: Entity<ResizableState>,
    stack: Entity<ResizableState>,
    shown: bool,
    _subscriptions: Vec<Subscription>,
}

impl Focusable for BooksPage {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl BooksPage {
    pub(crate) fn new(window: &mut Window, cx: &mut Context<Self>) -> BooksPage {
        crate::prefs::observe(cx, |prefs| {
            (
                prefs.book_engine,
                prefs.books.clone(),
                prefs.book_path.clone(),
                prefs.book_split.clone(),
                prefs.book_stack.clone(),
            )
        });
        let board = cx.new(|_| ChessBoard::new(BoardState::start()));
        let split = cx.new(|_| ResizableState::default());
        let stack = cx.new(|_| ResizableState::default());
        let list = ListState::new(0, ListAlignment::Top, px(400.));
        let page = cx.entity().downgrade();
        list.set_scroll_handler(move |_, window, cx| {
            page.update(cx, |_, cx| {
                cx.defer_in(window, |this, window, cx| this.scrolled(window, cx))
            })
            .ok();
        });
        let events = cx.global::<AppCore>().events.clone();
        let subscriptions = vec![
            cx.subscribe(&board, |this, _, event: &BoardEvent, cx| {
                if let BoardEvent::Move(uci) = event {
                    this.play(std::slice::from_ref(uci), cx);
                }
            }),
            cx.subscribe_in(
                &events,
                window,
                |this, _, event: &ClientEvent, _, cx| match event {
                    ClientEvent::Event(CoreEvent::Analysis(update)) => {
                        this.engine_update(update, cx)
                    }
                    ClientEvent::Reconnected => {
                        this.engine.retry(engine_of, cx);
                    }
                    _ => {}
                },
            ),
            cx.observe(&kchess_ui_board::live_game::handle(cx), |this, _, cx| {
                this.engine_changed(cx)
            }),
            cx.observe(&split, |_, _, cx| cx.notify()),
            cx.observe(&stack, |_, _, cx| cx.notify()),
        ];
        BooksPage {
            focus: cx.focus_handle(),
            book: None,
            redo: None,
            page: 0,
            list,
            drawn: HashMap::new(),
            drawing: HashMap::new(),
            opening: None,
            reading: None,
            then: None,
            reading_diagram: None,
            last_chosen: None,
            restore: None,
            covers: HashMap::new(),
            covering: None,
            study: None,
            unreadable_fen: None,
            problem: None,
            board,
            engine: PositionEngine::default(),
            engine_ready: false,
            engine_status: None,
            split,
            stack,
            shown: false,
            _subscriptions: subscriptions,
        }
    }

    fn attach(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.shown = true;
        if self.book.is_none() && self.opening.is_none() {
            let path = crate::prefs::get(cx).book_path.clone().unwrap_or_default();
            if path.is_empty() {
                self.cover_books(window, cx);
            } else {
                self.open_listed(PathBuf::from(path), window, cx);
            }
        }
        let status = cx
            .global::<AppCore>()
            .request(calls::EngineStatus { variant: None });
        self.engine_status = Some(cx.spawn(async move |this, cx| {
            let ready = status
                .await
                .warn_on_err()
                .is_some_and(|status| status.ready);
            this.update(cx, |this, cx| {
                this.engine_ready = ready;
                this.engine_changed(cx);
            })
            .ok();
        }));
    }

    fn detach(&mut self, cx: &mut Context<Self>) {
        self.shown = false;
        self.engine.stop(false, cx);
    }

    #[cfg(any(test, feature = "test-support"))]
    pub fn board_fen(&self, cx: &App) -> String {
        self.board.read(cx).state().fen.clone()
    }

    #[cfg(any(test, feature = "test-support"))]
    pub fn page(&self) -> usize {
        self.page
    }
}

fn kept(laid_out: &[Pixels], saved: &[f32], otherwise: Pixels) -> Pixels {
    laid_out
        .get(1)
        .copied()
        .filter(|size| *size > px(0.))
        .or_else(|| saved.get(1).copied().filter(|size| *size > 0.).map(px))
        .unwrap_or(otherwise)
}

#[doc(hidden)]
pub fn diagram_id(page: usize, index: usize) -> ElementId {
    ElementId::NamedInteger("book-diagram".into(), (page * 1000 + index) as u64)
}

fn keep_sizes(
    preference: fn(Option<Vec<f32>>) -> ViewPreference,
    state: &Entity<ResizableState>,
    cx: &mut App,
) {
    let sizes: Vec<f32> = state
        .read(cx)
        .sizes()
        .iter()
        .map(|size| size.as_f32())
        .collect();
    crate::prefs::set(cx, preference(Some(sizes)));
}

impl Render for BooksPage {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let palette = *cx.global::<Palette>();
        let area = kchess_ui_nav::play_layout::page_area(window).unwrap_or_else(|| {
            let viewport = window.viewport_size();
            size(
                viewport.width,
                viewport.height - kchess_ui_nav::shell::TOPBAR_HEIGHT,
            )
        });
        let side_width = kept(
            self.split.read(cx).sizes(),
            crate::prefs::get(cx)
                .book_split
                .as_deref()
                .unwrap_or_default(),
            (area.width * 0.45).min(area.width - BOOK_MIN),
        )
        .max(SIDE_MIN);
        let body = (area.height - TOOLBAR).max(px(0.));
        let engine_height = kept(
            self.stack.read(cx).sizes(),
            crate::prefs::get(cx)
                .book_stack
                .as_deref()
                .unwrap_or_default(),
            (body * 0.4).min(body - SIDE_MIN),
        )
        .max(ENGINE_MIN);
        let board_height = (body - engine_height).max(SIDE_MIN);
        let board_side =
            (side_width.min(board_height - DIAGRAM_ROW) - BOARD_MARGIN * 2.).max(px(120.));
        let board = self.render_board(board_side, cx);
        let book_panel = resizable_panel()
            .size_range(BOOK_MIN..Pixels::MAX)
            .child(self.render_book(&palette, cx));
        let board_panel = resizable_panel()
            .size_range(SIDE_MIN..Pixels::MAX)
            .child(board);
        let side_panel = resizable_panel()
            .size_range(SIDE_MIN..Pixels::MAX)
            .size(side_width)
            .fixed()
            .child(
                v_resizable("books-stack")
                    .with_state(&self.stack)
                    .on_resize(|state, _, cx| keep_sizes(ViewPreference::BookStack, state, cx))
                    .child(board_panel)
                    .child(
                        resizable_panel()
                            .size_range(ENGINE_MIN..Pixels::MAX)
                            .size(engine_height)
                            .fixed()
                            .child(div().size_full().child(self.render_panel(&palette, cx))),
                    ),
            );
        let toolbar = self.book.is_some().then(|| self.render_toolbar(&palette));
        v_flex()
            .size_full()
            .track_focus(&self.focus)
            .children(toolbar)
            .child(
                div().flex_1().min_h_0().child(
                    h_resizable("books-split")
                        .with_state(&self.split)
                        .on_resize(|state, _, cx| keep_sizes(ViewPreference::BookSplit, state, cx))
                        .child(book_panel)
                        .child(side_panel),
                ),
            )
    }
}

impl PageView for BooksPage {
    const PAGE: kchess_ui_nav::page::Page = kchess_ui_nav::page::Page::Books;

    type Action = std::convert::Infallible;

    fn can_step(&self, direction: kchess_ui_nav::swipe::Direction, _cx: &App) -> bool {
        let open = self.book.is_some();
        if direction < 0 {
            open
        } else {
            !open && self.redo.is_some() && self.opening.is_none()
        }
    }

    fn step(
        &mut self,
        direction: kchess_ui_nav::swipe::Direction,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.can_step(direction, cx) {
            return;
        }
        if direction < 0 {
            self.redo = self.book.as_ref().map(|(path, _)| path.clone());
            self.close(window, cx);
        } else if let Some(saved) = self.redo.take() {
            self.open_listed(saved, window, cx);
        }
    }

    fn create(window: &mut Window, cx: &mut Context<Self>) -> Self {
        BooksPage::new(window, cx)
    }

    fn shown(this: &Entity<Self>, _again: bool, window: &mut Window, cx: &mut App) {
        this.update(cx, |page, cx| page.attach(window, cx));
    }

    fn hidden(this: &Entity<Self>, _window: &mut Window, cx: &mut App) {
        this.update(cx, |page, cx| page.detach(cx));
    }
}

#[cfg(test)]
mod tests;
