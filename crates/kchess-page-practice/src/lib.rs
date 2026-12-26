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

use kchess_ui::text;
use kchess_ui::theme;
use kchess_ui_app::{core, loading, log, prefs, reviews, settings, studies, timer};
use kchess_ui_board::{
    board, game, live_game, notation, position_engine, puzzle_board, sound, voice, widgets,
};
use kchess_ui_data::{game_db, game_db_list, player_search};

mod classics;
#[cfg_attr(
    not(feature = "test-support"),
    allow(unreachable_pub, reason = "public for the end-to-end tests")
)]
mod coordinates;
mod courses;
mod endgame_board;
#[cfg_attr(
    not(feature = "test-support"),
    allow(unreachable_pub, reason = "public for the end-to-end tests")
)]
mod endgame_drills;
mod endgames;
mod engine_move;
#[cfg_attr(
    not(feature = "test-support"),
    allow(unreachable_pub, reason = "public for the end-to-end tests")
)]
mod guess;
mod guess_db;
mod guess_find;
#[cfg_attr(
    not(feature = "test-support"),
    allow(unreachable_pub, reason = "public for the end-to-end tests")
)]
mod knight;
#[cfg_attr(
    not(feature = "test-support"),
    allow(unreachable_pub, reason = "public for the end-to-end tests")
)]
mod lesson;
mod lessons;
#[cfg_attr(
    not(feature = "test-support"),
    allow(unreachable_pub, reason = "public for the end-to-end tests")
)]
mod mistakes;
#[cfg_attr(
    not(feature = "test-support"),
    allow(unreachable_pub, reason = "public for the end-to-end tests")
)]
mod repertoire;
mod run;
#[cfg_attr(
    not(feature = "test-support"),
    allow(unreachable_pub, reason = "public for the end-to-end tests")
)]
mod square_color;
mod under_board;
#[cfg_attr(
    not(feature = "test-support"),
    allow(unreachable_pub, reason = "public for the end-to-end tests")
)]
mod visualise;

#[cfg(feature = "test-support")]
pub use {
    coordinates::Coordinates, mistakes::MistakeAction, repertoire::Repertoire, visualise::Visualise,
};

use gpui_kit::component::v_flex;
use gpui_kit::*;
use kchess_contracts::types::{InsightsQueryFields, MissedTactic};

use crate::game::surface::TakesKeys as _;
use gpui_kit::prelude::FluentBuilder as _;
use kchess_ui_nav::link::Link;
use kchess_ui_nav::page::{
    ActionInfo, Page, PageAction, PageCommand, PageTab, PageView, TabInfo, ViewPreference,
    ViewPreferences,
};
use kchess_ui_nav::play_layout::tab_bar;

pub use kchess_contracts::types::PracticeTab as Tab;

impl PageTab<PracticePage> for Tab {
    const ALL: &'static [Tab] = Tab::ALL;
    const KEPT: fn(&ViewPreferences) -> Option<Tab> = |prefs| prefs.practice_tab;
    const KEEP: fn(Option<Tab>) -> ViewPreference = ViewPreference::PracticeTab;

