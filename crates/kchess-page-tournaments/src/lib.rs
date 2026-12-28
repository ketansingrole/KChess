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

use kchess_contracts::calls::{self, CoreCall};
use kchess_contracts::check::{
    Bounded, OptionalAccount, TeamId, TournamentId, TournamentPassword, Username,
};
use kchess_contracts::types::{
    Reply, TeamStanding, TournamentDetail, TournamentList, TournamentStanding, TournamentStatus,
    TournamentSummary, TournamentSystem,
};
use kchess_ui_app::live::Live;
use kchess_ui_app::loading::{Epoch, Turn};
use kchess_ui_nav::link::{Link, follow};
use kchess_ui_nav::page::{LoadAgain, PageView};
use std::time::{Duration, Instant};

use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::component::{Disableable as _, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use kchess_ui::direction::h_flex;

use kchess_ui::icon;
use kchess_ui::theme::Palette;
use kchess_ui_app::core::AppCore;
use kchess_ui_board::game::surface::TakesKeys as _;
use kchess_ui_board::widgets::{self, Pill};
use kchess_ui_nav::play_layout::{Measured, PAGE_BOTTOM, PAGE_TOP, side_padding};

mod create;
mod event;
mod form;
mod joining;
mod organise;
mod pairings;
mod swiss;
mod timeline;

use kchess_ui_data::event_rows::control;

const RESULTS_PAGE: usize = 25;
const MAX_RESULTS: usize = 1000;

const REFRESH_EVERY: Duration = Duration::from_secs(15);
const WAITING_REFRESH_EVERY: Duration = Duration::from_secs(60);
const CLOCK_TICK: Duration = Duration::from_millis(250);

fn refresh_due(status: TournamentStatus, since: Duration) -> bool {
    const SLACK: Duration = Duration::from_secs(2);
    match status {
        TournamentStatus::Started => since + SLACK >= REFRESH_EVERY,
        TournamentStatus::Created => since + SLACK >= WAITING_REFRESH_EVERY,
        TournamentStatus::Finished => false,
    }
}

fn open_to_join(detail: &TournamentDetail) -> bool {
    detail.summary.playable
        && detail
            .verdicts
            .as_ref()
            .is_none_or(|verdicts| verdicts.accepted)
        && !needs_battle_team(detail)
}

fn needs_battle_team(detail: &TournamentDetail) -> bool {
    detail
        .team_battle
        .as_ref()
        .is_some_and(|battle| battle.join_with.is_empty() && detail.me.is_none())
}

fn battle_team(detail: &TournamentDetail, chosen: usize) -> Option<String> {
    let teams = &detail.team_battle.as_ref()?.join_with;
    teams.get(chosen).or(teams.first()).cloned()
}

fn system_about(system: TournamentSystem) -> &'static str {
    match system {
        TournamentSystem::Arena => text::tournaments::ARENA_PLAY_AS_MANY_GAMES_AS.as_str(),
        TournamentSystem::Swiss => text::tournaments::SWISS_A_SET_NUMBER_OF_ROUNDS.as_str(),
    }
}

struct Open {
    system: TournamentSystem,
    id: String,
    detail: Option<TournamentDetail>,
    received: Instant,
    error: Option<kchess_contracts::said::Said>,
    unanswered: bool,
    page: usize,
    epoch: Epoch,
    results: Option<Vec<TournamentStanding>>,
    results_error: Option<kchess_contracts::said::Said>,
    results_unanswered: bool,
    results_reads: Epoch,
    teams: Option<Vec<TeamStanding>>,
    teams_reads: Epoch,
    battle_team: usize,
}

impl Open {
    fn new(system: TournamentSystem, id: &str) -> Open {
        Open {
            system,
            id: id.to_string(),
            detail: None,
            received: Instant::now(),
            error: None,
            unanswered: false,
            page: 1,
            epoch: Epoch::default(),
            results: None,
            results_error: None,
            results_unanswered: false,
            results_reads: Epoch::default(),
            teams: None,
            teams_reads: Epoch::default(),
            battle_team: 0,
        }
    }

