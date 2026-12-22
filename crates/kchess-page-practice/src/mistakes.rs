use kchess_contracts::calls;
use kchess_ui::direction::LogicalEdges as _;
use kchess_ui::space;
use kchess_ui::text;
use kchess_ui::theme::font;
use kchess_ui::theme::font::TextRole as _;
use kchess_ui_app::log::ResultExt as _;
use std::time::Duration;

use gpui_kit::base::TestSupportExt as _;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::{Disableable as _, Sizable as _, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use kchess_contracts::Level;
use kchess_contracts::check::LibraryId;
use kchess_contracts::types::{
    Drill, InsightsQuery, InsightsQueryFields, Judgment, MissedTactic, MistakeGame, ProfileArea,
    Puzzle, ReviewSide,
};
use kchess_ui::direction::h_flex;

use crate::core::AppCore;
use crate::puzzle_board::{PuzzleBoard, PuzzleBoardEvent};
use crate::theme::{Palette, judgment_color};
use crate::widgets;
use kchess_ui::icon;
use kchess_ui_nav::page::Page;
use kchess_ui_nav::play_layout::{PANEL_MAX, PANEL_MIN, PlayLayout, side_padding, tab_bar_height};

const LEARNED_STREAK: f64 = 3.;
const GAMES_SHOWN: usize = 8;
const DUE_RECHECK: Duration = Duration::from_secs(60);

fn puzzle(item: &Drill) -> Puzzle {
    Puzzle {
        id: item.id.clone(),
        fen: item.fen.clone(),
        last_move: None,
        solution: item.solution.clone(),
        rating: 0.,
        themes: Vec::new(),
        plays: None,
        game_id: None,
        variant: item.variant.unwrap_or_default(),
    }
}

fn title(game: &MistakeGame) -> String {
    let (white, black) = (
        game.white.as_deref().unwrap_or_default(),
        game.black.as_deref().unwrap_or_default(),
    );
    match game
        .player
        .map(|player| player.fold_wb(text::SIDE_WHITE, text::SIDE_BLACK))
    {
        Some(player) => {
            let opponent = if player == text::SIDE_WHITE {
                black
            } else {
                white
            };
            if opponent.is_empty() {
                text::practice::you_as(player)
            } else {
                text::practice::vs(opponent)
            }
        }
        None if !white.is_empty() && !black.is_empty() => format!("{white} – {black}"),
        None => text::practice::ANALYSIS_BOARD_GAME.into(),
    }
}

fn judgment_counts(items: &[&Drill]) -> Vec<(&'static str, String)> {
    let count = |judgment: Judgment| {
        items
            .iter()
            .filter(|item| item.judgment == judgment)
            .count() as u32
    };
    crate::reviews::judgment_counts(&ReviewSide {
        blunder: count(Judgment::Blunder),
        mistake: count(Judgment::Mistake),
        inaccuracy: count(Judgment::Inaccuracy),
        ..ReviewSide::default()
    })
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum MistakeAction {
    Flip,
    Hint,
    Solution,
    Next,
    Due,
    Early,
}

pub struct Mistakes {
    items: Vec<Drill>,
    loading: crate::loading::Loading,
    items_reads: crate::loading::Epoch,
    games: Vec<MistakeGame>,
    has_accounts: bool,
    current: Option<String>,
    tactic: Option<MissedTactic>,
    start_tactic: bool,
    tactic_asked: bool,
    done: bool,
    show_all: bool,
    now: f64,
    puzzle: Entity<PuzzleBoard>,
    layout: PlayLayout,
    _clock: Task<()>,
    _subscriptions: Vec<Subscription>,
}

impl Mistakes {
    pub(crate) fn new(window: &mut Window, cx: &mut Context<Self>) -> Mistakes {
        let puzzle = cx.new(|cx| {
            let mut board = PuzzleBoard::new(false, window, cx);
            board.take_next();
            board
        });
        let trainer = cx.entity().downgrade();
        let subscriptions = vec![
            cx.subscribe(
                &puzzle,
                |this, _, event: &PuzzleBoardEvent, cx| match event {
                    PuzzleBoardEvent::Outcome { win, .. } => {
                        if let Some(id) = this.current.clone() {
                            this.answered(&id, *win, cx);
                        }
                    }
                    PuzzleBoardEvent::Done => {
                        this.done = true;
                        cx.notify();
                    }
                    PuzzleBoardEvent::Next => this.act(MistakeAction::Next, cx),
                    PuzzleBoardEvent::Move { .. } => {}
                },
            ),
            crate::core::profile_changes(cx, &[ProfileArea::Drills], move |cx| {
                trainer.update(cx, |trainer, cx| trainer.reload(cx)).ok();
            }),
        ];
        let clock = crate::timer::every(DUE_RECHECK, cx, |this, cx| {
            this.now = kchess_games::now_ms() as f64;
            cx.notify();
            true
        });
        let mut trainer = Mistakes {
            items: Vec::new(),
            loading: Default::default(),
            items_reads: Default::default(),
            games: Vec::new(),
            has_accounts: false,
            current: None,
            tactic: None,
            start_tactic: false,
            tactic_asked: false,
            done: false,
            show_all: false,
            now: kchess_games::now_ms() as f64,
            puzzle,
            layout: PlayLayout::under(tab_bar_height::<crate::Tab, _>, cx),
            _clock: clock,
            _subscriptions: subscriptions,
        };
        trainer.shown(cx);
        trainer
    }

    pub(crate) fn shown(&mut self, cx: &mut Context<Self>) {
        self.current = None;
        self.tactic = None;
        self.start_tactic = false;
        self.done = false;
        self.show_all = false;
        self.reload(cx);
    }

    fn nothing_saved(&self) -> bool {
        self.items.is_empty() && !self.loading.busy()
    }

    fn reload(&mut self, cx: &mut Context<Self>) {
        self.now = kchess_games::now_ms() as f64;
        let turn = self.loading.start();
        let read = self.items_reads.start();
        let core = cx.global::<AppCore>().clone();
        let (library, games, data) = (
            core.lookup(calls::Mistakes {}),
            core.lookup(calls::MistakeGames {}),
            core.lookup(calls::LoadData {}),
        );
        let task = cx.spawn(async move |this, cx| {
            let (library, games, data) = (library.await, games.await, data.await);
            this.update(cx, |this, cx| {
                if !this.loading.settle(turn, "mistake-trainer", &library) {
                    return;
                }
                if let Ok(mistakes) = library
                    && this.items_reads.is_current(read)
                {
                    this.items = mistakes;
                    this.start_pending(cx);
                    if !this.tactic_asked {
                        this.start_tactic = false;
                    }
                }
                match games {
                    Ok(games) => this.games = games,
                    Err(cause) => crate::log::write(
                        Level::Warn,
                        "mistake-trainer",
                        &format!("Loading the games failed: {}", cause.message),
                    ),
                }
                if let Some(data) = data.warn_on_err() {
                    this.has_accounts = !data.accounts.is_empty();
                }
                cx.notify();
            })
            .ok();
        });
        self.loading.hold(task);
        cx.notify();
    }

    pub(crate) fn practise_tactic(
        &mut self,
        query: InsightsQueryFields,
        tactic: MissedTactic,
        cx: &mut Context<Self>,
    ) {
        self.tactic = Some(tactic);
        self.start_tactic = true;
        self.tactic_asked = true;
        self.current = None;
        self.done = false;
        let turn = self.loading.start();
        let read = self.items_reads.start();
        let added = cx.global::<AppCore>().request(calls::build(|| {
            Ok(calls::PractiseTactic {
                query: InsightsQuery::new(query)?,
                tactic,
            })
        }));
        cx.spawn(async move |this, cx| {
            let added = added.await;
            this.update(cx, |this, cx| {
                this.tactic_asked = false;
                this.loading.answered(turn);
                match added {
                    Ok(added) if this.items_reads.is_current(read) => {
                        this.items = added.items;
                        this.start_pending(cx);
                        this.start_tactic = false;
                        this.loading.clear_error();
                    }
                    Ok(_) => this.reload(cx),
                    Err(cause) => {
                        this.start_tactic = false;
                        this.loading.failed("mistake-trainer", &cause);
                    }
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
        cx.notify();
    }

    fn start_pending(&mut self, cx: &mut Context<Self>) {
        if self.start_tactic && self.pool().next().is_some() {
            self.start_tactic = false;
            self.next(true, cx);
        }
    }

    fn practise_all(&mut self, cx: &mut Context<Self>) {
        self.tactic = None;
        self.start_tactic = false;
        cx.notify();
    }

    fn pool(&self) -> impl Iterator<Item = &Drill> {
        self.items
            .iter()
            .filter(|item| self.tactic.is_none() || item.tactic == self.tactic)
    }

    #[cfg(any(test, feature = "test-support"))]
    pub fn tactic(&self) -> Option<MissedTactic> {
        self.tactic
    }

    #[cfg(any(test, feature = "test-support"))]
    pub fn current(&self) -> Option<&Drill> {
        let current = self.current.as_deref()?;
        self.items.iter().find(|item| item.id == current)
    }

    fn due(&self) -> Vec<&Drill> {
        self.pool()
            .filter(|item| item.due_at_ms() <= self.now)
            .collect()
    }

    fn has_next(&self) -> bool {
        let current = self.current.as_deref();
        self.due()
            .iter()
            .any(|item| self.done || Some(item.id.as_str()) != current)
    }

    #[cfg(any(test, feature = "test-support"))]
    pub fn board(&self) -> &Entity<PuzzleBoard> {
        &self.puzzle
    }

    #[cfg(any(test, feature = "test-support"))]
    #[allow(clippy::expect_used, clippy::disallowed_types)]
    pub fn seed(&mut self, items: Vec<serde_json::Value>, cx: &mut Context<Self>) {
        self.items = items
            .into_iter()
            .map(|item| {
                let mut drill =
                    serde_json::json!({ "judgment": "mistake", "dueAt": 0, "streak": 0, "attempts": 0 });
                for (key, value) in item.as_object().into_iter().flatten() {
                    drill[key] = value.clone();
                }
                serde_json::from_value(drill).expect("a drill")
            })
            .collect();
        cx.notify();
    }

    #[doc(hidden)]
    pub fn actions(&self) -> Vec<MistakeAction> {
        let due = !self.due().is_empty();
        let mut actions = Vec::new();
        if self.current.is_some() {
            if !self.done {
                actions.extend([MistakeAction::Hint, MistakeAction::Solution]);
            }
            actions.push(MistakeAction::Flip);
            if self.has_next() {
                actions.push(MistakeAction::Next);
            }
        } else if self.items.is_empty() {
            return actions;
        } else if due {
            actions.push(MistakeAction::Due);
        }
        actions.push(MistakeAction::Early);
        actions
    }

    pub(crate) fn act(&mut self, action: MistakeAction, cx: &mut Context<Self>) {
        if !self.actions().contains(&action) {
            return;
        }
        match action {
            MistakeAction::Flip => self.puzzle.update(cx, |board, cx| board.flip(cx)),
            MistakeAction::Hint => self.puzzle.update(cx, |board, cx| board.hint(cx)),
            MistakeAction::Solution => self.puzzle.update(cx, |board, cx| board.show_solution(cx)),
            MistakeAction::Next | MistakeAction::Due => self.next(false, cx),
            MistakeAction::Early => self.next(true, cx),
        }
    }

    fn next(&mut self, early: bool, cx: &mut Context<Self>) {
        let mut candidates: Vec<&Drill> = if early {
            self.pool().collect()
        } else {
            self.due()
        };
        candidates.sort_by(|a, b| a.due_at_ms().total_cmp(&b.due_at_ms()));
        let current = self.current.as_deref();
        let item = candidates
            .iter()
            .find(|item| self.done || Some(item.id.as_str()) != current)
            .map(|item| (*item).clone());
        if item.is_none()
            && candidates
                .iter()
                .any(|item| Some(item.id.as_str()) == current)
        {
            return;
        }
        self.done = false;
        self.current = item.as_ref().map(|item| item.id.clone());
        if let Some(item) = item {
            self.puzzle
                .update(cx, |board, cx| board.start(puzzle(&item), None, cx));
        }
        cx.notify();
    }

    fn answered(&mut self, id: &str, clean: bool, cx: &mut Context<Self>) {
        let answer = cx.global::<AppCore>().request(calls::build(|| {
            Ok(calls::AnswerMistake {
                id: LibraryId::new(id.to_string())?,
                solved: clean,
            })
        }));
        let turn = self.items_reads.start();
        cx.spawn(async move |this, cx| {
            let answer = answer.await;
            this.update(cx, |this, cx| {
                match answer {
                    Ok(items) => {
                        if this.items_reads.is_current(turn) {
                            this.items = items;
                        }
                        this.loading.clear_error();
                    }
                    Err(cause) => this.loading.failed("mistakes", &cause),
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    pub(crate) fn key(&mut self, key: &str, cx: &mut Context<Self>) -> bool {
        if self.current.is_none() {
            return false;
        }
        if matches!(key, "enter" | "space")
            && self.done
            && self.actions().contains(&MistakeAction::Next)
        {
            self.next(false, cx);
            return true;
        }
        self.puzzle.update(cx, |board, cx| board.step(key, cx))
    }

    fn render_practice(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
        palette: &Palette,
    ) -> AnyElement {
        let (board_size, panel_height) =
            self.layout
                .board_and_panel(self.puzzle.read(cx).around(), window, cx);
        let due = self.due().len();
        let hinted = self.puzzle.read(cx).hinted();
        let panel = widgets::side_panel(palette)
            .id("mistakes-panel")
            .test_support()
            .h(panel_height)
            .flex_1()
            .min_w(PANEL_MIN)
            .max_w(PANEL_MAX)
            .child(
                v_flex()
                    .child(widgets::heading(self.heading(), palette))
                    .child(widgets::hint(
                        text::practice::due_saved(due, self.pool().count()),
                        palette,
                    )),
            )
            .children(self.loading.error().map(|error| {
                div()
                    .text_size(font::LARGE)
                    .text_color(palette.error)
                    .child(error)
            }))
            .when(self.done, |panel| {
                panel.child(
                    div()
                        .text_size(font::LARGE)
                        .child(text::practice::POSITION_COMPLETED_YOUR_NEXT_REVISIT_HAS),
                )
            })
            .when(!self.done, |panel| {
                panel.child(
                    h_flex()
                        .flex_wrap()
                        .gap(space::S)
                        .child(
                            Button::new("mistake-hint")
                                .when(hinted, |button| button.primary())
                                .when(!hinted, |button| button.outline())
                                .label(text::practice::HINT_PIECE_TO_MOVE)
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.puzzle.update(cx, |board, cx| board.hint(cx))
                                })),
                        )
                        .child(
                            Button::new("mistake-solution")
                                .ghost()
                                .label(text::practice::SHOW_SOLUTION)
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.puzzle.update(cx, |board, cx| board.show_solution(cx))
                                })),
                        ),
                )
            })
            .child(
                h_flex()
                    .flex_wrap()
                    .gap(space::S)
                    .child(
                        Button::new("mistake-next")
                            .primary()
                            .label(text::practice::NEXT_DUE_POSITION)
                            .disabled(!self.has_next())
                            .on_click(cx.listener(|this, _, _, cx| this.next(false, cx))),
                    )
                    .child(
                        Button::new("mistake-early")
                            .outline()
                            .label(text::practice::REVIEW_EARLY)
                            .on_click(cx.listener(|this, _, _, cx| this.next(true, cx))),
                    ),
            );
        let board_column = div().w(board_size).flex_none().child(self.puzzle.clone());
        div()
            .size_full()
            .child(
                self.layout
                    .render("mistakes", board_column, panel, window, cx),
            )
            .into_any_element()
    }

    fn heading(&self) -> String {
        self.tactic.map_or_else(
            || text::practice::PRACTICE_YOUR_MISTAKES.to_string(),
            |tactic| text::said(&tactic.label()),
        )
    }

    fn render_games(&self, cx: &mut Context<Self>, palette: &Palette) -> Option<impl IntoElement> {
        if self.games.is_empty() {
            return None;
        }
        let shown = if self.show_all {
            self.games.len()
        } else {
            GAMES_SHOWN
        };
        let rows = self
            .games
            .iter()
            .take(shown)
            .enumerate()
            .map(|(index, game)| self.game_row(index, game, palette));
        Some(
            widgets::card(palette)
                .child(
                    h_flex()
                        .justify_between()
                        .gap(space::S)
                        .child(widgets::heading(text::GAMES, palette))
                        .when(self.has_accounts, |head| {
                            head.child(
                                Button::new("mistakes-insights")
                                    .link()
                                    .small()
                                    .icon(icon("chart-pie"))
                                    .label(text::PAGE_INSIGHTS)
                                    .on_click(|_, window, cx| {
                                        kchess_ui_nav::shell::open(Page::Insights, window, cx)
                                    }),
                            )
                        }),
                )
                .child(v_flex().mt(space::S).children(rows))
                .when(self.games.len() > GAMES_SHOWN && !self.show_all, |card| {
                    card.child(
                        h_flex().child(
                            Button::new("mistakes-all-games")
                                .link()
                                .small()
                                .label(text::practice::show_all_games(self.games.len()))
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.show_all = true;
                                    cx.notify();
                                })),
                        ),
                    )
                }),
        )
    }

    fn game_row(&self, index: usize, game: &MistakeGame, palette: &Palette) -> Div {
        let key = game.key.as_str();
        let items: Vec<&Drill> = self
            .items
            .iter()
            .filter(|item| item.id.starts_with(&format!("{key}:")))
            .collect();
        let due = items
            .iter()
            .filter(|item| item.due_at_ms() <= self.now)
            .count();
        let positions = items.len();
        let date = crate::game::game_date(game.played_at);
        let sub = if due > 0 {
            text::practice::game_positions_due(
                &date,
                text::Count::from(positions),
                text::Count::from(due),
            )
        } else {
            text::practice::game_positions(&date, text::Count::from(positions))
        };
        let side = game.player;
        h_flex()
            .gap(space::S)
            .py(space::S)
            .when(index > 0, |row| {
                row.border_t_1().border_color(palette.border)
            })
            .child(match side {
                Some(side) => widgets::side_dot(side),
                None => div().size(px(9.)).flex_none(),
            })
            .child(
                v_flex()
                    .flex_1()
                    .min_w_0()
                    .child(div().truncate().text_label().child(title(game)))
                    .child(widgets::caption(sub, palette)),
            )
            .child(
                h_flex()
                    .flex_wrap()
                    .justify_row_end()
                    .gap_x(space::S)
                    .gap_y(space::XXS)
                    .text_size(font::SMALL)
                    .font_weight(FontWeight::MEDIUM)
                    .children(judgment_counts(&items).into_iter().map(|(judgment, text)| {
                        div()
                            .text_color(judgment_color(judgment, palette.dark))
                            .child(text)
                    })),
            )
            .child({
                let (practised, all) = (game.clone(), self.items.clone());
                Button::new(SharedString::from(format!("practise-game-{index}")))
                    .outline()
                    .small()
                    .label(text::PAGE_PRACTICE)
                    .accessibility_label(text::practice::practice(
                        title(game),
                        crate::game::game_date(game.played_at),
                    ))
                    .on_click(move |_, window, cx| {
                        kchess_ui_board::analysis::open(
                            kchess_ui_board::analysis::Open::Practise {
                                game: practised.clone(),
                                items: all.clone(),
                            },
                            window,
                            cx,
                        )
                    })
            })
    }

    fn with_practice<E: ParentElement + gpui_kit::prelude::FluentBuilder>(
        &self,
        card: E,
        (due, pool, learned): (usize, usize, usize),
        palette: &Palette,
        cx: &Context<Self>,
    ) -> E {
        card.child(
            h_flex()
                .mt(space::M)
                .max_w(px(420.))
                .gap(space::M)
                .child(stat(text::practice::DUE_NOW.as_str(), due, palette))
                .child(stat(
                    text::practice::LEARNING.as_str(),
                    pool - learned,
                    palette,
                ))
                .child(stat(text::practice::LEARNED.as_str(), learned, palette)),
        )
        .when(due == 0, |card| {
            card.child(div().mt(space::M).child(widgets::hint(
                if pool == 0 && !self.loading.busy() {
                    text::practice::NO_POSITIONS_OF_THIS_KIND_TO
                } else {
                    text::practice::YOU_ARE_CAUGHT_UP
                },
                palette,
            )))
        })
        .child(
            h_flex()
                .mt(space::M)
                .gap(space::S)
                .child(
                    Button::new("practice-due")
                        .primary()
                        .label(text::practice::PRACTICE_DUE_POSITIONS)
                        .disabled(due == 0)
                        .on_click(cx.listener(|this, _, _, cx| this.next(false, cx))),
                )
                .child(
                    Button::new("practice-early")
                        .outline()
                        .label(text::practice::REVIEW_EARLY)
                        .on_click(cx.listener(|this, _, _, cx| this.next(true, cx))),
                ),
        )
    }

    fn render_home(
        &self,
        window: &Window,
        cx: &mut Context<Self>,
        palette: &Palette,
    ) -> AnyElement {
        let due = self.due().len();
        let pool = self.pool().count();
        let learned = self
            .pool()
            .filter(|item| item.streak() >= LEARNED_STREAK)
            .count();
        let overview = widgets::card(palette)
            .child(
                h_flex()
                    .justify_between()
                    .gap(space::S)
                    .child(widgets::heading(self.heading(), palette))
                    .when(self.tactic.is_some(), |head| {
                        head.child(
                            Button::new("mistakes-all")
                                .link()
                                .small()
                                .label(text::practice::ALL_MISTAKES)
                                .on_click(cx.listener(|this, _, _, cx| this.practise_all(cx))),
                        )
                    }),
            )
            .children(self.loading.error().map(|error| {
                div()
                    .text_size(font::LARGE)
                    .text_color(palette.error)
                    .child(error)
            }))
            .when(self.nothing_saved(), |card| {
                card.child(
                    widgets::empty_state(
                        icon("book-alert"),
                        text::practice::NO_MISTAKES_YET,
                        text::practice::WHEN_YOU_REVIEW_ONE_OF_YOUR,
                        palette,
                    )
                    .py(space::XXL)
                    .child(
                        Button::new("review-a-game")
                            .primary()
                            .icon(icon("history"))
                            .label(text::practice::REVIEW_A_GAME)
                            .on_click(|_, window, cx| {
                                kchess_ui_nav::shell::open(Page::History, window, cx)
                            }),
                    ),
                )
            })
            .when(!self.items.is_empty(), |card| {
                self.with_practice(card, (due, pool, learned), palette, cx)
            });
        div()
            .id("mistakes-home")
            .size_full()
            .overflow_y_scroll()
            .child(
                v_flex()
                    .gap(space::M)
                    .px(side_padding(window))
                    .pt(kchess_ui_nav::play_layout::PAGE_TOP)
                    .pb(kchess_ui_nav::play_layout::PAGE_BOTTOM)
                    .child(overview)
                    .children(self.render_games(cx, palette)),
            )
            .into_any_element()
    }
}

fn stat(label: &'static str, value: usize, palette: &Palette) -> Div {
    widgets::stat_tile(
        label,
        value.to_string(),
        None,
        widgets::StatSize::Headline,
        palette,
    )
    .flex_1()
}

impl Render for Mistakes {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let palette = *cx.global::<Palette>();
        if self.current.is_some() {
            self.render_practice(window, cx, &palette)
        } else {
            self.render_home(window, cx, &palette)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::MistakeGame;
    use super::judgment_counts;
    use super::title;
    use serde_json::Value;
    use serde_json::json;

    #[gpui_kit::test]
    fn a_load_that_works_clears_an_earlier_failure(cx: &mut gpui_kit::TestAppContext) {
        use gpui_kit::AppContext as _;
        let mut app = kchess_ui_board::testing::Started::new(cx);
        let page = app.with_window(|window, cx| {
            let page = cx.new(|cx| super::Mistakes::new(window, cx));
            page.update(cx, |page, cx| {
                page.loading.show_error(kchess_contracts::said::Said::data(
                    "The library could not be read",
                ));
                page.shown(cx);
            });
            page
        });
        app.wait_for("the overview to load", |_, cx| {
            !page.read(cx).loading.busy()
        });
        let error = app.with_window(|_, cx| page.read(cx).loading.error());
        assert_eq!(error, None);
    }

    fn drill() -> kchess_contracts::types::Drill {
        serde_json::from_value(json!({
            "id": "k:1", "fen": "", "solution": [], "judgment": "mistake",
            "dueAt": 0, "streak": 0, "attempts": 0,
        }))
        .expect("a drill")
    }

    #[gpui_kit::test]
    fn no_mistakes_yet_is_said_only_when_none_are_saved_or_coming(
        cx: &mut gpui_kit::TestAppContext,
    ) {
        use gpui_kit::AppContext as _;
        let mut app = kchess_ui_board::testing::Started::new(cx);
        let page = app.with_window(|window, cx| cx.new(|cx| super::Mistakes::new(window, cx)));
        app.with_window(|_, cx| {
            page.update(cx, |page, _| {
                page.loading.stop();
                assert!(page.nothing_saved(), "idle and empty");
                page.loading.start();
                assert!(!page.nothing_saved(), "busy and empty");
                page.items = vec![drill()];
                assert!(!page.nothing_saved(), "busy with a drill");
                page.loading.stop();
                assert!(!page.nothing_saved(), "idle with a drill");
            })
        });
    }

    #[gpui_kit::test]
    fn one_kind_of_tactic_is_practised_alone_once_its_drills_arrive(
        cx: &mut gpui_kit::TestAppContext,
    ) {
        use gpui_kit::AppContext as _;
        use kchess_contracts::types::MissedTactic;
        let mut app = kchess_ui_board::testing::Started::new(cx);
        let page = app.with_window(|window, cx| cx.new(|cx| super::Mistakes::new(window, cx)));
        app.wait_for("the first load", |_, cx| !page.read(cx).loading.busy());
        let start = "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1";
        let drill = |id: &str, tactic: Option<&str>| serde_json::json!({ "id": id, "fen": start, "solution": ["e2e4"], "tactic": tactic });
        app.with_window(|_, cx| {
            page.update(cx, |page, cx| {
                page.tactic = Some(MissedTactic::MissedFork);
                page.start_tactic = true;
                page.seed(vec![drill("hung:1", Some("hanging"))], cx);
                page.start_pending(cx);
                assert_eq!(page.current, None, "none of the kind yet: still waiting");
                page.seed(
                    vec![
                        drill("hung:1", Some("hanging")),
                        drill("fork:3", Some("missedFork")),
                        drill("plain:5", None),
                    ],
                    cx,
                );
                page.start_pending(cx);
                assert_eq!(page.current.as_deref(), Some("fork:3"));
                assert_eq!(
                    (page.due().len(), page.heading()),
                    (1, "Forks missed".to_string())
                );

                page.practise_all(cx);
                assert_eq!(
                    (page.due().len(), page.heading()),
                    (3, "Practice your mistakes".to_string())
                );
            })
        });
    }

    #[gpui_kit::test]
    fn a_load_redraws_the_overview_when_it_answers(cx: &mut gpui_kit::TestAppContext) {
        use gpui_kit::AppContext as _;
        let mut app = kchess_ui_board::testing::Started::new(cx);
        let page = app.with_window(|window, cx| cx.new(|cx| super::Mistakes::new(window, cx)));
        app.wait_for("the first load", |_, cx| !page.read(cx).loading.busy());
        let redraws = std::rc::Rc::new(std::cell::Cell::new(0));
        let _watch = app.with_window(|_, cx| {
            let redraws = redraws.clone();
            cx.observe(&page, move |page, cx| {
                if !page.read(cx).loading.busy() {
                    redraws.set(redraws.get() + 1);
                }
            })
        });
        app.with_window(|_, cx| page.update(cx, |page, cx| page.shown(cx)));
        app.wait_for("the load", |_, cx| !page.read(cx).loading.busy());
        assert!(redraws.get() > 0, "the answer redraws the overview");
    }

    #[gpui_kit::test]
    fn an_answered_drill_clears_an_earlier_failure(cx: &mut gpui_kit::TestAppContext) {
        use gpui_kit::AppContext as _;
        let mut app = kchess_ui_board::testing::Started::new(cx);
        let page = app.with_window(|window, cx| cx.new(|cx| super::Mistakes::new(window, cx)));
        app.wait_for("the first load", |_, cx| !page.read(cx).loading.busy());
        app.with_window(|_, cx| {
            page.update(cx, |page, cx| {
                page.loading
                    .show_error(kchess_contracts::said::Said::data("Saving failed"));
                page.answered("nope:1", true, cx)
            })
        });
        app.wait_for("the failure cleared", |_, cx| {
            page.read(cx).loading.error().is_none()
        });
    }

    #[test]
    fn a_game_is_named_by_your_opponent() {
        let game = |value: Value| -> MistakeGame {
            let mut game = json!({ "key": "k", "fen": "", "moves": [], "playedAt": 0 });
            game.as_object_mut()
                .expect("an object")
                .extend(value.as_object().cloned().unwrap_or_default());
            serde_json::from_value(game).expect("a game")
        };
        let played = game(json!({ "white": "You", "black": "Stockfish", "player": "white" }));
        assert_eq!(title(&played), "vs Stockfish");
        assert_eq!(title(&game(json!({ "player": "black" }))), "You as Black");
        assert_eq!(title(&game(json!({ "white": "A", "black": "B" }))), "A – B");
        assert_eq!(title(&game(json!({}))), "Analysis board game");
    }

    #[test]
    fn counts_read_worst_first() {
        let drill = |judgment: &str| -> kchess_contracts::types::Drill {
            serde_json::from_value(json!({
                "id": "k:1", "fen": "", "solution": [], "judgment": judgment,
                "dueAt": 0, "streak": 0, "attempts": 0,
            }))
            .expect("a drill")
        };
        let items = [drill("mistake"), drill("blunder"), drill("blunder")];
        let items: Vec<_> = items.iter().collect();
        let counts: Vec<String> = judgment_counts(&items)
            .into_iter()
            .map(|(_, text)| text)
            .collect();
        assert_eq!(counts, ["2 blunders", "1 mistake"]);
    }
}