    fn info(self) -> TabInfo {
        let (label, title, icon, keywords) = match self {
            Tab::Coordinates => (
                text::practice::COORDINATES,
                text::practice::BOARD_COORDINATES,
                "table-cell-center",
                "squares names",
            ),
            Tab::Colors => (
                text::practice::SQUARE_COLOURS,
                text::practice::SQUARE_COLOURS,
                "contrast",
                "light dark",
            ),
            Tab::Knight => (
                text::practice::KNIGHT_PATHS,
                text::practice::KNIGHT_PATHS,
                "crown",
                "knight tour",
            ),
            Tab::Visualise => (
                text::practice::VISUALISE,
                text::practice::VISUALISE,
                "eye",
                "visualize blindfold calculate moves",
            ),
            Tab::Lessons => (
                text::practice::LESSONS,
                text::practice::LESSONS,
                "book-open",
                "learn basics rules pieces tactics fork pin skewer",
            ),
            Tab::Endgames => (
                text::practice::ENDGAMES,
                text::practice::ENDGAME_DRILLS,
                "chess-king",
                "mate technique",
            ),
            Tab::Openings => (
                text::practice::REPERTOIRE,
                text::practice::REPERTOIRE_TRAINER,
                "book-marked",
                "opening drill study",
            ),
            Tab::Mistakes => (
                text::YOUR_MISTAKES,
                text::YOUR_MISTAKES,
                "book-alert",
                "blunders review",
            ),
            Tab::Guess => (
                text::practice::GUESS_THE_MOVE,
                text::practice::GUESS_THE_MOVE,
                "target",
                "master games predict",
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

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Action {
    Drill(endgame_drills::DrillAction),
    Lesson(lesson::LessonAction),
    Repertoire(repertoire::RepertoireAction),
    Mistakes(mistakes::MistakeAction),
}

pub struct PracticePage {
    coordinates: Option<Entity<coordinates::Coordinates>>,
    colors: Option<Entity<square_color::SquareColors>>,
    knight: Option<Entity<knight::KnightPaths>>,
    visualise: Option<Entity<visualise::Visualise>>,
    lessons: Option<Entity<lessons::Lessons>>,
    repertoire: Option<Entity<repertoire::Repertoire>>,
    endgames: Option<Entity<endgames::Endgames>>,
    mistakes: Option<Entity<mistakes::Mistakes>>,
    guess: Option<Entity<guess::GuessMoves>>,
    shown_tab: Option<Tab>,
    focus: FocusHandle,
    _subscriptions: Vec<Subscription>,
}

impl Focusable for PracticePage {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl PracticePage {
    pub(crate) fn new(window: &mut Window, cx: &mut Context<Self>) -> PracticePage {
        crate::prefs::observe(cx, |prefs| prefs.practice_tab);
        let mut page = PracticePage {
            coordinates: None,
            colors: None,
            knight: None,
            visualise: None,
            lessons: None,
            repertoire: None,
            endgames: None,
            mistakes: None,
            guess: None,
            shown_tab: None,
            focus: cx.focus_handle(),
            _subscriptions: vec![cx.observe_global_in::<crate::prefs::Preferences>(
                window,
                |this, window, cx| {
                    this.make_tab_view(window, cx);
                    this.follow_tab(cx);
                },
            )],
        };
        page.make_tab_view(window, cx);
        kchess_ui::with_window(cx, |page, window, cx| {
            page.make_tab_view(window, cx);
            cx.notify();
        });
        page
    }

    fn follow_tab(&mut self, cx: &mut Context<Self>) {
        let tab = Tab::stored(cx);
        if self.shown_tab == Some(tab) {
            return;
        }
        self.shown_tab = Some(tab);
        if tab == Tab::Mistakes
            && let Some(mistakes) = &self.mistakes
        {
            mistakes.update(cx, |mistakes, cx| mistakes.shown(cx));
        }
    }

    pub(crate) fn drills(&self, cx: &App) -> Option<Entity<endgame_drills::EndgameDrills>> {
        if Tab::stored(cx) != Tab::Endgames {
            return None;
        }
        self.endgames.as_ref()?.read(cx).shown_drills(cx)
    }

    #[cfg(any(test, feature = "test-support"))]
    pub fn coordinates(&self) -> Option<Entity<coordinates::Coordinates>> {
        self.coordinates.clone()
    }

    #[cfg(any(test, feature = "test-support"))]
    pub fn colors(&self) -> Option<Entity<square_color::SquareColors>> {
        self.colors.clone()
    }

    #[cfg(any(test, feature = "test-support"))]
    pub fn knight(&self) -> Option<Entity<knight::KnightPaths>> {
        self.knight.clone()
    }

    #[cfg(any(test, feature = "test-support"))]
    pub fn visualise(&self) -> Option<Entity<visualise::Visualise>> {
        self.visualise.clone()
    }

    #[cfg(any(test, feature = "test-support"))]
    pub fn mistakes(&self) -> Option<Entity<mistakes::Mistakes>> {
        self.mistakes.clone()
    }

    #[cfg(any(test, feature = "test-support"))]
    pub fn repertoire(&self) -> Option<Entity<repertoire::Repertoire>> {
        self.repertoire.clone()
    }

    #[cfg(any(test, feature = "test-support"))]
    pub fn endgame_drills(&self, cx: &App) -> Option<Entity<endgame_drills::EndgameDrills>> {
        self.drills(cx)
    }

    #[cfg(any(test, feature = "test-support"))]
    pub fn lesson(&self, cx: &App) -> Option<Entity<lesson::Lesson>> {
        self.shown_lesson(cx)
    }

    #[cfg(any(test, feature = "test-support"))]
    pub fn guess(&self) -> Option<Entity<guess::GuessMoves>> {
        self.guess.clone()
    }

    pub(crate) fn guess_moves(
        &mut self,
        pgn: &str,
        side: Option<shakmaty::Color>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        Tab::Guess.store(cx);
        let guess = self
            .guess
            .get_or_insert_with(|| cx.new(|cx| guess::GuessMoves::new(window, cx)))
            .clone();
        guess.update(cx, |guess, cx| guess.load(pgn, side, cx));
        cx.notify();
    }

    fn shown_lesson(&self, cx: &App) -> Option<Entity<lesson::Lesson>> {
        match Tab::stored(cx) {
            Tab::Lessons => self.lessons.as_ref()?.read(cx).shown_lesson(cx),
            Tab::Endgames => self.endgames.as_ref()?.read(cx).shown_lesson(cx),
            _ => None,
        }
    }

    pub(crate) fn act(&mut self, action: Action, window: &mut Window, cx: &mut Context<Self>) {
        match action {
            Action::Drill(action) => {
                if let Some(drills) = self.drills(cx) {
                    drills.update(cx, |drills, cx| drills.act(action, cx));
                }
            }
            Action::Lesson(action) => {
                if let Some(lesson) = self.shown_lesson(cx) {
                    lesson.update(cx, |lesson, cx| lesson.act(action, cx));
                }
            }
            Action::Mistakes(action) => {
                if Tab::stored(cx) != Tab::Mistakes {
                    return;
                }
                if let Some(mistakes) = self.mistakes.clone() {
                    mistakes.update(cx, |mistakes, cx| mistakes.act(action, cx));
                }
            }
            Action::Repertoire(action) => {
                if Tab::stored(cx) != Tab::Openings {
                    return;
                }
                if let Some(repertoire) = self.repertoire.clone() {
                    repertoire.update(cx, |repertoire, cx| repertoire.act(action, window, cx));
                }
            }
        }
    }

    pub(crate) fn your_endgames(&mut self, positions: Vec<String>, cx: &mut Context<Self>) {
        Tab::Endgames.store(cx);
        let endgames = self
            .endgames
            .get_or_insert_with(|| cx.new(endgames::Endgames::new))
            .clone();
        endgames.update(cx, |endgames, cx| endgames.show_yours(positions, cx));
        cx.notify();
    }

    pub(crate) fn missed_endgames(&mut self, cx: &mut Context<Self>) {
        Tab::Endgames.store(cx);
        let endgames = self
            .endgames
            .get_or_insert_with(|| cx.new(endgames::Endgames::new))
            .clone();
        endgames.update(cx, |endgames, cx| endgames.show_due(cx));
        cx.notify();
    }

    pub(crate) fn practise_tactic(
        &mut self,
        query: InsightsQueryFields,
        tactic: MissedTactic,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.shown_tab = Some(Tab::Mistakes);
        Tab::Mistakes.store(cx);
        let mistakes = self
            .mistakes
            .get_or_insert_with(|| cx.new(|cx| mistakes::Mistakes::new(window, cx)))
            .clone();
        mistakes.update(cx, |mistakes, cx| {
            mistakes.practise_tactic(query, tactic, cx)
        });
        cx.notify();
    }

    pub(crate) fn show_tab(&mut self, tab: Tab, _: &mut Window, cx: &mut Context<Self>) {
        tab.store(cx);
        cx.notify();
    }

    fn make_tab_view(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        match Tab::stored(cx) {
            Tab::Coordinates => {
                self.coordinates
                    .get_or_insert_with(|| cx.new(|cx| coordinates::Coordinates::new(window, cx)));
            }
            Tab::Colors => {
                self.colors
                    .get_or_insert_with(|| cx.new(square_color::SquareColors::new));
            }
            Tab::Knight => {
                self.knight
                    .get_or_insert_with(|| cx.new(|cx| knight::KnightPaths::new(window, cx)));
            }
            Tab::Visualise => {
                self.visualise
                    .get_or_insert_with(|| cx.new(|cx| visualise::Visualise::new(window, cx)));
            }
            Tab::Lessons => {
                self.lessons
                    .get_or_insert_with(|| cx.new(lessons::Lessons::new));
            }
            Tab::Endgames => {
                self.endgames
                    .get_or_insert_with(|| cx.new(endgames::Endgames::new));
            }
            Tab::Openings => {
                self.repertoire
                    .get_or_insert_with(|| cx.new(|cx| repertoire::Repertoire::new(window, cx)));
            }
            Tab::Guess => {
                self.guess
                    .get_or_insert_with(|| cx.new(|cx| guess::GuessMoves::new(window, cx)));
            }
            Tab::Mistakes => {
                self.mistakes
                    .get_or_insert_with(|| cx.new(|cx| mistakes::Mistakes::new(window, cx)));
            }
        }
    }

    fn body(&self, tab: Tab) -> AnyElement {
        let view: Option<AnyView> = match tab {
            Tab::Coordinates => self.coordinates.clone().map(Into::into),
            Tab::Colors => self.colors.clone().map(Into::into),
            Tab::Knight => self.knight.clone().map(Into::into),
            Tab::Visualise => self.visualise.clone().map(Into::into),
            Tab::Lessons => self.lessons.clone().map(Into::into),
            Tab::Endgames => self.endgames.clone().map(Into::into),
            Tab::Openings => self.repertoire.clone().map(Into::into),
            Tab::Guess => self.guess.clone().map(Into::into),
            Tab::Mistakes => self.mistakes.clone().map(Into::into),
        };
        view.map_or_else(|| div().into_any_element(), IntoElement::into_any_element)
    }

    fn key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        match Tab::stored(cx) {
            Tab::Coordinates => {
                if let Some(drill) = &self.coordinates {
                    drill.update(cx, |drill, cx| drill.key(event, window, cx));
                }
            }
            Tab::Colors => {
                if let Some(drill) = &self.colors {
                    drill.update(cx, |drill, cx| drill.key(event, window, cx));
                }
            }
            Tab::Visualise => {
                if let Some(drill) = &self.visualise {
                    drill.update(cx, |drill, cx| drill.key(event, window, cx));
                }
            }
            Tab::Lessons | Tab::Endgames
                if crate::board::page_has_keys(&self.focus, window, cx)
                    && !event.keystroke.modifiers.modified()
                    && matches!(event.keystroke.key.as_str(), "enter" | "space") =>
            {
                let next = self
                    .shown_lesson(cx)
                    .and_then(|lesson| lesson.read(cx).next_on_return());
                if let Some(next) = next {
                    self.act(Action::Lesson(next), window, cx);
                    cx.stop_propagation();
                }
            }
            Tab::Mistakes
                if crate::board::page_has_keys(&self.focus, window, cx)
                    && !event.keystroke.modifiers.modified() =>
            {
                if let Some(mistakes) = &self.mistakes
                    && mistakes.update(cx, |mistakes, cx| mistakes.key(&event.keystroke.key, cx))
                {
                    cx.stop_propagation();
                }
            }
            _ => {}
        }
    }
}

impl Render for PracticePage {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let tab = Tab::stored(cx);
        let tabs = tab_bar::<Tab, _>("practice-tabs", window, cx);
        let body = self.body(tab);
        v_flex()
            .size_full()
            .track_focus(&self.focus)
            .on_key_down(cx.listener(Self::key))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _, window, cx| {
                    if matches!(
                        Tab::stored(cx),
                        Tab::Coordinates | Tab::Colors | Tab::Visualise
                    ) {
                        window.focus(&this.focus, cx)
                    }
                }),
            )
            .when(
                matches!(
                    Tab::stored(cx),
                    Tab::Lessons | Tab::Endgames | Tab::Mistakes
                ),
                |page| page.takes_keys(&self.focus),
            )
            .child(tabs)
            .child(div().flex_1().min_h_0().child(body))
    }
}

impl PageAction for Action {
    fn info(&self) -> ActionInfo {
        use endgame_drills::DrillAction;
        use kchess_ui::text::practice::{
            ALL_COURSES, FORGET_MISTAKES, HINT, HINT_PIECE_TO_MOVE, NEXT, NEXT_CHAPTER,
            NEXT_DUE_POSITION, PRACTICE_DUE_POSITIONS, PREVIOUS_STEP, RESTART, RESTART_LINE,
            REVIEW_DUE_LINES, REVIEW_EARLY, SAVE_AS_STUDY, SHOW_MOVE, SHOW_SOLUTION, TAKE_BACK,
        };
        use lesson::LessonAction;
        use mistakes::MistakeAction;
        use repertoire::RepertoireAction;
        let (id, label, glyph, keywords) = match *self {
            Action::Drill(DrillAction::Hint) => ("hint", HINT, "lightbulb", "help best move"),
            Action::Drill(DrillAction::TakeBack) => ("takeback", TAKE_BACK, "undo-2", "undo"),
            Action::Drill(DrillAction::Flip) => return ActionInfo::flip("practice:flip"),
            Action::Drill(DrillAction::Restart) => ("restart", RESTART, "rotate-ccw", "again"),
            Action::Lesson(LessonAction::Back) => {
                ("courses", ALL_COURSES, "chevron-left", "back lessons")
            }
            Action::Lesson(LessonAction::Hint) => ("lesson-hint", HINT, "lightbulb", "help"),
            Action::Lesson(LessonAction::TakeBack) => {
                ("lesson-takeback", TAKE_BACK, "undo-2", "undo")
            }
            Action::Lesson(LessonAction::Flip) => return ActionInfo::flip("practice:lesson-flip"),
            Action::Lesson(LessonAction::Retry) => {
                ("retry", text::TRY_AGAIN, "rotate-cw", "again retry")
            }
            Action::Lesson(LessonAction::Previous) => {
                ("previous", PREVIOUS_STEP, "chevron-left", "back")
            }
            Action::Lesson(LessonAction::Next) => ("next-step", NEXT, "chevron-right", "step"),
            Action::Lesson(LessonAction::NextChapter) => {
                ("next-chapter", NEXT_CHAPTER, "chevron-right", "lesson")
            }
            Action::Repertoire(RepertoireAction::ShowMove) => {
                ("show-move", SHOW_MOVE, "lightbulb", "hint answer")
            }
            Action::Repertoire(RepertoireAction::Restart) => {
                ("restart-line", RESTART_LINE, "rotate-ccw", "new line again")
            }
            Action::Repertoire(RepertoireAction::Review) => (
                "review-due",
                REVIEW_DUE_LINES,
                "calendar-days",
                "spaced repetition schedule",
            ),
            Action::Repertoire(RepertoireAction::Forget) => {
                ("forget", FORGET_MISTAKES, "eraser", "clear misses")
            }
            Action::Repertoire(RepertoireAction::Save) => {
                ("save", SAVE_AS_STUDY, "save", "keep opening")
            }
            Action::Mistakes(MistakeAction::Flip) => {
                return ActionInfo::flip("practice:mistake-flip");
            }
            Action::Mistakes(MistakeAction::Hint) => {
                ("mistake-hint", HINT_PIECE_TO_MOVE, "lightbulb", "help")
            }
            Action::Mistakes(MistakeAction::Solution) => {
                ("solution", SHOW_SOLUTION, "eye", "answer")
            }
            Action::Mistakes(MistakeAction::Next) => {
                ("next", NEXT_DUE_POSITION, "arrow-right", "mistake")
            }
            Action::Mistakes(MistakeAction::Due) => {
                ("due", PRACTICE_DUE_POSITIONS, "target", "mistakes start")
            }
            Action::Mistakes(MistakeAction::Early) => {
                ("early", REVIEW_EARLY, "fast-forward", "mistakes ahead")
            }
        };
        ActionInfo::new(format!("practice:{id}"), label, glyph, keywords)
    }
}

impl PageView for PracticePage {
    const PAGE: Page = Page::Practice;