    fn shows_results(&self) -> bool {
        self.system == TournamentSystem::Arena
            && self
                .detail
                .as_ref()
                .is_some_and(|detail| detail.summary.status == TournamentStatus::Finished)
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Action {
    Refresh,
    Create,
    Back,
    Join,
    Game,
    Pause,
    Withdraw,
    CreateSwiss,
    Download,
    SaveTrf,
    Edit,
    TeamBattle,
    NextRound,
    End,
    Pairings,
}

pub struct TournamentsPage {
    playable_only: bool,
    list: Option<TournamentList>,
    loading: kchess_ui_app::loading::Loading,
    joined: Entity<Live<calls::JoinedTournaments>>,
    open: Option<Open>,
    redo: Option<(TournamentSystem, String)>,
    password: Entity<InputState>,
    acting: kchess_ui_app::loading::Loading,
    saving_trf: bool,
    featured_board: Option<Entity<kchess_ui_board::board::ChessBoard>>,
    schedule: ScrollHandle,
    schedule_area: Measured,
    scrolled_to_now: bool,
    focus: FocusHandle,
    visible: bool,
    _refresh: Task<()>,
    _clock: Task<()>,
    _subscriptions: Vec<Subscription>,
}

impl Focusable for TournamentsPage {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl TournamentsPage {
    pub(crate) fn new(window: &mut Window, cx: &mut Context<Self>) -> TournamentsPage {
        let password = cx.new(|cx| {
            InputState::new(window, cx)
                .masked(true)
                .placeholder_in_language(text::tournaments::ENTRY_CODE_IF_ANY, window, cx)
        });
        let accounts = kchess_ui_app::accounts::handle(cx);
        let databases = cx
            .global::<kchess_ui_data::game_db::GameDbHandle>()
            .0
            .clone();
        let joined = Live::new(calls::JoinedTournaments {}, "tournaments", cx);
        let subscriptions = vec![
            cx.subscribe_in(
                &databases,
                window,
                |_, _, event: &kchess_ui_data::game_db::GameDbEvent, window, cx| {
                    if let kchess_ui_data::game_db::GameDbEvent::TournamentDownloaded {
                        database,
                        added,
                    } = event
                    {
                        window.push_notice(
                            kchess_ui::notice::Notice::success(text::tournaments::saved_to(
                                text::games_count(text::Count::of(*added as f64)),
                                &database.name,
                            )),
                            cx,
                        );
                    }
                    cx.notify();
                },
            ),
            cx.observe(&databases, |_, _, cx| cx.notify()),
            cx.observe(&accounts, |_, _, cx| cx.notify()),
            kchess_ui_app::accounts::on_sign_in(cx, Self::signed_in),
            cx.observe(&joined, |_, _, cx| cx.notify()),
            cx.subscribe_in(
                &password,
                window,
                |this, _, event: &InputEvent, window, cx| {
                    if let InputEvent::PressEnter { .. } = event
                        && this.may_join(cx)
                    {
                        this.join(window, cx);
                    }
                },
            ),
        ];
        let refresh = kchess_ui_app::timer::every(REFRESH_EVERY, cx, |this, cx| {
            if this.refresh_due() {
                this.load_event(cx);
            }
            true
        });
        let clock = Self::tick_clock(cx);
        let mut page = TournamentsPage {
            playable_only: false,
            list: None,
            loading: Default::default(),
            joined,
            open: None,
            redo: None,
            password,
            acting: Default::default(),
            saving_trf: false,
            featured_board: None,
            schedule: ScrollHandle::new(),
            schedule_area: Measured::default(),
            scrolled_to_now: false,
            focus: cx.focus_handle(),
            visible: true,
            _refresh: refresh,
            _clock: clock,
            _subscriptions: subscriptions,
        };
        page.refresh(cx);
        page
    }

    fn tick_clock(cx: &mut Context<Self>) -> Task<()> {
        kchess_ui_app::timer::every(CLOCK_TICK, cx, |this, cx| {
            let running = this.open.as_ref().is_some_and(|open| {
                open.detail.as_ref().is_some_and(|detail| {
                    detail.summary.status != TournamentStatus::Finished
                        && detail
                            .extras
                            .featured
                            .as_ref()
                            .and_then(event::featured_running)
                            .is_some()
                })
            });
            if running {
                cx.notify();
            }
            true
        })
    }

    fn account_arg(cx: &App) -> Result<OptionalAccount, kchess_contracts::CoreError> {
        OptionalAccount::new(kchess_ui_app::accounts::active(cx).unwrap_or_default())
    }

    fn refresh(&mut self, cx: &mut Context<Self>) {
        let turn = self.loading.start();
        cx.notify();
        if self.list.is_none() && kchess_ui_app::accounts::active(cx).is_some() {
            self.read_public_list_first(turn, cx);
        } else {
            self.read_list(turn, cx);
        }
    }

    fn read_public_list_first(&mut self, turn: Turn, cx: &mut Context<Self>) {
        let call = cx
            .global::<AppCore>()
            .lookup(OptionalAccount::new("").map(|account| calls::Tournaments { account }));
        let task = cx.spawn(async move |this, cx| {
            let answer = call.await;
            this.update(cx, |this, cx| {
                if !this.loading.is_current(turn) {
                    return;
                }
                this.show_list(answer);
                this.read_list(turn, cx);
                cx.notify();
            })
            .ok();
        });
        self.loading.hold(task);
    }

    fn read_list(&mut self, turn: Turn, cx: &mut Context<Self>) {
        let call = cx
            .global::<AppCore>()
            .lookup(Self::account_arg(cx).map(|account| calls::Tournaments { account }));
        let task = cx.spawn(async move |this, cx| {
            let answer = call.await;
            this.update(cx, |this, cx| {
                if !this.loading.answered(turn) {
                    return;
                }
                this.show_list(answer);
                cx.notify();
            })
            .ok();
        });
        self.loading.hold(task);
    }

    fn show_list(&mut self, answer: Result<TournamentList, kchess_contracts::CoreError>) {
        match answer {
            Ok(list) => {
                self.list = Some(list);
                self.loading.clear_error();
                self.open_on_now();
            }
            Err(cause) => self.loading.failed("tournaments", &cause),
        }
    }

    fn reload_joined(&mut self, cx: &mut Context<Self>) {
        self.joined.update(cx, |live, cx| live.refresh(cx));
    }

    fn joined<'a>(&self, cx: &'a App) -> &'a [kchess_contracts::types::JoinedTournament] {
        self.joined.read(cx).value().map_or(&[], Vec::as_slice)
    }

    fn is_joined(
        &self,
        system: TournamentSystem,
        id: &str,
        account: Option<&str>,
        cx: &App,
    ) -> bool {
        let now = kchess_games::now_ms() as f64;
        let Some(account) = account else {
            return false;
        };
        self.joined(cx).iter().any(|entry| {
            entry.system == system
                && entry.id == id
                && entry.joined_by(account)
                && entry.until > now
        })
    }

    pub(crate) fn show_event(
        &mut self,
        system: TournamentSystem,
        id: &str,
        cx: &mut Context<Self>,
    ) {
        self.redo = None;
        let same = self
            .open
            .as_ref()
            .is_some_and(|open| open.system == system && open.id == id);
        if !same {
            self.open = Some(Open::new(system, id));
        }
        self.load_event(cx);
        cx.notify();
    }

    pub(crate) fn show_known_event(&mut self, id: &str, cx: &mut Context<Self>) {
        let swiss = self
            .joined(cx)
            .iter()
            .any(|entry| entry.id == id && entry.system == TournamentSystem::Swiss)
            || self
                .list
                .as_ref()
                .is_some_and(|list| list.swiss.iter().any(|entry| entry.id == id));
        let system = if swiss {
            TournamentSystem::Swiss
        } else {
            TournamentSystem::Arena
        };
        self.show_event(system, id, cx);
    }

    fn close_event(&mut self, cx: &mut Context<Self>) {
        self.open = None;
        self.scrolled_to_now = false;
        self.open_on_now();
        cx.notify();
    }

    fn refresh_due(&self) -> bool {
        self.visible
            && self.open.as_ref().is_some_and(|open| {
                open.detail.as_ref().is_some_and(|detail| {
                    refresh_due(detail.summary.status, open.received.elapsed())
                })
            })
    }

    pub(crate) fn hidden(&mut self) {
        self.visible = false;
    }

    pub(crate) fn shown(&mut self, cx: &mut Context<Self>) {
        self.visible = true;
        if self.refresh_due() {
            self.load_event(cx);
        }
    }

    fn load_event(&mut self, cx: &mut Context<Self>) {
        let account = Self::account_arg(cx);
        let Some(open) = &mut self.open else {
            return;
        };
        let epoch = open.epoch.start();
        open.unanswered = false;
        let (system, id, page) = (open.system, open.id.clone(), open.page);
        let call = cx.global::<AppCore>().lookup(calls::build(|| {
            Ok(calls::Tournament {
                system,
                id: TournamentId::new(id.clone())?,
                account: account?,
                page: Some(Bounded::new(page as u64)?),
            })
        }));
        let task = cx.spawn(async move |this, cx| {
            let answer = call.await;
            this.update(cx, |this, cx| {
                let Some(open) = this.open.as_mut().filter(|open| {
                    open.epoch.is_current(epoch) && open.system == system && open.id == id
                }) else {
                    return;
                };
                let (mut results, mut teams) = (false, false);
                match answer {
                    Ok(detail) => {
                        let running = detail.summary.status != TournamentStatus::Finished;
                        teams = detail.team_battle.is_some() && (running || open.teams.is_none());
                        open.detail = Some(detail);
                        open.received = Instant::now();
                        open.error = None;
                        results = open.shows_results() && open.results.is_none();
                    }
                    Err(cause) => {
                        open.unanswered = cause.is_unanswered();
                        open.error = Some(kchess_ui_app::loading::failed("tournaments", &cause))
                    }
                }
                this.show_featured(cx);
                if results {
                    this.load_results(cx);
                }
                if teams {
                    this.load_teams(cx);
                }
                this.reload_joined(cx);
                cx.notify();
            })
            .ok();
        });
        open.epoch.hold(task);
    }

    fn go_to_page(&mut self, page: usize, cx: &mut Context<Self>) {
        let Some(open) = &mut self.open else {
            return;
        };
        open.page = page.max(1);
        if open.shows_results() {
            let wanted = open.page * RESULTS_PAGE;
            let covered = open
                .results
                .as_ref()
                .is_some_and(|rows| rows.len() >= wanted);
            if !covered {
                open.results = None;
                self.load_results(cx);
            }
            cx.notify();
        } else {
            self.load_event(cx);
        }
    }

    fn load_results(&mut self, cx: &mut Context<Self>) {
        let Some(open) = &mut self.open else {
            return;
        };
        let turn = open.results_reads.start();
        open.results_error = None;
        open.results_unanswered = false;
        let nb = (open.page * RESULTS_PAGE).min(MAX_RESULTS);
        let (system, id) = (open.system, open.id.clone());
        let call = cx.global::<AppCore>().lookup(calls::build(|| {
            Ok(calls::TournamentResults {
                id: TournamentId::new(id.clone())?,
                nb: Some(Bounded::new(nb as u64)?),
            })
        }));
        let task = cx.spawn(async move |this, cx| {
            let answer = call.await;
            this.update(cx, |this, cx| {
                let Some(open) = this.open.as_mut().filter(|open| {
                    open.results_reads.is_current(turn) && open.system == system && open.id == id
                }) else {
                    return;
                };
                match answer {
                    Ok(results) => open.results = Some(results),
                    Err(cause) => {
                        open.results_unanswered = cause.is_unanswered();
                        open.results_error =
                            Some(kchess_ui_app::loading::failed("tournaments", &cause))
                    }
                }
                cx.notify();
            })
            .ok();
        });
        open.results_reads.hold(task);
    }

    fn load_teams(&mut self, cx: &mut Context<Self>) {
        let Some(open) = &mut self.open else {
            return;
        };
        let turn = open.teams_reads.start();
        let (system, id) = (open.system, open.id.clone());
        let call = cx.global::<AppCore>().lookup(calls::build(|| {
            Ok(calls::TournamentTeams {
                id: TournamentId::new(id.clone())?,
            })
        }));
        let task = cx.spawn(async move |this, cx| {
            let answer = call.await;
            this.update(cx, |this, cx| {
                let Some(open) = this.open.as_mut().filter(|open| {
                    open.teams_reads.is_current(turn) && open.system == system && open.id == id
                }) else {
                    return;
                };
                match answer {
                    Ok(teams) => open.teams = Some(teams),
                    Err(cause) => {
                        kchess_ui_app::loading::failure("tournaments", &cause);
                    }
                }
                cx.notify();
            })
            .ok();
        });
        open.teams_reads.hold(task);
    }
}

impl Render for TournamentsPage {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let palette = *cx.global::<Palette>();
        let showing_event = self.open.is_some();
        let failed = self.list.is_none() && self.loading.error().is_some();
        let header = h_flex()
            .gap(space::S)
            .flex_wrap()
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .when(!showing_event && self.list.is_some(), |lead| {
                        lead.min_w(px(320.)).child(timeline::legend(&palette))
                    }),
            )
            .child(self.header_controls(showing_event, failed, cx, &palette));
        let reconnect = self.reconnect_notice(cx);
        let body = if showing_event {
            self.event_view(cx, &palette)
        } else {
            self.schedule_view(cx, &palette)
        };
        div()
            .id("tournaments-page")
            .track_focus(&self.focus)
            .on_key_down(cx.listener(|this, event: &KeyDownEvent, window, cx| {
                if this.open.is_some()
                    && kchess_ui_board::board::page_has_keys(&this.focus, window, cx)
                    && widgets::is_escape(event)
                {
                    this.close_event(cx);
                    cx.stop_propagation();
                }
            }))
            .takes_keys(&self.focus)
            .size_full()
            .overflow_hidden()
            .child(
                v_flex()
                    .size_full()
                    .gap(space::L)
                    .px(side_padding(window))
                    .pt(PAGE_TOP)
                    .pb(PAGE_BOTTOM)
                    .child(header.flex_none())
                    .children(reconnect)
                    .child(
                        div()
                            .id(if showing_event {
                                "event-body"
                            } else {
                                "schedule-body"
                            })
                            .flex_1()
                            .min_h_0()
                            .overflow_y_scroll()
                            .restrict_scroll_to_axis()
                            .child(body),
                    ),
            )
    }
}

