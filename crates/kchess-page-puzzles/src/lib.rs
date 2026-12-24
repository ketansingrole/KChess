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
use kchess_ui::dialog_size::DialogSize;
use kchess_ui::notice::PushNotice as _;
use kchess_ui::text;
use kchess_ui_app::log::ResultExt as _;

use kchess_contracts::calls;
use kchess_contracts::types::{AiKind, AiRequestFields, PuzzleOpening};
use kchess_ui::{chart, dates, theme};
use kchess_ui_app::prefs::{ViewPreference, ViewPreferences};
use kchess_ui_app::{accounts, core, loading, log, network, prefs, quit, settings, timer};
use kchess_ui_board::{ai, board, game, puzzle_board, sound, widgets};
use kchess_ui_data::{puzzle_db, rating_history};
use kchess_ui_nav::page::PageView;
use std::time::Duration;

use gpui_kit::component::button::{Button, ButtonCustomVariant, ButtonVariants as _};
use gpui_kit::component::menu::{DropdownMenu as _, PopupMenuItem};
use gpui_kit::component::searchable_list::{
    SearchableGroup, SearchableListDelegate as _, SearchableVec,
};
use gpui_kit::component::select::{Select, SelectEvent, SelectState};
use gpui_kit::component::{Disableable as _, Icon, IndexPath, Sizable as _, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use kchess_contracts::Level;
use kchess_contracts::types::{
    Puzzle, PuzzleAttempt, PuzzleAttemptOutcome, PuzzleColor, PuzzleDifficulty, PuzzleProgress,
    PuzzleProgressQuery, PuzzleProgressQueryFields, PuzzleTrainMode,
};
use kchess_domain::records::accounts::{ListedAccount, connected_account_index};
use kchess_ui::direction::h_flex;
use shakmaty::Color;

use crate::core::AppCore;
use crate::game::puzzle::{Phase, PuzzleSession, PuzzleStatus, Selection, Step, local_day};
use crate::game::surface::TakesKeys as _;
use crate::puzzle_board::{Feedback, PuzzleBoard, PuzzleBoardEvent};
use crate::puzzle_db::PuzzleDbHandle;
use crate::theme::{Palette, radii, tint};
use kchess_domain::trainer::puzzle_session::{Answer, Detail, Failure, Reply, Request, Resume};
use kchess_ui::icon;
use kchess_ui_nav::play_layout::{PANEL_MAX, PANEL_MIN, PlayLayout, tab_bar, tab_bar_height};
mod daily;
mod history;
mod panel;
mod race;
mod rush;
pub(crate) use rush::RushAction;
mod sets;
mod stats;
mod themes;
mod train;
mod train_view;

use panel::status_panel;
use themes::*;
use train::{Settle, train_theme};

use crate::widgets::Pressable as _;
use crate::widgets::{Choice, Pill, Tone};
use kchess_ui_nav::page::{PageTab, TabInfo};

pub use kchess_contracts::types::PuzzlesTab as Tab;

impl PageTab<PuzzlesPage> for Tab {
    const ALL: &'static [Tab] = Tab::ALL;
    const KEPT: fn(&ViewPreferences) -> Option<Tab> = |prefs| prefs.puzzle_tab;
    const KEEP: fn(Option<Tab>) -> ViewPreference = ViewPreference::PuzzleTab;

    fn info(self) -> TabInfo {
        let (label, title, icon, keywords) = match self {
            Tab::Train => (
                text::NAV_TRAIN,
                text::puzzles::PUZZLE_TRAINING,
                "puzzle",
                "tactics solve themes motifs mate patterns",
            ),
            Tab::Daily => (
                text::puzzles::DAILY,
                text::puzzles::DAILY_PUZZLE,
                "calendar-days",
                "today",
            ),
            Tab::Sets => (
                text::puzzles::SETS,
                text::puzzles::PUZZLE_SETS,
                "repeat",
                "woodpecker repeat rounds same puzzles faster",
            ),
            Tab::Rush => (
                text::puzzles::STORM_STREAK_RUSH,
                text::puzzles::PUZZLE_STORM_STREAK_AND_RUSH,
                "zap",
                "timed race survival",
            ),
            Tab::Stats => (
                text::puzzles::LICHESS_STATS,
                text::puzzles::PUZZLE_STATS,
                "chart-column",
                "rating progress",
            ),
            Tab::History => (
                text::puzzles::PAST_PUZZLES,
                text::puzzles::PAST_PUZZLES,
                "history",
                "solved attempts puzzle history",
            ),
        };
        TabInfo {
            label: label.as_str(),
            title,
            icon,
            keywords,
        }
    }
}

const AUTO_NEXT_DELAY: Duration = Duration::from_millis(800);

const MODES: [(PuzzleTrainMode, kchess_ui::text::Message); 3] = [
    (PuzzleTrainMode::Practice, text::PAGE_PRACTICE),
    (PuzzleTrainMode::Offline, text::puzzles::DOWNLOADED),
    (PuzzleTrainMode::Rated, text::puzzles::RATED),
];
const DIFFICULTIES: [(PuzzleDifficulty, kchess_ui::text::Message); 5] = [
    (PuzzleDifficulty::Easiest, text::puzzles::EASIEST),
    (PuzzleDifficulty::Easier, text::puzzles::EASIER),
    (PuzzleDifficulty::Normal, text::puzzles::NORMAL),
    (PuzzleDifficulty::Harder, text::puzzles::HARDER),
    (PuzzleDifficulty::Hardest, text::puzzles::HARDEST),
];
const COLORS: [(PuzzleColor, kchess_ui::text::Message); 3] = [
    (PuzzleColor::Random, text::puzzles::RANDOM),
    (PuzzleColor::White, text::SIDE_WHITE),
    (PuzzleColor::Black, text::SIDE_BLACK),
];

fn mode_hint(mode: PuzzleTrainMode) -> &'static str {
    match mode {
        PuzzleTrainMode::Offline => text::puzzles::PUZZLES_DOWNLOADED_TO_THIS_COMPUTER.as_str(),
        PuzzleTrainMode::Rated => text::puzzles::RESULTS_AFFECT_YOUR_LICHESS_RATING.as_str(),
        PuzzleTrainMode::Practice => text::puzzles::LICHESS_PUZZLES_UNRATED.as_str(),
    }
}

