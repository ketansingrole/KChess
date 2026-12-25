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
use kchess_ui::notice::PushNotice as _;
use kchess_ui::relabel::Placeholder as _;
use kchess_ui::space;
use kchess_ui::text;
use kchess_ui::theme::font;

use kchess_ui::{dates, quick_pick, theme};
use kchess_ui_app::{accounts, core, loading, network, played, reviews, settings};
use kchess_ui_board::{export, game, widgets};

use crate::loading::Loading;
use gpui_kit::base::TestSupportExt as _;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::component::menu::{DropdownMenu as _, PopupMenuItem};
use gpui_kit::component::{Disableable as _, Icon, Sizable as _, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use kchess_contracts::calls;
use kchess_contracts::check::Username;
use kchess_contracts::types::{HistoryKind, LichessGame, PlayedGame, Reply};
use kchess_domain::variant::Variant;
use kchess_ui::direction::h_flex;
use kchess_ui::notice::Notice;
use kchess_ui_nav::link::Link;
use kchess_ui_nav::page::PageView;
use shakmaty::Color;

use crate::played::{PlayedGames, PlayedHandle};
use kchess_ui::icon;
use kchess_ui_nav::page::{Page, PageExt as _};
use kchess_ui_nav::play_layout::{Measured, PAGE_BOTTOM, PAGE_TOP, side_padding};
use replay::GameReplay;

mod account_games;
mod lichess;
mod list;
mod managing;
mod replay;
use crate::theme::Palette;
use crate::widgets::Pressable as _;
use crate::widgets::{KeyboardFocus as _, Pill};
use kchess_contracts::types::{HistoryFilter as Filter, HistorySource as Source};
use kchess_ui_board::analysis::Opening;
use kchess_ui_board::game_rows::{
    BADGE_WIDTH, badge, move_count, opening_name, opening_names_shown, opponent,
};
use list::*;

const PAGE_SIZE: usize = 20;

trait SourceExt: Sized {
    fn label(self) -> &'static str;
    fn kept(cx: &App) -> Option<Self>;
}

impl SourceExt for Source {
    fn label(self) -> &'static str {
        match self {
            Source::Computer => text::PAGE_COMPUTER_SHORT.as_str(),
            Source::Board => text::PAGE_LOCAL.as_str(),
            Source::Lichess => text::history::ONLINE.as_str(),
            Source::Bookmarks => text::history::BOOKMARKS.as_str(),
            Source::Imported => text::history::IMPORTED.as_str(),
        }
    }

    fn kept(cx: &App) -> Option<Source> {
        kchess_ui_app::prefs::get(cx).history_source
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Period {
    Any,
    Day,
    Week,
    Month,
    Year,
}

const PERIODS: [(Period, kchess_ui::text::Message); 5] = [
    (Period::Any, text::history::ANY_TIME),
    (Period::Day, text::history::TODAY),
    (Period::Week, text::history::PAST_WEEK),
    (Period::Month, text::history::PAST_MONTH),
    (Period::Year, text::history::PAST_YEAR),
];

impl Period {
    fn label(self) -> text::Message {
        PERIODS
            .iter()
            .find(|(p, _)| *p == self)
            .map_or(text::history::ANY_TIME, |(_, l)| *l)
    }

    fn since(self, now: f64) -> f64 {
        const DAY: f64 = 24. * 60. * 60. * 1000.;
        let days = match self {
            Period::Any => return f64::NEG_INFINITY,
            Period::Day => 1.,
            Period::Week => 7.,
            Period::Month => 30.,
            Period::Year => 365.,
        };
        now - days * DAY
    }
}

trait FilterExt: Sized {
    fn kept(source: Source, cx: &App) -> Option<Self>;
    fn shows(self, outcome: &str) -> bool;
    fn count(self, outcomes: &[String]) -> usize;
}

impl FilterExt for Filter {
    fn kept(source: Source, cx: &App) -> Option<Filter> {
        let kept = kchess_ui_app::prefs::get(cx).history_filter?;
        filters(source)
            .into_iter()
            .map(|(filter, _)| filter)
            .find(|filter| *filter == kept)
    }

    fn shows(self, outcome: &str) -> bool {
        self == Filter::All || filter_of(outcome) == Some(self)
    }

    fn count(self, outcomes: &[String]) -> usize {
        outcomes
            .iter()
            .filter(|outcome| self.shows(outcome))
            .count()
    }
}

fn filters(source: Source) -> Vec<(Filter, &'static str)> {
    if source == Source::Computer {
        vec![
            (Filter::All, text::history::ALL.as_str()),
            (Filter::Win, text::history::WINS.as_str()),
            (Filter::Loss, text::history::LOSSES.as_str()),
            (Filter::Draw, text::history::DRAWS.as_str()),
            (Filter::Unfinished, text::history::UNFINISHED.as_str()),
        ]
    } else {
        vec![
            (Filter::All, text::history::ALL.as_str()),
            (Filter::White, text::history::WHITE_WON.as_str()),
            (Filter::Black, text::history::BLACK_WON.as_str()),
            (Filter::Draw, text::history::DRAWS.as_str()),
            (Filter::Unfinished, text::history::UNFINISHED.as_str()),
        ]
    }
}

fn page_count(games: usize) -> usize {
    games.div_ceil(PAGE_SIZE).max(1)
}

fn neighbour_at(listed: &[&PlayedGame], open: &str, step: isize) -> Option<usize> {
    let at = listed.iter().position(|game| game.id == open)?;
    let mut index = at as isize;
    loop {
        index += step;
        let game = listed.get(usize::try_from(index).ok()?)?;
        if game.source != HistoryKind::Clock {
            return Some(index as usize);
        }
    }
}

fn filter_of(outcome: &str) -> Option<Filter> {
    Some(match outcome {
        "win" => Filter::Win,
        "loss" => Filter::Loss,
        "white" => Filter::White,
        "black" => Filter::Black,
        "draw" => Filter::Draw,
        "unfinished" | "ongoing" => Filter::Unfinished,
        _ => return None,
    })
}

fn played_game(id: &str, cx: &App) -> Option<PlayedGame> {
    cx.global::<PlayedHandle>()
        .0
        .read(cx)
        .games()
        .iter()
        .find(|game| game.id == id)
        .cloned()
}

fn time_label(control: &str) -> String {
    if control == "-" {
        return "∞".into();
    }
    control
        .split(" / ")
        .map(|side| match side.split_once('+') {
            Some((seconds, increment)) => {
                match (seconds.parse::<f64>(), increment.parse::<f64>()) {
                    (Ok(seconds), Ok(increment)) => {
                        crate::widgets::time_control(seconds / 60., increment)
                    }
                    _ => side.to_string(),
                }
            }
            None => side.to_string(),
        })
        .collect::<Vec<_>>()
        .join(" / ")
}

fn details(game: &PlayedGame) -> String {
    let reason = || text::said(&kchess_domain::records::games::recorded(&game.reason));
    if game.source == HistoryKind::Clock {
        return game.clock_summary.clone().unwrap_or_else(reason);
    }
    if !game.result.is_decided() && !game.finished {
        String::new()
    } else {
        reason()
    }
}

fn pgn(game: &PlayedGame) -> Option<String> {
    kchess_domain::pgn::played_game_pgn(game)
}

enum Redo {
    Played(Box<PlayedGame>),
    Lichess(Box<LichessGame>),
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Action {
    AllGames,
    Export,
    Analyse,
    Review,
    Sync,
    ClearFilters,
}

fn analyse(game: &PlayedGame, window: &mut Window, cx: &mut App) {
    let Some(pgn) = pgn(game) else { return };
    kchess_ui_board::analysis::open(
        kchess_ui_board::analysis::Open::Pgn {
            pgn,
            opening: Opening::default(),
            unreadable: false,
        },
        window,
        cx,
    );
}

pub struct HistoryPage {
    source: Source,
    filter: Filter,
    period: Period,
    oldest_first: bool,
    page: usize,
    open: Option<(PlayedGame, Entity<GameReplay>)>,
    message: Option<SharedString>,
    redo: Option<Redo>,
    search: String,
    search_input: Entity<InputState>,
    openings: std::cell::RefCell<std::collections::HashMap<(String, usize), Option<String>>>,
    outcomes: std::cell::RefCell<(u64, std::collections::HashMap<String, String>)>,
    lichess: lichess::LichessTab,
    bookmarks: account_games::AccountGames<LichessGame>,
    bookmarking: std::collections::HashSet<String>,
    imported: account_games::AccountGames<kchess_contracts::types::UploadedGame>,
    area: Measured,
    focus: FocusHandle,
    _subscriptions: Vec<Subscription>,
}

impl Focusable for HistoryPage {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl HistoryPage {
    pub(crate) fn new(window: &mut Window, cx: &mut Context<Self>) -> HistoryPage {
        let played = cx.global::<PlayedHandle>().0.clone();
        let (lichess, mut subscriptions) = lichess::new_tab(window, cx);
        let search_input = cx.new(|cx| {
            InputState::new(window, cx).placeholder_in_language(
                text::history::OPPONENT_OR_OPENING,
                window,
                cx,
            )
        });
        subscriptions.push(
            cx.subscribe(&search_input, |this, input, event: &InputEvent, cx| {
                if matches!(event, InputEvent::Change) {
                    let search = input.read(cx).value().trim().to_string();
                    if search != this.search {
                        this.search = search;
                        this.page = 0;
                        cx.notify();
                    }
                }
            }),
        );
        let settings = cx.global::<crate::settings::SettingsHandle>().0.clone();
        subscriptions.push(cx.observe(&settings, |_, _, cx| cx.notify()));
        subscriptions.push(cx.observe(&played, |this, _, cx| {
            if let Some((game, _)) = &this.open
                && !this.all_games(cx).iter().any(|entry| entry.id == game.id)
            {
                this.open = None;
            }
            cx.notify();
        }));
        subscriptions.push(cx.observe_in(
            &crate::accounts::handle(cx),
            window,
            |this, accounts, window, cx| {
                this.sync_account_choices(window, cx);
                if matches!(this.source, Source::Bookmarks | Source::Imported)
                    && accounts.read(cx).connected().is_empty()
                {
                    this.choose_source(Source::Lichess, cx);
                }
                cx.notify();
            },
        ));
        let mut page = HistoryPage {
            source: Source::Computer,
            filter: Filter::All,
            period: Period::Any,
            oldest_first: false,
            page: 0,
            open: None,
            message: None,
            redo: None,
            search: String::new(),
            search_input,
            openings: Default::default(),
            outcomes: Default::default(),
            lichess,
            bookmarks: Default::default(),
            bookmarking: Default::default(),
            imported: Default::default(),
            area: Measured::default(),
            focus: cx.focus_handle(),
            _subscriptions: subscriptions,
        };
        page.sync_account_choices(window, cx);
        let connected = !crate::accounts::handle(cx).read(cx).connected().is_empty();
        if let Some(source) = Source::kept(cx).filter(|source| {
            *source != Source::Computer
                && (connected || !matches!(source, Source::Bookmarks | Source::Imported))
        }) {
            page.choose_source(source, cx);
        }
        if let Some(filter) = Filter::kept(page.source, cx) {
            page.filter = filter;
        }
        page
    }

    fn outcome_of(&self, game: &PlayedGame, cx: &App) -> String {
        let revision = cx.global::<PlayedHandle>().0.read(cx).revision();
        let mut kept = self.outcomes.borrow_mut();
        if kept.0 != revision {
            *kept = (revision, std::collections::HashMap::new());
        }
        kept.1
            .entry(game.id.as_str().to_string())
            .or_insert_with(|| game.outcome().to_string())
            .clone()
    }

    fn opening(&self, game: &PlayedGame) -> Option<String> {
        let moves = game.moves.len();
        let key = (game.id.as_str().to_string(), moves);
        self.openings
            .borrow_mut()
            .entry(key)
            .or_insert_with(|| opening_name(game))
            .clone()
    }

    fn found(&self, game: &PlayedGame) -> bool {
        if self.search.is_empty() {
            return true;
        }
        let wanted = self.search.to_lowercase();
        [
            Some(game.white.clone()),
            Some(game.black.clone()),
            self.opening(game),
        ]
        .into_iter()
        .flatten()
        .any(|name| name.to_lowercase().contains(&wanted))
    }

    fn games<'a>(&self, cx: &'a App) -> Vec<&'a PlayedGame> {
        let since = self.period.since(dates::now_millis() as f64);
        let mut games: Vec<&PlayedGame> = self
            .all_games(cx)
            .into_iter()
            .filter(|game| game.started_at >= since && self.found(game))
            .collect();
        if self.oldest_first {
            games.reverse();
        }
        games
    }

    fn all_games<'a>(&self, cx: &'a App) -> Vec<&'a PlayedGame> {
        let mut games: Vec<&PlayedGame> = cx
            .global::<PlayedHandle>()
            .0
            .read(cx)
            .games()
            .iter()
            .filter(|game| {
                (game.source == HistoryKind::Computer) == (self.source == Source::Computer)
            })
            .collect();
        games.sort_by(|a, b| b.started_at.total_cmp(&a.started_at));
        games
    }

    fn listed<'a>(&self, cx: &'a App) -> Vec<&'a PlayedGame> {
        self.games(cx)
            .into_iter()
            .filter(|game| self.filter.shows(&self.outcome_of(game, cx)))
            .collect()
    }

    fn neighbour(&self, step: isize, cx: &App) -> Option<(usize, PlayedGame)> {
        let (open, _) = self.open.as_ref()?;
        let listed = self.listed(cx);
        let index = neighbour_at(&listed, &open.id, step)?;
        Some((index, (*listed.get(index)?).clone()))
    }

    fn step_game(&mut self, step: isize, window: &mut Window, cx: &mut Context<Self>) {
        if let Some((index, game)) = self.neighbour(step, cx) {
            self.page = index / PAGE_SIZE;
            self.open_game(game, window, cx);
        }
    }

    pub(crate) fn show_lichess_account(
        &mut self,
        account: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.choose_source(Source::Lichess, cx);
        self.set_lichess_account(account, window, cx);
    }

    #[cfg(any(test, feature = "test-support"))]
    pub fn lichess_listed(&self) -> Option<(usize, Vec<String>)> {
        let tab = &self.lichess;
        (!tab.loading.busy()).then(|| {
            let openings = tab
                .games
                .iter()
                .map(|game| game.opening.clone().unwrap_or_default())
                .collect();
            (tab.total, openings)
        })
    }

    #[cfg(any(test, feature = "test-support"))]
    pub fn search_lichess(&mut self, text: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.choose_source(Source::Lichess, cx);
        self.lichess.search_input.update(cx, |input, cx| {
            input.set_value(text.to_string(), window, cx)
        });
        self.lichess.search = text.to_string();
        self.lichess.page = 0;
        self.load_lichess(cx);
    }

    pub(crate) fn show_lichess(&mut self, cx: &mut Context<Self>) {
        self.choose_source(Source::Lichess, cx);
    }

    pub(crate) fn show_lichess_game(
        &mut self,
        game: LichessGame,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.choose_source(Source::Lichess, cx);
        self.open_lichess(game, window, cx);
    }

    fn choose_source(&mut self, source: Source, cx: &mut Context<Self>) {
        self.source = source;
        self.filter = Filter::All;
        kchess_ui_app::prefs::set(
            cx,
            kchess_ui_app::prefs::ViewPreference::HistorySource(Some(source)),
        );
        kchess_ui_app::prefs::set(
            cx,
            kchess_ui_app::prefs::ViewPreference::HistoryFilter(None),
        );
        self.page = 0;
        self.open = None;
        self.redo = None;
        self.message = None;
        self.drop_lichess_game();
        if source == Source::Lichess {
            self.load_lichess(cx);
        }
        if source == Source::Bookmarks {
            self.load_bookmarks(cx);
        }
        if source == Source::Imported {
            self.load_imported(cx);
        }
        cx.notify();
    }

    pub(crate) fn drop_lichess_game(&mut self) {
        self.lichess.opening.invalidate();
        self.lichess.open = None;
    }

    fn clear_search(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.search.clear();
        self.search_input
            .update(cx, |input, cx| input.set_value("", window, cx));
    }

    fn choose_filter(&mut self, filter: Filter, cx: &mut Context<Self>) {
        self.filter = filter;
        kchess_ui_app::prefs::set(
            cx,
            kchess_ui_app::prefs::ViewPreference::HistoryFilter(Some(filter)),
        );
        self.page = 0;
        cx.notify();
    }

    fn choose_period(&mut self, period: Period, cx: &mut Context<Self>) {
        self.period = period;
        self.page = 0;
        cx.notify();
    }

    fn turn_order(&mut self, cx: &mut Context<Self>) {
        self.oldest_first = !self.oldest_first;
        self.page = 0;
        cx.notify();
    }

    fn open_game(&mut self, game: PlayedGame, window: &mut Window, cx: &mut Context<Self>) {
        let replay = cx.new(|cx| {
            GameReplay::new(
                game.setup.clone(),
                game.moves.clone(),
                Color::White,
                game.white.clone(),
                game.black.clone(),
                cx,
            )
        });
        window.focus(&replay.read(cx).focus_handle(cx), cx);
        self.open = Some((game, replay));
        self.message = None;
        self.redo = None;
        cx.notify();
    }

    pub(crate) fn show_game(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        let game = cx
            .global::<PlayedHandle>()
            .0
            .read(cx)
            .games()
            .iter()
            .find(|game| game.id == id)
            .cloned();
        let Some(game) = game else { return };
        self.source = if game.source == HistoryKind::Computer {
            Source::Computer
        } else {
            Source::Board
        };
        self.filter = Filter::All;
        self.page = 0;
        self.message = None;
        self.drop_lichess_game();
        if game.source != HistoryKind::Clock {
            self.open_game(game, window, cx);
        }
        cx.notify();
    }

    pub(crate) fn act(&mut self, action: Action, window: &mut Window, cx: &mut Context<Self>) {
        if !self.actions(cx).contains(&action) {
            return;
        }
        match action {
            Action::AllGames if self.open.is_some() => self.close_game(window, cx),
            Action::AllGames => self.close_lichess(window, cx),
            Action::Export => {
                if let Some((game, _)) = self.open.clone() {
                    self.export(&game, window, cx);
                }
            }
            Action::Analyse => {
                if let Some((game, _)) = &self.open {
                    analyse(game, window, cx);
                }
            }
            Action::Review => {
                if let Some((game, replay)) = self.lichess.open.clone() {
                    let ply = replay.read(cx).ply();
                    lichess::open_review(game, ply, window, cx);
                }
            }
            Action::Sync => self.sync_lichess(window, cx),
            Action::ClearFilters => self.clear_lichess_filters(window, cx),
        }
    }

    fn close_game(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.open = None;
        self.redo = None;
        window.focus(&self.focus, cx);
        cx.notify();
    }

    pub(crate) fn step(
        &mut self,
        direction: kchess_ui_nav::swipe::Direction,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if direction < 0 {
            if let Some((game, _)) = self.open.clone() {
                self.close_game(window, cx);
                self.redo = Some(Redo::Played(Box::new(game)));
            } else if let Some((game, _)) = self.lichess.open.clone() {
                self.close_lichess(window, cx);
                self.redo = Some(Redo::Lichess(Box::new(game)));
            }
            return;
        }
        match self.redo.take() {
            Some(Redo::Played(game)) => self.open_game(*game, window, cx),
            Some(Redo::Lichess(game)) => self.open_lichess(*game, window, cx),
            None => {}
        }
    }

    fn narrow(&self) -> bool {
        let width = self.area.size().width;
        width > px(0.) && kchess_ui_nav::size_class::SizeClass::of(width).is_compact()
    }
}