    type Action = Action;

    fn create(window: &mut Window, cx: &mut Context<Self>) -> Self {
        PracticePage::new(window, cx)
    }

    fn location(&self, cx: &App) -> Option<SharedString> {
        Tab::location(cx)
    }

    fn follow(&mut self, link: Link, window: &mut Window, cx: &mut Context<Self>) {
        match link {
            Link::Mistakes => self.show_tab(Tab::Mistakes, window, cx),
            Link::MissedEndgames => self.missed_endgames(cx),
            Link::TrainStudy(study) => {
                repertoire::choose_study(study, None, cx);
                self.show_tab(Tab::Openings, window, cx);
            }
            Link::ReviewStudy { study, color } => {
                repertoire::choose_study(study, Some(color), cx);
                self.show_tab(Tab::Openings, window, cx);
            }
            Link::TrainOpening(choice) => {
                repertoire::choose_opening(choice, cx);
                self.show_tab(Tab::Openings, window, cx);
            }
            Link::GuessMoves { pgn, side } => self.guess_moves(&pgn, side, window, cx),
            Link::PractiseTactic { query, tactic } => {
                self.practise_tactic(query, tactic, window, cx)
            }
            Link::YourEndgames(positions) => self.your_endgames(positions, cx),
            _ => {}
        }
    }

