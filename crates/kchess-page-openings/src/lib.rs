#![cfg_attr(not(test), deny(clippy::unwrap_used, clippy::expect_used))]
#![cfg_attr(not(test), warn(clippy::too_many_lines))]
#![warn(unreachable_pub)]

use kchess_hack as _;
use kchess_ui::relabel::Placeholder as _;
use kchess_ui::text;

use kchess_ui::locale::Form;
use kchess_ui::{chart, quick_pick, theme};
use kchess_ui_app::{core, log, prefs};
use kchess_ui_board::{board, game, notation, widgets};
use kchess_ui_explorer as explorer;
use kchess_ui_nav::play_layout;

use kchess_contracts::calls;
use kchess_contracts::check::Moves;
use kchess_contracts::types::{DescriptionBlock, OpeningDescription, PopularityMonth};
use kchess_ui_app::prefs::ViewPreference;
use kchess_ui_nav::link::Link;
use kchess_ui_nav::page::{ActionInfo, LoadAgain, Page, PageAction, PageView};
use std::collections::HashSet;
use std::sync::{Arc, OnceLock};
use std::time::Duration;

use gpui_kit::base::TestSupportExt as _;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::component::{Disableable as _, Sizable as _, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use kchess_contracts::Level;
use kchess_domain::training::openings::{OpeningNode, opening_tree};
use kchess_domain::variant::Variant;
use kchess_ui::direction::h_flex;
use kchess_ui::icon;
use shakmaty::{Color, Position as _};

use crate::board::{BoardEvent, BoardState, ChessBoard};
use crate::chart::{ChartPoint, LineChart};
use crate::core::AppCore;
use crate::explorer::{ExplorerEvent, PositionExplorer};
use crate::game::STANDARD_FEN;
use crate::game::surface::TakesKeys as _;
use crate::play_layout::{
    Measured, PAGE_BOTTOM, PAGE_TOP, PANEL_MAX, PANEL_MIN, PlayLayout, side_padding,
};
use crate::theme::{Palette, radii};
use crate::widgets::Pressable as _;
use crate::widgets::{KeyboardFocus as _, Pill};

const RECENT_LIMIT: usize = 6;
const LIMIT: usize = 60;
const SEARCH_DELAY: Duration = Duration::from_millis(120);
const BROWSER_MAX: Pixels = px(1100.);
const CARD_MIN: Pixels = px(150.);
const CARD_GAP: Pixels = kchess_ui::space::CARD_GAP;

const GROUPS: [(OpeningsGroup, text::Message, &[&str]); 4] = [
    (
        OpeningsGroup::E4,
        text::Message::verbatim("1.e4"),
        &["e2e4"],
    ),
    (
        OpeningsGroup::D4,
        text::Message::verbatim("1.d4"),
        &["d2d4"],
    ),
    (
        OpeningsGroup::Flank,
        text::Message::verbatim("1.c4 / 1.Nf3"),
        &["c2c4", "g1f3"],
    ),
    (OpeningsGroup::Other, text::openings::OTHER, &[]),
];

pub(crate) use kchess_contracts::types::OpeningChoice;
use kchess_contracts::types::OpeningsGroup;

mod catalog;
mod draw;
use catalog::*;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Action {
    Train,
    Analyse,
    Puzzles,
    Flip,
    AllOpenings,
}

pub struct OpeningsPage {
    catalog: Arc<Catalog>,
    search: Entity<InputState>,
    query: String,
    search_task: kchess_ui_app::timer::Debounce,
    expanded: HashSet<String>,
    previews: crate::board::Previews<(String, bool)>,
    area: Measured,
    line: Option<Vec<String>>,
    redo: Option<Vec<String>>,
    board: Entity<ChessBoard>,
    layout: PlayLayout,
    orientation: Color,
    move_box: crate::game::surface::MoveBox,
    description: Option<OpeningDescription>,
    full_description: bool,
    description_task: Option<Task<()>>,
    description_unanswered: bool,
    popularity: Entity<LineChart>,
    popularity_months: usize,
    popularity_san: String,
    popularity_task: Option<Task<()>>,
    popularity_unanswered: bool,
    explorer: Entity<PositionExplorer>,
    focus: FocusHandle,
    _subscriptions: Vec<Subscription>,
}

impl Focusable for OpeningsPage {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl OpeningsPage {
    pub(crate) fn new(window: &mut Window, cx: &mut Context<Self>) -> OpeningsPage {
        crate::prefs::observe(cx, |prefs| {
            (prefs.openings_group, prefs.recent_openings.clone())
        });
        let search = cx.new(|cx| {
            InputState::new(window, cx).placeholder_in_language(
                text::openings::SEARCH_OPENINGS_OR_ECO_CODES,
                window,
                cx,
            )
        });
        let (move_box, typed) = crate::game::surface::MoveBox::new(Self::typed_move, window, cx);
        let board = cx.new(|_| {
            ChessBoard::new(BoardState::of(
                &kchess_domain::rules::setup_start(
                    kchess_domain::variant::Variant::Standard,
                    STANDARD_FEN,
                )
                .unwrap_or_default(),
                Color::White,
                Some(Color::White),
                None,
            ))
        });
        let explorer =
            cx.new(|cx| PositionExplorer::new(crate::explorer::Layout::Grid, window, cx));
        let subscriptions = vec![
            cx.subscribe_in(
                &explorer,
                window,
                |this, _, event: &ExplorerEvent, window, cx| {
                    let ExplorerEvent::Play(uci) = event;
                    let mut moves = this.line.clone().unwrap_or_default();
                    moves.push(uci.clone());
                    this.show_line(Some(moves), window, cx);
                },
            ),
            cx.subscribe(&search, |this, state, event: &InputEvent, cx| {
                if matches!(event, InputEvent::Change) {
                    let text = state.read(cx).value().to_string();
                    this.search_task.restart(SEARCH_DELAY, cx, |this, cx| {
                        this.query = text;
                        this.prune_previews(cx);
                        cx.notify();
                    });
                }
            }),
            cx.subscribe_in(&board, window, |this, _, event: &BoardEvent, window, cx| {
                if let BoardEvent::Move(uci) = event {
                    let mut moves = this.line.clone().unwrap_or_default();
                    moves.push(uci.clone());
                    this.show_line(Some(moves), window, cx);
                }
            }),
            typed,
            cx.observe(&explorer, |_, _, cx| cx.notify()),
            cx.observe_global::<crate::prefs::Preferences>(|this, cx| this.prune_previews(cx)),
        ];
        OpeningsPage {
            catalog: catalog(),
            search,
            query: String::new(),
            search_task: Default::default(),
            expanded: HashSet::new(),
            previews: Default::default(),
            area: Measured::default(),
            line: None,
            redo: None,
            board,
            layout: PlayLayout::new(cx),
            orientation: Color::White,
            move_box,
            description: None,
            full_description: false,
            description_task: None,
            description_unanswered: false,
            popularity: cx.new(|_| LineChart::new(px(110.), widgets::format_percent)),
            popularity_months: 0,
            popularity_san: String::new(),
            popularity_task: None,
            popularity_unanswered: false,
            explorer,
            focus: cx.focus_handle(),
            _subscriptions: subscriptions,
        }
    }

    fn preview(&mut self, fen: &str, in_card: bool, cx: &mut Context<Self>) -> Entity<ChessBoard> {
        let corners = if in_card {
            widgets::card_picture_corners()
        } else {
            Corners::all(radii::BOX - px(7.))
        };
        let state = || BoardState {
            corners,
            ..BoardState::preview(fen, Default::default(), Color::White, None)
        };
        self.previews.board((fen.to_string(), in_card), state, cx)
    }

    fn recent(cx: &App) -> Vec<OpeningChoice> {
        crate::prefs::get(cx)
            .recent_openings
            .clone()
            .unwrap_or_default()
    }

    fn remember(name: &str, moves: &[String], cx: &mut App) {
        let mut list = Self::recent(cx);
        list.retain(|choice| choice.name != name);
        list.insert(
            0,
            OpeningChoice {
                name: name.to_string(),
                moves: moves.to_vec(),
            },
        );
        list.truncate(RECENT_LIMIT);
        crate::prefs::set(cx, ViewPreference::RecentOpenings(Some(list)));
    }

    #[doc(hidden)]
    pub fn show_line(
        &mut self,
        moves: Option<Vec<String>>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.description = None;
        self.full_description = false;
        self.description_task = None;
        self.description_unanswered = false;
        self.popularity_months = 0;
        self.popularity_task = None;
        self.popularity_unanswered = false;
        let Some(moves) = moves else {
            self.line = None;
            cx.notify();
            return;
        };
        self.redo = None;
        if self.line.is_none() {
            self.query.clear();
            self.search_task.cancel();
            self.search
                .update(cx, |search, cx| search.set_value("", window, cx));
            window.focus(&self.focus, cx);
        }
        let steps = line_of(&moves);
        let line: Vec<String> = steps.iter().map(|step| step.uci.clone()).collect();
        if let Some((name, _)) = opening_at(&line) {
            Self::remember(&name, &line, cx);
        }
        let fen = steps
            .last()
            .map_or_else(|| STANDARD_FEN.to_string(), |step| step.fen.clone());
        self.line = Some(line.clone());
        self.load_description(cx);
        self.load_popularity(cx);
        self.explorer.update(cx, |explorer, cx| {
            explorer.show(Variant::Standard, &fen, Some(line), false, cx)
        });
        self.redraw(cx);
    }

    fn load_description(&mut self, cx: &mut Context<Self>) {
        self.description_unanswered = false;
        let Some(line) = self.line.clone().filter(|line| !line.is_empty()) else {
            return;
        };
        let description = cx.global::<AppCore>().request(calls::build(|| {
            Ok(calls::OpeningDescription {
                moves: Moves::new(line)?,
            })
        }));
        self.description_task = Some(cx.spawn(async move |this, cx| {
            let answer = description.await;
            this.update(cx, |this, cx| {
                match answer {
                    Ok(page) => this.description = page,
                    Err(cause) => {
                        this.description_unanswered = cause.is_unanswered();
                        crate::log::write(
                            Level::Warn,
                            "openings",
                            &format!("Loading the description failed: {}", cause.message),
                        );
                    }
                }
                cx.notify();
            })
            .ok();
        }));
    }

    fn load_popularity(&mut self, cx: &mut Context<Self>) {
        self.popularity_unanswered = false;
        let Some(line) = self.line.clone().filter(|line| !line.is_empty()) else {
            return;
        };
        let san = line_of(&line)
            .last()
            .map(|step| step.san.clone())
            .unwrap_or_default();
        let months = cx.global::<AppCore>().lookup(calls::build(|| {
            Ok(calls::OpeningPopularity {
                moves: Moves::new(line)?,
            })
        }));
        self.popularity_task = Some(cx.spawn(async move |this, cx| {
            let answer = months.await;
            this.update(cx, |this, cx| match answer {
                Ok(months) => this.show_popularity(&months, &san, cx),
                Err(cause) => {
                    this.popularity_unanswered = cause.is_unanswered();
                    crate::log::write(
                        Level::Warn,
                        "openings",
                        &format!("Loading the popularity failed: {}", cause.message),
                    );
                    cx.notify();
                }
            })
            .ok();
        }));
    }

    fn show_popularity(&mut self, months: &[PopularityMonth], san: &str, cx: &mut Context<Self>) {
        let points: Vec<ChartPoint> = months
            .iter()
            .filter_map(|month| {
                let key = &month.month;
                let date: jiff::civil::Date = format!("{key}-01").parse().ok()?;
                Some(ChartPoint {
                    value: (month.share * 1000.).round() / 10.,
                    short: kchess_ui::dates::date_format(date, Form::MonthYear).into(),
                    long: kchess_ui::dates::date_format(date, Form::Date).into(),
                })
            })
            .collect();
        self.popularity_months = if points.len() >= 12 { points.len() } else { 0 };
        if self.popularity_months == 0 {
            cx.notify();
            return;
        }
        let top = points.iter().map(|point| point.value).fold(1., f64::max);
        let (first, last) = (&points[0], &points[points.len() - 1]);
        let first_month = &months[0].month;
        let last_month = &months[points.len() - 1].month;
        let summary = text::openings::was_chosen_in_of_games_in(
            san,
            widgets::format_percent(first.value),
            first_month,
            widgets::format_percent(last.value),
            last_month,
        );
        self.popularity_san = san.to_string();
        self.popularity.update(cx, |chart, cx| {
            chart.set(points, (0., (top * 1.15).min(100.)), summary, cx)
        });
        cx.notify();
    }

    fn redraw(&mut self, cx: &mut Context<Self>) {
        let line = self.line.clone().unwrap_or_default();
        let fen = line_of(&line)
            .last()
            .map_or_else(|| STANDARD_FEN.to_string(), |step| step.fen.clone());
        let position =
            kchess_domain::rules::setup_start(Variant::Standard, &fen).unwrap_or_default();
        let last = line.last().and_then(|uci| crate::board::last_squares(uci));
        let state = BoardState::of(&position, self.orientation, Some(position.turn()), last);
        self.board
            .update(cx, |board, cx| board.set_state(state, cx));
        cx.notify();
    }

    fn typed_move(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let line = self.line.clone().unwrap_or_default();
        let fen = line_of(&line)
            .last()
            .map_or_else(|| STANDARD_FEN.to_string(), |step| step.fen.clone());
        let setup = kchess_domain::variant::Setup::standard_at(fen);
        if let Some(uci) = self.move_box.take_at(&setup, window, cx) {
            let mut moves = line;
            moves.push(uci);
            self.show_line(Some(moves), window, cx);
        }
    }

    pub(crate) fn act(&mut self, action: Action, window: &mut Window, cx: &mut Context<Self>) {
        if !self.actions(cx).contains(&action) {
            return;
        }
        let line = self.line.clone().unwrap_or_default();
        let opening = opening_at(&line);
        match action {
            Action::Train => {
                let name = opening.map_or_else(
                    || text::openings::STARTING_POSITION.to_string(),
                    |(name, _)| name,
                );
                Self::train(OpeningChoice { name, moves: line }, window, cx);
            }
            Action::Analyse => kchess_ui_board::analysis::open(
                kchess_ui_board::analysis::Open::Line(line),
                window,
                cx,
            ),
            Action::Puzzles => {
                if let Some((name, _)) = opening {
                    kchess_ui_nav::link::follow(Link::OpeningPuzzles(name), window, cx);
                }
            }
            Action::Flip => self.flip(cx),
            Action::AllOpenings => self.show_line(None, window, cx),
        }
    }

    fn flip(&mut self, cx: &mut Context<Self>) {
        self.orientation = !self.orientation;
        self.redraw(cx);
    }

    fn train(choice: OpeningChoice, window: &mut Window, cx: &mut App) {
        kchess_ui_nav::link::follow(Link::TrainOpening(choice), window, cx);
    }
}

impl Render for OpeningsPage {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let palette = *cx.global::<Palette>();
        if self.line.is_some() {
            return div()
                .size_full()
                .track_focus(&self.focus)
                .on_key_down(cx.listener(|this, event: &KeyDownEvent, window, cx| {
                    if !crate::board::page_has_keys(&this.focus, window, cx)
                        || event.keystroke.modifiers.modified()
                    {
                        return;
                    }
                    if event.keystroke.key == "escape" {
                        this.show_line(None, window, cx);
                        cx.stop_propagation();
                    }
                }))
                .takes_keys(&self.focus)
                .child(self.render_detail(window, cx, &palette))
                .into_any_element();
        }
        let browser = self.render_browser(window, cx, &palette);
        div()
            .id("openings")
            .test_support()
            .size_full()
            .track_focus(&self.focus)
            .overflow_y_scroll()
            .child(
                h_flex()
                    .justify_center()
                    .pt(PAGE_TOP)
                    .pb(PAGE_BOTTOM)
                    .px(side_padding(window))
                    .child(
                        div()
                            .relative()
                            .w_full()
                            .max_w(BROWSER_MAX)
                            .child(self.area.probe(cx))
                            .child(browser),
                    ),
            )
            .into_any_element()
    }
}

impl PageAction for Action {
    fn info(&self) -> ActionInfo {
        match self {
            Action::Train => ActionInfo::new(
                "openings:train",
                text::openings::TRAIN_THIS_LINE,
                "graduation-cap",
                "repertoire drill",
            ),
            Action::Analyse => ActionInfo::new(
                "openings:analyse",
                text::openings::ANALYSE,
                "microscope",
                "analysis",
            ),
            Action::Puzzles => ActionInfo::new(
                "openings:puzzles",
                text::openings::TRAIN_WITH_PUZZLES,
                "puzzle",
                "tactics",
            ),
            Action::Flip => ActionInfo::flip("openings:flip"),
            Action::AllOpenings => ActionInfo::new(
                "openings:all",
                text::openings::ALL_OPENINGS,
                "arrow-left",
                "back browse",
            ),
        }
    }
}

impl PageView for OpeningsPage {
    const PAGE: Page = Page::Openings;

    type Action = Action;

    fn can_step(&self, direction: kchess_ui_nav::swipe::Direction, _cx: &App) -> bool {
        let open = self.line.is_some();
        if direction < 0 {
            open
        } else {
            !open && self.redo.is_some()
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
            self.redo = self.line.take();
            self.show_line(None, window, cx);
        } else if let Some(saved) = self.redo.take() {
            self.show_line(Some(saved), window, cx);
        }
    }

    fn create(window: &mut Window, cx: &mut Context<Self>) -> Self {
        OpeningsPage::new(window, cx)
    }

    fn shown(this: &Entity<Self>, _again: bool, window: &mut Window, cx: &mut App) {
        this.update(cx, |openings, cx| openings.show_line(None, window, cx));
    }

    fn search_fields(&self) -> Vec<Entity<InputState>> {
        vec![self.search.clone()]
    }

    fn unanswered(&self, cx: &App) -> Vec<LoadAgain<Self>> {
        let mut again: Vec<LoadAgain<Self>> = Vec::new();
        if self.line.is_none() {
            return again;
        }
        if self.explorer.read(cx).unanswered() {
            again.push(|this, _, cx| {
                this.explorer
                    .update(cx, |explorer, cx| explorer.look_again(cx))
            });
        }
        if self.popularity_unanswered {
            again.push(|this, _, cx| this.load_popularity(cx));
        }
        if self.description_unanswered {
            again.push(|this, _, cx| this.load_description(cx));
        }
        again
    }

    fn actions(&self, _: &App) -> Vec<Action> {
        let Some(line) = &self.line else {
            return Vec::new();
        };
        let mut actions = Vec::new();
        if !line_of(line).is_empty() {
            actions.push(Action::Train);
        }
        actions.push(Action::Analyse);
        if opening_at(line).is_some() {
            actions.push(Action::Puzzles);
        }
        actions.extend([Action::Flip, Action::AllOpenings]);
        actions
    }

    fn act(this: &Entity<Self>, action: Action, window: &mut Window, cx: &mut App) {
        this.update(cx, |page, cx| page.act(action, window, cx));
    }
}

#[cfg(test)]
mod tests;

#[cfg(test)]
mod catalog_tests {

    use super::entry;

    #[test]
    fn a_card_names_its_line() {
        let moves: Vec<String> = ["e2e4", "c7c5"].map(String::from).to_vec();
        let card = entry(&moves, None).unwrap();
        assert_eq!(card.name, "Sicilian Defense");
        assert_eq!(card.eco, "B20");
        assert_eq!(card.san, "1.e4 c5");
    }
}