impl Render for HistoryPage {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let palette = *cx.global::<Palette>();
        let error = cx.global::<PlayedHandle>().0.read(cx).error.clone();
        let header = v_flex()
            .px(side_padding(window))
            .pt(PAGE_TOP)
            .child(source_tabs(self.source, cx, &palette));
        if let Some((game, replay)) = self.open.clone() {
            return div()
                .size_full()
                .on_key_down(cx.listener(|this, event: &KeyDownEvent, window, cx| {
                    if widgets::is_escape(event) {
                        this.close_game(window, cx);
                        cx.stop_propagation();
                    }
                }))
                .child(self.render_open(&game, &replay, window, cx, &palette))
                .into_any_element();
        }
        if self.source == Source::Lichess
            && let Some((game, replay)) = self.lichess.open.clone()
        {
            return div()
                .size_full()
                .on_key_down(cx.listener(|this, event: &KeyDownEvent, window, cx| {
                    if widgets::is_escape(event) {
                        this.close_lichess(window, cx);
                        cx.stop_propagation();
                    }
                }))
                .child(self.render_lichess_open(&game, &replay, window, cx, &palette))
                .into_any_element();
        }
        let body = match self.source {
            Source::Lichess => self.render_lichess(window, cx, &palette),
            Source::Bookmarks => self.render_bookmarks(cx, &palette),
            Source::Imported => self.render_imported(cx, &palette),
            _ => self.render_list(cx, &palette),
        };
        div()
            .id("history-page")
            .track_focus(&self.focus)
            .size_full()
            .relative()
            .overflow_y_scroll()
            .child(self.area.probe(cx))
            .child(header)
            .child(
                v_flex()
                    .gap(space::L)
                    .pt(space::XL)
                    .pb(PAGE_BOTTOM)
                    .px(side_padding(window))
                    .children(
                        self.message
                            .clone()
                            .map(|message| widgets::caption(message, &palette)),
                    )
                    .children(error.map(|error| {
                        div()
                            .text_size(font::LARGE)
                            .text_color(palette.error)
                            .child(SharedString::from(error))
                    }))
                    .child(body),
            )
            .into_any_element()
    }
}