    fn shown(this: &Entity<Self>, _again: bool, _window: &mut Window, cx: &mut App) {
        this.update(cx, |practice, cx| {
            practice.shown_tab = None;
            practice.follow_tab(cx);
            cx.notify();
        });
    }

    fn zen(&self, cx: &App) -> bool {
        matches!(
            Tab::stored(cx),
            Tab::Coordinates
                | Tab::Knight
                | Tab::Visualise
                | Tab::Lessons
                | Tab::Endgames
                | Tab::Openings
        )
    }

    fn actions(&self, cx: &App) -> Vec<Action> {
        match Tab::stored(cx) {
            Tab::Lessons => self
                .shown_lesson(cx)
                .map(|lesson| lesson.read(cx).actions())
                .unwrap_or_default()
                .into_iter()
                .map(Action::Lesson)
                .collect(),
            Tab::Endgames => {
                if let Some(lesson) = self.shown_lesson(cx) {
                    return lesson
                        .read(cx)
                        .actions()
                        .into_iter()
                        .map(Action::Lesson)
                        .collect();
                }
                self.drills(cx)
                    .map(|drills| drills.read(cx).actions())
                    .unwrap_or_default()
                    .into_iter()
                    .map(Action::Drill)
                    .collect()
            }
            Tab::Openings => self
                .repertoire
                .as_ref()
                .map(|repertoire| repertoire.read(cx).actions(cx))
                .unwrap_or_default()
                .into_iter()
                .map(Action::Repertoire)
                .collect(),
            Tab::Mistakes => self
                .mistakes
                .as_ref()
                .map(|mistakes| mistakes.read(cx).actions())
                .unwrap_or_default()
                .into_iter()
                .map(Action::Mistakes)
                .collect(),
            _ => Vec::new(),
        }
    }

    fn act(this: &Entity<Self>, action: Action, window: &mut Window, cx: &mut App) {
        this.update(cx, |practice, cx| practice.act(action, window, cx));
    }

    fn places(_: &App) -> Vec<PageCommand> {
        kchess_ui_nav::page::tab_places::<Self, Tab>("practice", PracticePage::show_tab)
    }
}

#[cfg(any(test, feature = "test-support"))]
pub fn open_tab(tab: Tab, window: &mut Window, cx: &mut App) {
    kchess_ui_nav::shell::show::<PracticePage>(window, cx, move |practice, window, cx| {
        practice.show_tab(tab, window, cx)
    });
}

#[cfg(any(test, feature = "test-support"))]
pub fn guess_moves(pgn: &str, side: Option<shakmaty::Color>, window: &mut Window, cx: &mut App) {
    let pgn = pgn.to_string();
    kchess_ui_nav::link::follow(Link::GuessMoves { pgn, side }, window, cx);
}

#[cfg(test)]
mod tests;
