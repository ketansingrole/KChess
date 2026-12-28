use crate::loading::Loading;
use futures::FutureExt as _;
use kchess_contracts::calls;
use kchess_contracts::check::LichessId;
use kchess_contracts::said::Said;
use kchess_contracts::types::{
    BroadcastGame, BroadcastSection, BroadcastSummary, BroadcastTourDetail, BroadcastUpdate,
    GameResult,
};
use kchess_domain::variant::Setup;
use kchess_ui::relabel::Placeholder as _;
use kchess_ui::text;
use kchess_ui_app::live::Live;
use kchess_ui_nav::page::LoadAgain;
use std::collections::HashMap;
use std::time::{Duration, Instant};

use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::menu::{DropdownMenu as _, PopupMenuItem};
use gpui_kit::component::select::{Select, SelectEvent, SelectState};
use gpui_kit::component::{Disableable as _, Sizable as _, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use kchess_ui::direction::h_flex;
use shakmaty::Color;

use super::broadcast_engine::BroadcastEngine;
use super::{Tab, WatchPage};
use crate::board::{BoardState, ChessBoard};
use crate::core::AppCore;
use crate::game::view;
use crate::theme::{Palette, radii};
use crate::widgets::Pressable as _;
use crate::widgets::{self, Choice, KeyboardFocus as _};
use kchess_ui::icon;

mod alerts;
mod directory;
mod draw;
mod navigate;
mod organise;
mod tour;

pub(crate) use draw::analyse_board;

use organise::Directory;
use tour::TourTabs;

const CARD_MIN: Pixels = px(240.);
const GRID_GAP: Pixels = kchess_ui::space::CARD_GAP;
const ROW_MIN: Pixels = px(320.);
const ROW_GAP: Pixels = px(8.);
const THUMB_WIDTH: Pixels = px(64.);
const CELL_MIN: Pixels = px(190.);

const SEARCH_DELAY: Duration = Duration::from_millis(350);

#[derive(Clone, Copy)]
struct Clocks {
    white: Option<f64>,
    black: Option<f64>,
    ticking: Option<Color>,
    at: Instant,
}

impl Clocks {
    fn remaining(&self, color: Color) -> Option<f64> {
        let base = if color == Color::White {
            self.white
        } else {
            self.black
        }? * 1000.;
        let elapsed = if self.ticking == Some(color) {
            self.at.elapsed().as_secs_f64() * 1000.
        } else {
            0.
        };
        Some((base - elapsed).max(0.))
    }

    fn pause(&mut self) {
        let Some(color) = self.ticking else {
            return;
        };
        let left = self.remaining(color).map(|ms| ms / 1000.);
        match color {
            Color::White => self.white = left,
            Color::Black => self.black = left,
        }
        self.ticking = None;
        self.at = Instant::now();
    }
}

fn want_covers(items: &[BroadcastSummary], cx: &mut App) {
    let covers = crate::remote_image::handle(cx);
    covers.update(cx, |covers, cx| {
        for url in items.iter().filter_map(|item| item.image.as_deref()) {
            covers.want(url, cx);
        }
    });
}

fn timing(item: &BroadcastSummary, now: f64) -> String {
    if item.ongoing {
        return text::watch::LIVE.into();
    }
    if item.section == BroadcastSection::Past {
        return text::watch::FINISHED.into();
    }
    let Some(starts) = item.starts_at.map(|at| at as f64) else {
        return text::watch::UPCOMING.into();
    };
    let minutes = ((starts - now) / 60_000.).ceil();
    if minutes <= 0. {
        text::watch::STARTING_SOON.into()
    } else if minutes < 60. {
        text::watch::in_min(&minutes)
    } else if minutes < 24. * 60. {
        text::watch::in_hours(text::Count::of((minutes / 60.).ceil()))
    } else {
        crate::dates::local_format(starts, kchess_ui::locale::Form::DayTime)
    }
}

fn status_line(
    searching: bool,
    search_busy: bool,
    load_busy: bool,
    no_results: bool,
    search_failed: bool,
) -> Option<(&'static str, bool)> {
    if search_busy {
        Some((text::watch::SEARCHING.as_str(), true))
    } else if !searching && load_busy {
        Some((text::watch::LOADING_BROADCASTS.as_str(), true))
    } else if searching && no_results && !search_failed {
        Some((text::watch::NO_BROADCASTS_FOUND.as_str(), false))
    } else {
        None
    }
}

type Section = (
    Option<BroadcastSection>,
    kchess_ui::text::Message,
    Vec<BroadcastSummary>,
);

pub(super) fn grid_evaluations(cx: &App) -> bool {
    crate::prefs::get(cx)
        .broadcast_grid_evaluations
        .unwrap_or(true)
        && super::broadcast_engine::assistance(cx)
}

fn result_text(game: &BroadcastGame) -> String {
    if game.ongoing {
        return text::watch::LIVE.into();
    }
    match game.result {
        GameResult::WhiteWins => text::watch::WHITE_WON_10.into(),
        GameResult::BlackWins => text::watch::BLACK_WON_01.into(),
        GameResult::Draw => text::watch::DRAW_1212.into(),
        GameResult::Unknown => GameResult::Unknown.to_string(),
    }
}

pub(super) fn setup_of(game: &BroadcastGame) -> Setup {
    Setup::standard_at(&game.start_fen)
}

pub(crate) struct Broadcasts {
    list: Option<Vec<BroadcastSummary>>,
    pub(super) loading: Loading,
    pub(super) query: Entity<InputState>,
    pub(super) results: Vec<BroadcastSummary>,
    searching: Loading,
    pub(super) tour: Option<BroadcastTourDetail>,
    pub(super) alerts: Entity<Live<calls::BroadcastAlerts>>,
    alert_error: Option<Said>,
    _alerts_seen: Subscription,
    round: String,
    pub(super) round_select: Entity<SelectState<Vec<Choice>>>,
    pub(super) games: Vec<BroadcastGame>,
    clocks: HashMap<String, Clocks>,
    pub selected: String,
    redo: Option<(String, String)>,
    ended: bool,
    ply: Option<usize>,
    pub(super) orientation: Color,
    board: Entity<ChessBoard>,
    pub(super) engine: BroadcastEngine,
    previews: crate::board::Previews,
    tabs: TourTabs,
    directory: Directory,
    _search: Option<Task<()>>,
    _subscriptions: Vec<Subscription>,
}

impl Broadcasts {
    pub(crate) fn new(window: &mut Window, cx: &mut Context<WatchPage>) -> Broadcasts {
        let query = cx.new(|cx| {
            InputState::new(window, cx).placeholder_in_language(
                text::watch::SEARCH_BROADCASTS_OR_NAME_FOR_A,
                window,
                cx,
            )
        });
        let round_select = cx.new(|cx| SelectState::new(Vec::new(), None, window, cx));
        let alerts = Live::new(calls::BroadcastAlerts {}, "watch", cx);
        let subscriptions = vec![
            cx.subscribe(&query, |this, _, event: &InputEvent, cx| {
                if let InputEvent::Change = event {
                    this.search(cx);
                }
            }),
            cx.subscribe_in(
                &round_select,
                window,
                |this, _, event: &SelectEvent<Vec<Choice>>, window, cx| {
                    if let SelectEvent::Confirm(Some(round)) = event
                        && *round != this.broadcasts.round.as_str()
                    {
                        this.open_round(round.to_string(), String::new(), window, cx);
                    }
                },
            ),
        ];
        Broadcasts {
            list: None,
            loading: Loading::default(),
            query,
            results: Vec::new(),
            searching: Loading::default(),
            tour: None,
            _alerts_seen: cx.observe(&alerts, |_, _, cx| cx.notify()),
            alerts,
            alert_error: None,
            round: String::new(),
            round_select,
            games: Vec::new(),
            clocks: HashMap::new(),
            selected: String::new(),
            redo: None,
            ended: false,
            ply: None,
            orientation: Color::White,
            board: cx.new(|_| {
                ChessBoard::new(BoardState::shown(
                    "8/8/8/8/8/8/8/8 w",
                    kchess_domain::variant::Variant::Standard,
                    Color::White,
                    None,
                ))
            }),
            previews: Default::default(),
            engine: BroadcastEngine::new(window, cx),
            tabs: TourTabs::default(),
            directory: Directory::default(),
            _search: None,
            _subscriptions: subscriptions,
        }
    }

    pub(crate) fn ticking(&self) -> bool {
        self.clocks.values().any(|clock| clock.ticking.is_some())
    }

    pub(crate) fn pause_clocks(&mut self) {
        for clock in self.clocks.values_mut() {
            clock.pause();
        }
    }

    pub(crate) fn resumable(&self) -> Option<String> {
        (self.tour.is_some() && !self.round.is_empty()).then(|| self.round.clone())
    }

    pub(super) fn current(&self) -> Option<&BroadcastGame> {
        self.games.iter().find(|game| game.id == self.selected)
    }

    pub(crate) fn update(&mut self, update: &BroadcastUpdate) -> Option<Said> {
        let ended = update.ended == Some(true);
        for game in &update.games {
            let id = game.id.clone();
            let previous = self.games.iter().position(|g| g.id == game.id);
            let restarts_clock = previous.is_none_or(|index| {
                let old = &self.games[index];
                old.fen != game.fen
                    || old.white_clock != game.white_clock
                    || old.black_clock != game.black_clock
                    || old.ongoing != game.ongoing
            });
            if restarts_clock {
                let moving = game.ongoing && !game.moves.is_empty() && !ended;
                self.clocks.insert(
                    id.clone(),
                    Clocks {
                        white: game.white_clock,
                        black: game.black_clock,
                        ticking: moving.then_some(kchess_domain::rules::fen_turn(&game.fen)),
                        at: Instant::now(),
                    },
                );
                self.previews.remove(&id);
            }
            match previous {
                Some(index) => self.games[index] = game.clone(),
                None => self.games.push(game.clone()),
            }
        }
        if ended {
            self.pause_clocks();
            self.ended = true;
            return update.error.clone();
        }
        None
    }

    pub(super) fn shown_ply(&self) -> usize {
        let count = self.current().map_or(0, |game| game.moves.len());
        self.ply.unwrap_or(count).min(count)
    }

    pub(super) fn redraw(&mut self, cx: &mut App) {
        let Some(game) = self.current().cloned() else {
            return;
        };
        let moves = &game.moves;
        let ply = self.shown_ply();
        let mut state = if self.engine.variation_base.is_some() {
            let history = self.history();
            view::board_state(
                &setup_of(&game),
                &history,
                history.len(),
                self.orientation,
                None,
            )
        } else if ply < moves.len() {
            view::board_state(&setup_of(&game), moves, ply, self.orientation, None)
        } else {
            BoardState::shown(
                &game.fen,
                kchess_domain::variant::Variant::Standard,
                self.orientation,
                game.last_move.as_deref(),
            )
        };
        state.arrows = self.engine_arrows(cx);
        self.board
            .update(cx, |board, cx| board.set_state(state, cx));
    }

    pub(crate) fn steps(&self) -> Option<(usize, usize)> {
        let game = self.current()?;
        Some((self.shown_ply(), game.moves.len()))
    }

    pub(crate) fn go_to(&mut self, ply: usize, cx: &mut App) {
        let Some((_, count)) = self.steps() else {
            return;
        };
        self.return_to_game();
        self.ply = (ply < count).then_some(ply);
        self.redraw(cx);
    }

    fn select_game(&mut self, id: String, cx: &mut App) {
        self.redo = None;
        self.return_to_game();
        self.selected = id;
        self.ply = None;
        self.redraw(cx);
    }

    fn preview(&mut self, game: &BroadcastGame, cx: &mut App) -> Entity<ChessBoard> {
        let state = || {
            BoardState::preview(
                &game.fen,
                Default::default(),
                Color::White,
                game.last_move.as_deref(),
            )
        };
        self.previews.board(game.id.clone(), state, cx)
    }

    pub(crate) fn want_listed_covers(&self, cx: &mut App) {
        want_covers(self.list.as_deref().unwrap_or_default(), cx);
    }

    pub(crate) fn unanswered(&self) -> Option<LoadAgain<WatchPage>> {
        if self.tour.is_some() {
            return self
                .tabs
                .unanswered()
                .then_some(|this, _, cx| this.choose_tour_tab(this.broadcasts.tabs.tab, cx));
        }
        if self.directory.filter == organise::Filter::Top {
            return (self.list.is_none() && self.loading.unanswered())
                .then_some(|this, _, cx| this.broadcasts.load(cx));
        }
        self.directory
            .unanswered()
            .then_some(|this, _, cx| this.choose_filter(this.broadcasts.directory.filter, cx))
    }

    pub(crate) fn load(&mut self, cx: &mut Context<WatchPage>) {
        if self.loading.busy() {
            return;
        }
        let call = cx
            .global::<AppCore>()
            .lookup(calls::Broadcasts { query: None });
        self.loading.load(
            cx,
            "watch",
            |this: &mut WatchPage| &mut this.broadcasts.loading,
            call,
            |this, answer, cx| {
                if let Ok(list) = answer {
                    this.broadcasts.list = Some(list);
                    if this.tab == Tab::Broadcasts {
                        this.broadcasts.want_listed_covers(cx);
                    }
                }
            },
        );
    }
}

#[cfg(test)]
mod tests {
    use super::{status_line, timing};
    use kchess_contracts::types::BroadcastSummary;

    #[test]
    fn a_round_an_hour_away_is_not_said_as_hours() {
        let round: BroadcastSummary = serde_json::from_value(serde_json::json!({
            "tourId": "t", "tourName": "Coming Cup", "section": "upcoming",
            "ongoing": false, "startsAt": 3 * 60 * 60_000,
        }))
        .expect("a broadcast");
        let minutes_before = |minutes: f64| timing(&round, (180. - minutes) * 60_000.);
        assert_eq!(minutes_before(59.), "in 59 min");
        assert_eq!(minutes_before(60.), "in 1 hour");
        assert_eq!(minutes_before(61.), "in 2 hours");
    }

    #[test]
    fn a_search_that_found_nothing_does_not_wait_for_the_top_list() {
        assert_eq!(
            status_line(true, false, true, true, false),
            Some(("No broadcasts found", false))
        );
        assert_eq!(
            status_line(true, true, false, true, false),
            Some(("Searching…", true))
        );
        assert_eq!(
            status_line(false, false, true, true, false),
            Some(("Loading broadcasts…", true))
        );
    }
}