impl kchess_ui_nav::page::PageAction for Action {
    fn info(&self) -> kchess_ui_nav::page::ActionInfo {
        use kchess_ui_nav::page::ActionInfo;
        match self {
            Action::AllGames => ActionInfo::new(
                "history:all",
                text::history::ALL_GAMES,
                "arrow-left",
                "back list",
            ),
            Action::Export => ActionInfo::new(
                "history:export",
                text::history::EXPORT_PGN,
                "download",
                "save file",
            ),
            Action::Analyse => ActionInfo::new(
                "history:analyse",
                text::history::OPEN_ANALYSIS,
                "chart-line",
                "analysis board",
            ),
            Action::Review => ActionInfo::new(
                "history:review",
                text::NAV_REVIEW,
                "chart-line",
                "analysis accuracy",
            ),
            Action::Sync => ActionInfo::new(
                "history:sync",
                text::SYNC_GAMES,
                "refresh-cw",
                "lichess download",
            ),
            Action::ClearFilters => ActionInfo::new(
                "history:clear",
                text::history::CLEAR_FILTERS,
                "x",
                "reset all",
            ),
        }
    }
}

impl PageView for HistoryPage {
    const PAGE: Page = Page::History;

    type Action = Action;

    fn create(window: &mut Window, cx: &mut Context<Self>) -> Self {
        HistoryPage::new(window, cx)
    }