impl kchess_ui_nav::page::PageAction for Action {
    fn info(&self) -> kchess_ui_nav::page::ActionInfo {
        use kchess_ui_nav::page::ActionInfo;
        let (id, label, glyph, keywords) = match self {
            Action::Refresh => (
                "refresh",
                text::tournaments::REFRESH,
                "refresh-cw",
                "reload schedule",
            ),
            Action::Create => (
                "create",
                text::tournaments::CREATE_ARENA,
                "plus",
                "new tournament host",
            ),
            Action::Back => (
                "back",
                text::tournaments::ALL_TOURNAMENTS,
                "arrow-left",
                "schedule list",
            ),
            Action::Join => (
                "join",
                text::tournaments::JOIN,
                "log-in",
                "enter tournament",
            ),
            Action::Game => (
                "game",
                text::tournaments::GO_TO_YOUR_GAME,
                "swords",
                "play pairing",
            ),
            Action::Pause => ("pause", text::tournaments::PAUSE, "pause", "leave arena"),
            Action::Withdraw => (
                "withdraw",
                text::tournaments::WITHDRAW,
                "log-out",
                "leave tournament",
            ),
            Action::CreateSwiss => (
                "create-swiss",
                text::tournaments::CREATE_SWISS,
                "plus",
                "new team tournament",
            ),
            Action::Download => (
                "download",
                text::tournaments::DOWNLOAD_GAMES,
                "download",
                "save games database",
            ),
            Action::SaveTrf => (
                "trf",
                text::tournaments::SAVE_TRF,
                "file-text",
                "fide report export",
            ),
            Action::Edit => (
                "edit",
                text::tournaments::EDIT,
                "pencil",
                "change settings organise",
            ),
            Action::TeamBattle => (
                "teams",
                text::PAGE_TEAMS,
                "people-team",
                "team battle organise",
            ),
            Action::NextRound => (
                "next-round",
                text::tournaments::NEXT_ROUND,
                "skip-forward",
                "schedule swiss round",
            ),
            Action::End => (
                "end",
                text::tournaments::CANCEL_EVENT,
                "circle-x",
                "terminate end organise",
            ),
            Action::Pairings => (
                "pairings",
                text::tournaments::BULK_PAIRINGS,
                "users",
                "schedule games between my accounts start clocks",
            ),
        };
        ActionInfo::new(format!("tournaments:{id}"), label, glyph, keywords)
    }
}