fn difficulty(cx: &App) -> PuzzleDifficulty {
    crate::prefs::get(cx)
        .puzzle_difficulty
        .unwrap_or(PuzzleDifficulty::Normal)
}

fn color(cx: &App) -> PuzzleColor {
    crate::prefs::get(cx)
        .puzzle_color
        .unwrap_or(PuzzleColor::Random)
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Action {
    Hint,
    Solution,
    Flip,
    CopyFen,
    Analyse,
    Next,
    Rush(RushAction),
}

pub const KEYS: &[kchess_ui_nav::page::PageKey<Action>] = &[
    kchess_ui_nav::page::PageKey {
        action: Action::Hint,
        keys: &["h"],
        shown: kchess_ui::text::Message::verbatim("H"),
        does: text::puzzles::HINT,
    },
    kchess_ui_nav::page::PageKey {
        action: Action::Solution,
        keys: &["s"],
        shown: kchess_ui::text::Message::verbatim("S"),
        does: text::puzzles::SOLUTION,
    },
    kchess_ui_nav::page::PageKey {
        action: Action::Analyse,
        keys: &["a"],
        shown: kchess_ui::text::Message::verbatim("A"),
        does: text::puzzles::ANALYSE_A_FINISHED_PUZZLE,
    },
];

pub struct PuzzlesPage {
    session: PuzzleSession,
    shown_key: u64,
    puzzle: Entity<PuzzleBoard>,
    layout: PlayLayout,
    theme_list: Vec<Theme>,
    theme_select: Entity<SelectState<ThemeChoices>>,
    difficulty_select: Entity<SelectState<Vec<SharedString>>>,
    account_select: Entity<SelectState<Vec<Choice>>>,
    color_select: Entity<SelectState<Vec<SharedString>>>,
    timers: Vec<Task<()>>,
    daily: Option<Entity<daily::DailyPuzzle>>,
    history: Option<Entity<history::PuzzleHistory>>,
    stats: Option<Entity<stats::PuzzleStats>>,
    rush: Option<Entity<rush::PuzzleRush>>,
    sets: Option<Entity<sets::PuzzleSets>>,
    shown_tab: Option<Tab>,
    progress: PuzzleProgress,
    progress_reads: crate::loading::Epoch,
    reviews: std::collections::VecDeque<Puzzle>,
    reviewing: bool,
    started: bool,
    focus: FocusHandle,
    _subscriptions: Vec<Subscription>,
}

impl Focusable for PuzzlesPage {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

fn select_of(
    items: fn() -> Vec<SharedString>,
    chosen: Option<usize>,
    window: &mut Window,
    cx: &mut Context<PuzzlesPage>,
) -> Entity<SelectState<Vec<SharedString>>> {
    cx.new(|cx| {
        kchess_ui::relabel::select(move |_| items(), chosen.map(IndexPath::new), window, cx)
    })
}

type LabelSelect = Entity<SelectState<Vec<SharedString>>>;

fn level_selects(window: &mut Window, cx: &mut Context<PuzzlesPage>) -> (LabelSelect, LabelSelect) {
    let difficulty = difficulty(cx);
    let color = color(cx);
    let difficulty_select = select_of(
        || {
            DIFFICULTIES
                .iter()
                .map(|(_, label)| SharedString::from(*label))
                .collect()
        },
        DIFFICULTIES.iter().position(|(key, _)| *key == difficulty),
        window,
        cx,
    );
    let color_select = select_of(
        || {
            COLORS
                .iter()
                .map(|(_, label)| SharedString::from(*label))
                .collect()
        },
        COLORS.iter().position(|(key, _)| *key == color),
        window,
        cx,
    );
    (difficulty_select, color_select)
}

impl PuzzlesPage {
    fn log_on_quit(cx: &mut Context<Self>) {
        let weak = cx.entity().downgrade();
        crate::quit::on_quit(cx, move |cx| {
            let page = weak.upgrade()?;
            page.update(cx, |page, cx| {
                let record = page.session.invalidate(&local_day()).record?;
                let save = cx.global::<AppCore>().request(calls::RecordPuzzleAttempt {
                    attempt: train::keyed(&record).ok()?,
                });
                Some(
                    Box::pin(async move { save.await.map(|_| ()).map_err(|cause| cause.message) })
                        as crate::quit::BoxedSave,
                )
            })
        });
    }

    fn subscribe_choices(
        theme_select: &Entity<SelectState<ThemeChoices>>,
        difficulty_select: &Entity<SelectState<Vec<SharedString>>>,
        color_select: &Entity<SelectState<Vec<SharedString>>>,
        cx: &mut Context<Self>,
    ) -> Vec<Subscription> {
        vec![
            cx.subscribe(
                theme_select,
                |this, _, event: &SelectEvent<ThemeChoices>, cx| {
                    if let SelectEvent::Confirm(Some(key)) = event {
                        crate::prefs::set(cx, ViewPreference::PuzzleAngle(Some(key.to_string())));
                        this.load_next(cx);
                    }
                },
            ),
            cx.subscribe(
                difficulty_select,
                |this, state, _: &SelectEvent<Vec<SharedString>>, cx| {
                    let row = state
                        .read(cx)
                        .selected_index(cx)
                        .map_or(2, |index| index.row);
                    crate::prefs::set(
                        cx,
                        ViewPreference::PuzzleDifficulty(Some(DIFFICULTIES[row.min(4)].0)),
                    );
                    this.load_next(cx);
                },
            ),
            cx.subscribe(
                color_select,
                |this, state, _: &SelectEvent<Vec<SharedString>>, cx| {
                    let row = state
                        .read(cx)
                        .selected_index(cx)
                        .map_or(0, |index| index.row);
                    crate::prefs::set(cx, ViewPreference::PuzzleColor(Some(COLORS[row.min(2)].0)));
                    this.load_next(cx);
                },
            ),
        ]
    }

    fn follow_accounts(
        puzzle_db: &Entity<crate::puzzle_db::PuzzleDb>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Vec<Subscription> {
        vec![
            cx.observe_in(
                &crate::accounts::handle(cx),
                window,
                |this, accounts, window, cx| {
                    this.shown_tab = None;
                    this.sync_accounts(window, cx);
                    this.show_tab(window, cx);
                    let waiting =
                        matches!(this.session.phase(), Phase::NoAccount | Phase::Reconnect);
                    if waiting && !accounts.read(cx).busy {
                        this.load_next(cx);
                    }
                    cx.notify();
                },
            ),
            cx.observe(puzzle_db, |this, db, cx| {
                if db.read(cx).installed(cx) && this.session.phase() == Phase::NoDatabase {
                    this.load_next(cx);
                }
                cx.notify();
            }),
        ]
    }

    pub(crate) fn new(window: &mut Window, cx: &mut Context<Self>) -> PuzzlesPage {
        crate::prefs::observe(cx, |prefs| {
            (
                prefs.puzzle_tab,
                prefs.puzzle_mode,
                prefs.puzzle_angle.clone(),
                prefs.puzzle_difficulty,
                prefs.puzzle_color,
                prefs.puzzle_account.clone(),
                prefs.puzzle_opening.clone(),
            )
        });
        let theme_list = theme_items(cx);
        let angle = crate::prefs::get(cx)
            .puzzle_angle
            .clone()
            .unwrap_or_else(|| "mix".into());
        let theme_select = cx.new(|cx| {
            let choices = theme_choices(cx);
            let chosen = choices
                .position(&SharedString::from(angle.clone()))
                .or(Some(IndexPath::default()));
            kchess_ui::relabel::select(theme_choices, chosen, window, cx).searchable(true)
        });
        let (difficulty_select, color_select) = level_selects(window, cx);
        let puzzle = cx.new(|cx| {
            let mut board = PuzzleBoard::new(true, window, cx);
            board.take_next();
            board
        });
        let puzzle_db = cx.global::<PuzzleDbHandle>().0.clone();
        let account_select = cx.new(|cx| SelectState::new(Vec::<Choice>::new(), None, window, cx));
        let mut subscriptions = vec![
            cx.observe_global_in::<kchess_ui_app::prefs::Preferences>(
                window,
                |this, window, cx| this.show_tab(window, cx),
            ),
            cx.subscribe(
                &account_select,
                |this, _, event: &SelectEvent<Vec<Choice>>, cx| {
                    if let SelectEvent::Confirm(Some(name)) = event {
                        crate::prefs::set(
                            cx,
                            ViewPreference::PuzzleAccount(Some(name.to_string())),
                        );
                        this.load_next(cx);
                    }
                },
            ),
            cx.subscribe(
                &puzzle,
                |this, _, event: &PuzzleBoardEvent, cx| match event {
                    PuzzleBoardEvent::Move {
                        index,
                        correct,
                        uci,
                    } => {
                        let step = this.session.played(*index, *correct, Some(uci.as_str()));
                        this.follow(step, Settle::Load, cx);
                    }
                    PuzzleBoardEvent::Outcome { win, detail } => this.report(*win, *detail, cx),
                    PuzzleBoardEvent::Done => this.done(cx),
                    PuzzleBoardEvent::Next => this.act(Action::Next, cx),
                },
            ),
        ];
        subscriptions.extend(Self::subscribe_choices(
            &theme_select,
            &difficulty_select,
            &color_select,
            cx,
        ));
        subscriptions.extend(Self::follow_accounts(&puzzle_db, window, cx));
        Self::log_on_quit(cx);
        let mut page = PuzzlesPage {
            session: PuzzleSession::new(),
            shown_key: 0,
            puzzle,
            layout: PlayLayout::under(tab_bar_height::<crate::Tab, _>, cx),
            theme_list,
            theme_select,
            difficulty_select,
            account_select,
            color_select,
            timers: Vec::new(),
            daily: None,
            history: None,
            stats: None,
            rush: None,
            sets: None,
            shown_tab: None,
            progress: PuzzleProgress::default(),
            progress_reads: crate::loading::Epoch::default(),
            reviews: std::collections::VecDeque::new(),
            reviewing: false,
            started: false,
            focus: cx.focus_handle(),
            _subscriptions: subscriptions,
        };
        page.make_tab_view(window, cx);
        page
    }

    pub(crate) fn shown(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.sync_accounts(window, cx);
        self.show_tab(window, cx);
        if let Some(daily) = &self.daily {
            daily.update(cx, |daily, cx| daily.load(false, cx));
        }
        let core = cx.global::<AppCore>().clone();
        let puzzle_db = cx.global::<PuzzleDbHandle>().0.clone();
        puzzle_db.update(cx, |db, cx| db.refresh(cx));
        let progress = core.request(calls::build(|| {
            Ok(calls::PuzzleProgress {
                query: PuzzleProgressQuery::new(PuzzleProgressQueryFields {
                    today: local_day(),
                    limit: 10,
                })?,
            })
        }));
        let first = !self.started;
        self.started = true;
        let read = self.progress_reads.start();
        cx.spawn(async move |this, cx| {
            let progress = progress.await;
            this.update(cx, |this, cx| {
                if let Some(progress) = progress.warn_on_err()
                    && this.progress_reads.is_current(read)
                {
                    this.progress = progress;
                }
                let retry_on_board = this.session.state().is_retry;
                if (first && !retry_on_board) || this.session.phase() == Phase::Idle {
                    this.load_next(cx);
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }
}

impl PuzzlesPage {
    fn history_view(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Entity<history::PuzzleHistory> {
        if let Some(history) = &self.history {
            return history.clone();
        }
        let themes = self.theme_list.clone();
        let history = cx.new(|cx| history::PuzzleHistory::new(themes, window, cx));
        self._subscriptions.push(cx.subscribe_in(
            &history,
            window,
            |this, _, event: &history::HistoryEvent, window, cx| match event {
                history::HistoryEvent::Retry(puzzle) => this.retry(puzzle.clone(), cx),
                history::HistoryEvent::Analyse(puzzle, wrong) => kchess_ui_board::analysis::open(
                    kchess_ui_board::analysis::Open::Puzzle {
                        puzzle: puzzle.clone(),
                        wrong_moves: wrong.clone(),
                    },
                    window,
                    cx,
                ),
                history::HistoryEvent::Train => {
                    Tab::Train.store(cx);
                    cx.notify();
                }
                history::HistoryEvent::Reconnect => {
                    crate::accounts::handle(cx)
                        .update(cx, |accounts, cx| accounts.connect(window, cx));
                }
            },
        ));
        self.history = Some(history.clone());
        history
    }

    fn rush_view(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Entity<rush::PuzzleRush> {
        if let Some(rush) = &self.rush {
            return rush.clone();
        }
        let stats = self.stats_view(window, cx);
        let rush = cx.new(|cx| rush::PuzzleRush::new(stats, window, cx));
        self.rush = Some(rush.clone());
        rush
    }

    fn sets_view(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Entity<sets::PuzzleSets> {
        let themes = self.theme_list.clone();
        self.sets
            .get_or_insert_with(|| cx.new(|cx| sets::PuzzleSets::new(themes, window, cx)))
            .clone()
    }

    fn show_tab(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.make_tab_view(window, cx);
        let tab = Tab::stored(cx);
        if self.shown_tab == Some(tab) {
            return;
        }
        match tab {
            Tab::History => {
                let history = self.history_view(window, cx);
                let account = self.account(cx);
                history.update(cx, |history, cx| history.shown(account, cx));
            }
            Tab::Stats | Tab::Rush => {
                let stats = self.stats_view(window, cx);
                let (account, accounts) = (self.account(cx), self.accounts(cx));
                stats.update(cx, |stats, cx| stats.shown(account, accounts, window, cx));
            }
            Tab::Sets => {
                let sets = self.sets_view(window, cx);
                sets.update(cx, |sets, cx| sets.shown(cx));
            }
            Tab::Train | Tab::Daily => {}
        }
        if self.shown_tab == Some(Tab::Sets)
            && let Some(sets) = &self.sets
        {
            sets.update(cx, |sets, cx| sets.leave(cx));
        }
        if self.shown_tab == Some(Tab::Rush)
            && let Some(rush) = &self.rush
        {
            rush.update(cx, |rush, cx| rush.leave(cx));
        }
        self.shown_tab = Some(tab);
        cx.notify();
    }

    fn make_tab_view(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        match Tab::stored(cx) {
            Tab::Daily => {
                self.daily_view(window, cx);
            }
            Tab::History => {
                self.history_view(window, cx);
            }
            Tab::Stats => {
                self.stats_view(window, cx);
            }
            Tab::Rush => {
                self.rush_view(window, cx);
            }
            Tab::Sets => {
                self.sets_view(window, cx);
            }
            Tab::Train => {}
        }
    }

    fn daily_view(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Entity<daily::DailyPuzzle> {
        if let Some(daily) = &self.daily {
            return daily.clone();
        }
        let themes = self.theme_list.clone();
        let daily = cx.new(|cx| daily::DailyPuzzle::new(themes, window, cx));
        self._subscriptions.push(cx.subscribe_in(
            &daily,
            window,
            |this, _, event: &daily::DailyEvent, window, cx| match event {
                daily::DailyEvent::UseDownloaded => this.use_downloaded(window, cx),
            },
        ));
        self.daily = Some(daily.clone());
        daily
    }

    #[cfg(any(test, feature = "test-support"))]
    pub fn board(&self) -> Entity<PuzzleBoard> {
        self.puzzle.clone()
    }

    #[cfg(any(test, feature = "test-support"))]
    pub fn current_puzzle(&self) -> Option<String> {
        self.session.current().map(|puzzle| puzzle.id.clone())
    }

    #[cfg(any(test, feature = "test-support"))]
    pub fn puzzle_key(&self) -> u64 {
        self.session.puzzle_key()
    }

    #[cfg(any(test, feature = "test-support"))]
    pub fn viewing(&self, cx: &App) -> Option<usize> {
        self.puzzle.read(cx).viewing()
    }

    fn shown_board(&self, cx: &App) -> Option<(Entity<PuzzleBoard>, bool)> {
        match Tab::stored(cx) {
            Tab::Train => (self.puzzle.read(cx).puzzle().is_some()
                && self.session.phase() == Phase::Ready)
                .then(|| (self.puzzle.clone(), true)),
            Tab::Daily => self
                .daily
                .as_ref()
                .and_then(|daily| daily.read(cx).shown_board())
                .map(|board| (board, false)),
            Tab::Sets => self
                .sets
                .as_ref()
                .and_then(|sets| sets.read(cx).shown_board()),
            Tab::Rush | Tab::Stats | Tab::History => None,
        }
    }

    pub fn run_going(&self, cx: &App) -> bool {
        self.rush
            .as_ref()
            .is_some_and(|rush| rush.read(cx).running())
    }

    fn shown_rush(&self, cx: &App) -> Option<Entity<rush::PuzzleRush>> {
        (Tab::stored(cx) == Tab::Rush)
            .then(|| self.rush.clone())
            .flatten()
    }

    pub(crate) fn act(&mut self, action: Action, cx: &mut Context<Self>) {
        if !self.actions(cx).contains(&action) {
            return;
        }
        if let Action::Rush(action) = action {
            if let Some(rush) = self.shown_rush(cx) {
                rush.update(cx, |rush, cx| rush.act(action, cx));
            }
            return;
        }
        let Some((board, _)) = self.shown_board(cx) else {
            return;
        };
        match action {
            Action::Hint => board.update(cx, |board, cx| board.hint(cx)),
            Action::Solution => board.update(cx, |board, cx| board.show_solution(cx)),
            Action::Flip => board.update(cx, |board, cx| board.flip(cx)),
            Action::Next => match (Tab::stored(cx), &self.sets) {
                (Tab::Sets, Some(sets)) => sets.update(cx, |sets, cx| sets.next(cx)),
                _ => self.next(cx),
            },
            Action::Analyse | Action::CopyFen | Action::Rush(_) => {}
        }
    }

    fn copy_fen(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(fen) = self
            .shown_board(cx)
            .and_then(|(board, _)| board.read(cx).shown_fen())
        else {
            return;
        };
        cx.write_to_clipboard(ClipboardItem::new_string(fen));
        window.push_notice(text::puzzles::FEN_COPIED, cx);
    }

    pub(crate) fn analyse(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.actions(cx).contains(&Action::Analyse) {
            return;
        }
        let Some((board, _)) = self.shown_board(cx) else {
            return;
        };
        let board = board.read(cx);
        let Some(puzzle) = board.puzzle().map(|shown| shown.puzzle.clone()) else {
            return;
        };
        let wrong = board.wrong_moves().to_vec();
        window.defer(cx, move |window, cx| {
            kchess_ui_board::analysis::open(
                kchess_ui_board::analysis::Open::Puzzle {
                    puzzle,
                    wrong_moves: wrong,
                },
                window,
                cx,
            )
        });
    }

    fn key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        if event.keystroke.modifiers.modified() {
            return;
        }
        let again = Action::Rush(RushAction::Again);
        if matches!(event.keystroke.key.as_str(), "enter" | "space")
            && crate::board::page_has_keys(&self.focus, window, cx)
            && self.actions(cx).contains(&again)
        {
            self.act(again, cx);
            cx.stop_propagation();
            return;
        }
        if matches!(event.keystroke.key.as_str(), "enter" | "space")
            && self.actions(cx).contains(&Action::Next)
            && self.shown_board(cx).is_some_and(|(board, _)| {
                let board = board.read(cx);
                board.over()
                    && (crate::board::page_has_keys(&self.focus, window, cx)
                        || board.move_field_focused(window, cx))
            })
        {
            self.act(Action::Next, cx);
            cx.stop_propagation();
            return;
        }
        if !crate::board::page_has_keys(&self.focus, window, cx) {
            return;
        }
        if let Some(action) = kchess_ui_nav::page::page_key(KEYS, &event.keystroke.key)
            && self.actions(cx).contains(&action)
        {
            match action {
                Action::Analyse => self.analyse(window, cx),
                action => self.act(action, cx),
            }
            cx.stop_propagation();
            return;
        }
        if let Some((board, _)) = self.shown_board(cx)
            && board.update(cx, |board, cx| board.step(&event.keystroke.key, cx))
        {
            cx.stop_propagation();
        }
    }

    fn train_opening(&mut self, name: &str, window: &mut Window, cx: &mut Context<Self>) {
        let key = kchess_domain::training::openings::opening_key(name);
        Self::choose_opening(&key, name, cx);
        self.opening_chosen(window, cx);
    }

    pub(crate) fn open_puzzle(&mut self, id: String, window: &mut Window, cx: &mut Context<Self>) {
        Tab::Daily.store(cx);
        self.daily_view(window, cx)
            .update(cx, |daily, cx| daily.open(id, cx));
        cx.notify();
    }
}

impl Render for PuzzlesPage {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let palette = *cx.global::<Palette>();
        let tab = Tab::stored(cx);
        let tab_row = tab_bar::<Tab, _>("puzzle-tabs", window, cx);
        let made = match tab {
            Tab::Daily => Some(self.daily.clone().map(AnyView::from)),
            Tab::History => Some(self.history.clone().map(AnyView::from)),
            Tab::Stats => Some(self.stats.clone().map(AnyView::from)),
            Tab::Rush => Some(self.rush.clone().map(AnyView::from)),
            Tab::Sets => Some(self.sets.clone().map(AnyView::from)),
            Tab::Train => None,
        };
        let body = match made {
            Some(Some(view)) => view.into_any_element(),
            Some(None) => div().into_any_element(),
            None => self.render_train(window, cx, &palette),
        };
        v_flex()
            .size_full()
            .track_focus(&self.focus)
            .on_key_down(cx.listener(Self::key))
            .takes_keys(&self.focus)
            .child(tab_row)
            .child(div().flex_1().min_h_0().child(body))
    }
}

impl kchess_ui_nav::page::PageAction for Action {
    fn info(&self) -> kchess_ui_nav::page::ActionInfo {
        use kchess_ui_nav::page::ActionInfo;
        let (id, label, glyph, keywords) = match self {
            Action::Hint => ("hint", text::puzzles::HINT, "lightbulb", "clue help"),
            Action::Solution => (
                "solution",
                text::puzzles::SOLUTION,
                "eye",
                "show answer give up",
            ),
            Action::Flip => return ActionInfo::flip("puzzle:flip"),
            Action::CopyFen => {
                return ActionInfo::new(
                    "puzzle:copy-fen",
                    text::puzzles::COPY_FEN,
                    "copy",
                    "position clipboard",
                )
                .role(kchess_ui_nav::page::ActionRole::Copy);
            }
            Action::Analyse => (
                "analyse",
                text::PAGE_ANALYSIS,
                "microscope",
                "analyse study review",
            ),
            Action::Next => (
                "next",
                text::puzzles::NEXT_PUZZLE,
                "arrow-right",
                "another skip",
            ),
            Action::Rush(action) => match action {
                RushAction::Start => (
                    "rush-start",
                    text::puzzles::START_RUN,
                    "play",
                    "storm streak rush begin",
                ),
                RushAction::Skip => (
                    "rush-skip",
                    text::puzzles::SKIP_PUZZLE,
                    "skip-forward",
                    "pass",
                ),
                RushAction::End => (
                    "rush-end",
                    text::puzzles::END_RUN,
                    "flag",
                    "stop finish quit",
                ),
                RushAction::Again => (
                    "rush-again",
                    text::puzzles::PLAY_AGAIN,
                    "rotate-ccw",
                    "restart retry",
                ),
                RushAction::Back => (
                    "rush-back",
                    text::puzzles::BACK_TO_MODES,
                    "arrow-left",
                    "menu",
                ),
            },
        };
        ActionInfo::new(format!("puzzle:{id}"), label, glyph, keywords)
    }
}

impl PageView for PuzzlesPage {
    const PAGE: kchess_ui_nav::page::Page = kchess_ui_nav::page::Page::Puzzles;

    type Action = Action;

    fn create(window: &mut Window, cx: &mut Context<Self>) -> Self {
        PuzzlesPage::new(window, cx)
    }

    fn follow(
        &mut self,
        link: kchess_ui_nav::link::Link,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match link {
            kchess_ui_nav::link::Link::ReviewPuzzles(puzzles) => self.review(puzzles, cx),
            kchess_ui_nav::link::Link::OpeningPuzzles(name) => {
                self.train_opening(&name, window, cx)
            }
            _ => {}
        }
    }

    fn shown(this: &Entity<Self>, _again: bool, window: &mut Window, cx: &mut App) {
        this.update(cx, |puzzles, cx| puzzles.shown(window, cx));
    }

    fn hidden(this: &Entity<Self>, _window: &mut Window, cx: &mut App) {
        this.update(cx, |puzzles, cx| {
            if puzzles.shown_tab == Some(Tab::Sets)
                && let Some(sets) = &puzzles.sets
            {
                sets.update(cx, |sets, cx| sets.leave(cx));
                puzzles.shown_tab = None;
            }
        });
    }

    fn location(&self, cx: &App) -> Option<SharedString> {
        Tab::location(cx)
    }

    fn actions(&self, cx: &App) -> Vec<Action> {
        if let Some(rush) = self.shown_rush(cx) {
            return rush
                .read(cx)
                .actions(cx)
                .into_iter()
                .map(Action::Rush)
                .collect();
        }
        let Some((board, train)) = self.shown_board(cx) else {
            return Vec::new();
        };
        let mut actions = Vec::new();
        if board.read(cx).playing() {
            actions.extend([Action::Hint, Action::Solution]);
        }
        actions.extend([Action::Flip, Action::CopyFen]);
        if board.read(cx).status().is_over() {
            actions.push(Action::Analyse);
        }
        if train {
            actions.push(Action::Next);
        }
        actions
    }

    fn act(this: &Entity<Self>, action: Action, window: &mut Window, cx: &mut App) {
        this.update(cx, |page, cx| match action {
            Action::Analyse => page.analyse(window, cx),
            Action::CopyFen => page.copy_fen(window, cx),
            action => page.act(action, cx),
        });
    }

    fn places(_: &App) -> Vec<kchess_ui_nav::page::PageCommand> {
        kchess_ui_nav::page::tab_places::<Self, Tab>("puzzles", |_, _, _, cx| cx.notify())
    }
}

pub fn signed_out(accounts_left: bool, cx: &mut App) {
    crate::prefs::set(cx, ViewPreference::PuzzleAccount(None));
    if !accounts_left {
        crate::prefs::set(cx, ViewPreference::PuzzleMode(None));
        crate::prefs::set(cx, (Tab::KEEP)(None));
    }
}

pub fn open_puzzle(id: String, window: &mut Window, cx: &mut App) {
    kchess_ui_nav::shell::show::<PuzzlesPage>(window, cx, move |puzzles, window, cx| {
        puzzles.open_puzzle(id, window, cx)
    });
}

pub fn open_race(id: String, window: &mut Window, cx: &mut App) {
    kchess_ui_nav::shell::show::<PuzzlesPage>(window, cx, move |_, window, cx| {
        let results = cx.new(|cx| race::RaceResults::new(id, cx));
        crate::widgets::open_dialog(window, cx, move |modal, _, _| {
            modal
                .title(text::puzzles::PUZZLE_RACE)
                .w(DialogSize::Small)
                .child(results.clone())
        });
    });
}

#[cfg(test)]
mod tests;