    fn location(&self, _cx: &App) -> Option<SharedString> {
        Some(self.source.label().into())
    }

    fn follow(&mut self, link: Link, window: &mut Window, cx: &mut Context<Self>) {
        match link {
            Link::PlayedGame(id) => self.show_game(&id, window, cx),
            Link::LichessGames => self.show_lichess(cx),
            Link::LichessAccount(account) => self.show_lichess_account(account, window, cx),
            Link::LichessGame(game) => self.show_lichess_game(*game, window, cx),
            _ => {}
        }
    }

    fn can_step(&self, direction: kchess_ui_nav::swipe::Direction, cx: &App) -> bool {
        if direction < 0 {
            return self.open.is_some() || self.lichess.open.is_some();
        }
        match &self.redo {
            Some(Redo::Played(game)) => {
                self.open.is_none() && self.games(cx).iter().any(|entry| entry.id == game.id)
            }
            Some(Redo::Lichess(game)) => {
                self.source == Source::Lichess
                    && self.lichess.open.is_none()
                    && self.lichess.games.iter().any(|entry| entry.id == game.id)
            }
            None => false,
        }
    }

    fn step(
        &mut self,
        direction: kchess_ui_nav::swipe::Direction,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        HistoryPage::step(self, direction, window, cx);
    }