impl PageView for TournamentsPage {
    const PAGE: kchess_ui_nav::page::Page = kchess_ui_nav::page::Page::Tournaments;

    type Action = Action;

    fn can_step(&self, direction: kchess_ui_nav::swipe::Direction, _cx: &App) -> bool {
        let open = self.open.is_some();
        if direction < 0 {
            open
        } else {
            !open && self.redo.is_some()
        }
    }

    fn step(
        &mut self,
        direction: kchess_ui_nav::swipe::Direction,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.can_step(direction, cx) {
            return;
        }
        if direction < 0 {
            self.redo = self
                .open
                .as_ref()
                .map(|event| (event.system, event.id.clone()));
            self.close_event(cx);
        } else if let Some(saved) = self.redo.take() {
            self.show_event(saved.0, &saved.1, cx);
        }
    }

    fn create(window: &mut Window, cx: &mut Context<Self>) -> Self {
        TournamentsPage::new(window, cx)
    }

    fn shown(this: &Entity<Self>, again: bool, _window: &mut Window, cx: &mut App) {
        if !again {
            this.update(cx, |tournaments, cx| tournaments.shown(cx));
        }
    }

    fn hidden(this: &Entity<Self>, _window: &mut Window, cx: &mut App) {
        this.update(cx, |tournaments, _| tournaments.hidden());
    }

    fn unanswered(&self, _cx: &App) -> Vec<LoadAgain<Self>> {
        match &self.open {
            None if self.list.is_none() && self.loading.unanswered() => {
                vec![|this, _, cx| this.refresh(cx)]
            }
            Some(open) if open.detail.is_none() && open.unanswered => {
                vec![|this, _, cx| this.load_event(cx)]
            }
            Some(open) if open.shows_results() && open.results_unanswered => {
                vec![|this, _, cx| this.load_results(cx)]
            }
            _ => Vec::new(),
        }
    }

    fn location(&self, _cx: &App) -> Option<SharedString> {
        let detail = self.open.as_ref()?.detail.as_ref()?;
        Some(detail.summary.name.clone().into())
    }

    fn follow(&mut self, link: Link, _window: &mut Window, cx: &mut Context<Self>) {
        match link {
            Link::Tournament { system, id } => self.show_event(system, &id, cx),
            Link::TournamentById(id) => self.show_known_event(&id, cx),
            _ => {}
        }
    }

    fn actions(&self, cx: &App) -> Vec<Action> {
        let Some(open) = &self.open else {
            let mut actions = Vec::new();
            if !self.loading.busy() {
                actions.push(Action::Refresh);
            }
            if self.leads_teams() {
                actions.push(Action::CreateSwiss);
            }
            actions.push(Action::Create);
            if Self::can_pair(cx) {
                actions.push(Action::Pairings);
            }
            return actions;
        };
        let mut actions = vec![Action::Back];
        actions.extend(self.event_actions(open.detail.as_ref(), cx));
        actions.extend(self.tool_actions(open.detail.as_ref(), cx));
        if self.leads_teams() {
            actions.push(Action::CreateSwiss);
        }
        actions.push(Action::Create);
        actions
    }

    fn act(this: &Entity<Self>, action: Action, window: &mut Window, cx: &mut App) {
        this.update(cx, |page, cx| page.run(action, window, cx));
    }
}

pub fn open_event(system: TournamentSystem, id: &str, window: &mut Window, cx: &mut App) {
    let id = id.to_string();
    kchess_ui_nav::shell::show::<TournamentsPage>(window, cx, move |page, _, cx| {
        page.show_event(system, &id, cx)
    });
}

#[cfg(test)]
mod tests;