    fn search_fields(&self) -> Vec<Entity<InputState>> {
        vec![self.search_input.clone(), self.lichess.search_input.clone()]
    }

    fn actions(&self, cx: &App) -> Vec<Action> {
        if self.open.is_some() {
            return vec![Action::AllGames, Action::Export, Action::Analyse];
        }
        if self.source != Source::Lichess {
            return Vec::new();
        }
        if let Some((game, _)) = &self.lichess.open {
            let mut actions = vec![Action::AllGames];
            if crate::game::pgn_analysable(game.pgn.as_deref().unwrap_or_default()) {
                actions.push(Action::Review);
            }
            return actions;
        }
        let accounts = crate::accounts::handle(cx).read(cx);
        let mut actions = Vec::new();
        let syncable = accounts.can_sync();
        if syncable && !accounts.working() {
            actions.push(Action::Sync);
        }
        if accounts.game_count() > 0 && self.lichess_filtered() {
            actions.push(Action::ClearFilters);
        }
        actions
    }

    fn act(this: &Entity<Self>, action: Action, window: &mut Window, cx: &mut App) {
        this.update(cx, |page, cx| page.act(action, window, cx));
    }

    fn places(_: &App) -> Vec<kchess_ui_nav::page::PageCommand> {
        vec![kchess_ui_nav::page::PageCommand {
            info: kchess_ui_nav::page::ActionInfo::new(
                "history:lichess",
                text::history::LICHESS_GAMES,
                "history",
                "synced online played",
            ),
            detail: Some(Self::PAGE.info().label.into()),
            run: std::rc::Rc::new(open_lichess),
        }]
    }
}

pub(crate) fn open_lichess(window: &mut Window, cx: &mut App) {
    kchess_ui_nav::link::follow(Link::LichessGames, window, cx);
}

#[cfg(test)]
mod tests;
