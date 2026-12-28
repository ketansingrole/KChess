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
use kchess_ui::space;
use kchess_ui::text;

mod cards;
mod chesscom;
mod fide;
mod loading;
mod message;
mod notes;
mod rating_speeds;
mod tournaments;

use kchess_contracts::calls;
use kchess_contracts::check::{MessageText, PresenceUsers, Username};
use kchess_contracts::types::{
    ActivityDay, Crosstable, GameSite, LeaderboardEntry, LichessGame, LichessRelation, PerfResult,
    PerfStats, RelationAction, Reply, TopList, UserPresence,
};
use kchess_ui_app::loading::{Epoch, Loading, PageReads, Turn};
use kchess_ui_app::log::ResultExt as _;
use kchess_ui_app::prefs::ViewPreference;
use kchess_ui_nav::link::{Link, follow as follow_link};
use kchess_ui_nav::page::{LoadAgain, PageView};
use std::rc::Rc;

use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::input::{InputState, Textarea, TextareaState};
use gpui_kit::component::menu::{DropdownMenu as _, PopupMenuItem};
use gpui_kit::component::select::{Select, SelectEvent, SelectState};
use gpui_kit::component::{Disableable as _, Sizable as _, WindowExt as _, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use kchess_contracts::types::{FidePlayer, LeaderboardCategory, LeaderboardTitles, LichessUser};
use kchess_domain::perf::{Perf, Speed};
use kchess_ui::direction::h_flex;

use kchess_ui::icon;
use kchess_ui::theme::{Palette, radii};
use kchess_ui_app::core::AppCore;
use kchess_ui_board::game_rows::{RowDetail, game_row};
use kchess_ui_board::widgets::{self, Choice, Look};
use kchess_ui_data::player_search::{self, NameField, NameGroup, NameMatches, player_link};
use kchess_ui_data::rating_history::{Retry, has_points};
use kchess_ui_nav::play_layout::{PAGE_BOTTOM, PAGE_TOP, side_padding};
use message::MessageDialog;
use rating_speeds::RatingSpeeds;

fn titles() -> impl Iterator<Item = LeaderboardTitles> {
    LeaderboardTitles::ALL
        .iter()
        .copied()
        .filter(|title| !matches!(title, LeaderboardTitles::All | LeaderboardTitles::Titled))
}

fn board_perfs() -> impl Iterator<Item = Perf> {
    Perf::ALL
        .into_iter()
        .filter(|perf| *perf != Perf::Speed(Speed::Correspondence))
}

fn perfs() -> impl Iterator<Item = (&'static str, &'static str)> {
    use kchess_domain::misc::constants::PERF_TYPES;
    use kchess_domain::records::ratings::perf_label;
    PERF_TYPES
        .iter()
        .map(|key| (*key, perf_label(key).unwrap_or(key)))
}

fn played_perfs(profile: &LichessUser) -> Vec<(&'static str, &'static str)> {
    profile.played(perfs())
}

fn hours(seconds: f64) -> String {
    let hours = seconds / 3600.;
    if hours >= 1. {
        format!("{} h", hours.round())
    } else {
        text::players::min(&((seconds / 60.).round()))
    }
}

fn local_date(millis: f64) -> String {
    kchess_ui::dates::local(millis)
        .map(|date| kchess_ui::locale::format(kchess_ui::locale::Form::Date, date.datetime()))
        .unwrap_or_else(|| "?".into())
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Action {
    Follow,
    Challenge,
    Message,
    Watch,
}

fn follow(name: String, window: &mut Window, cx: &mut App) {
    kchess_ui_app::accounts::handle(cx).update(cx, |accounts, cx| {
        accounts.follow(name, window, cx, |_, _, _| {})
    });
}

enum PlayerTarget {
    Online(GameSite, String),
    Fide(u64),
}

pub struct PlayersPage {
    reads: PageReads,
    site: GameSite,
    chesscom: Option<kchess_contracts::types::ChesscomPlayer>,
    chesscom_speed: kchess_contracts::types::ChesscomSpeed,
    list_scroll: widgets::NestedScroll,
    input: Entity<InputState>,
    profile: Option<LichessUser>,
    redo: Option<PlayerTarget>,
    status: Option<UserPresence>,
    perf: String,
    perf_select: Entity<SelectState<Vec<Choice>>>,
    stats: Option<PerfStats>,
    stats_loading: Loading,
    record: Option<Crosstable>,
    extras_failed: Vec<text::Message>,
    games: Option<Vec<LichessGame>>,
    games_error: bool,
    games_unanswered: bool,
    looked_up: String,
    events: tournaments::PlayerEvents,
    history: Entity<RatingSpeeds>,
    days: Option<Vec<ActivityDay>>,
    days_error: bool,
    relation: Option<LichessRelation>,
    extras_account: Option<String>,
    account_epoch: Epoch,
    notes: Option<Vec<kchess_contracts::types::PlayerNote>>,
    notes_loading: Loading,
    board: Option<Vec<LeaderboardEntry>>,
    tops: Option<Vec<TopList>>,
    board_loading: Loading,
    board_perf: LeaderboardCategory,
    board_select: Entity<SelectState<Vec<Choice>>>,
    board_title: LeaderboardTitles,
    title_select: Entity<SelectState<Vec<Choice>>>,
    title_choices_for: Option<Turn>,
    names: NameMatches,
    profile_loading: Loading,
    fide_search: bool,
    fide: Option<FidePlayer>,
    fide_loading: Loading,
    fide_asked: Option<u64>,
    fide_history: Entity<RatingSpeeds>,
    focus: FocusHandle,
    _subscriptions: Vec<Subscription>,
}

impl Focusable for PlayersPage {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl PlayersPage {
    fn name_field(&mut self, field: NameField, window: &mut Window, cx: &mut Context<Self>) {
        match field {
            NameField::Entered(entered) if self.fide_search => self.enter_fide(entered, window, cx),
            NameField::Entered(Some(name)) => self.pick(name, window, cx),
            NameField::Entered(None) => self.lookup(None, window, cx),
            NameField::Changed => {
                self.profile_loading.clear_error();
                self.fide_loading.clear_error();
                if self.fide_search {
                    self.search_fide(cx)
                } else {
                    self.search_names(cx)
                }
            }
        }
    }

    fn perf_chosen(
        &mut self,
        _: Entity<SelectState<Vec<Choice>>>,
        event: &SelectEvent<Vec<Choice>>,
        cx: &mut Context<Self>,
    ) {
        if let SelectEvent::Confirm(Some(value)) = event
            && self.site == GameSite::Chesscom
        {
            self.choose_chesscom_speed(value, cx);
        } else if let SelectEvent::Confirm(Some(value)) = event
            && *value != self.perf.as_str()
        {
            self.perf = value.to_string();
            self.load_stats(cx);
        }
    }

    fn board_chosen(
        &mut self,
        _: Entity<SelectState<Vec<Choice>>>,
        event: &SelectEvent<Vec<Choice>>,
        cx: &mut Context<Self>,
    ) {
        if let SelectEvent::Confirm(Some(value)) = event
            && let Some(chosen) = LeaderboardCategory::from_key(value)
            && chosen != self.board_perf
        {
            self.board_perf = chosen;
            kchess_ui_app::prefs::set(cx, ViewPreference::LeaderboardPerf(Some(chosen)));
            self.load_board(cx);
        }
    }

    fn fide_search(cx: &mut Context<Self>) -> bool {
        kchess_ui_app::prefs::observe(cx, |prefs| {
            (
                prefs.players_recent.clone(),
                prefs.chesscom_players_recent.clone(),
            )
        });
        kchess_ui_app::prefs::get(cx).players_fide == Some(true)
    }

    fn relabel(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let placeholder = self.field_name();
        self.input.update(cx, |input, cx| {
            input.set_placeholder(placeholder, window, cx)
        });
        self.board_select.update(cx, |select, cx| {
            kchess_ui::relabel::relabel_select(select, board_choices(), window, cx)
        });
        self.title_choices_for = None;
        self.sync_title_choices(window, cx);
    }

    pub(crate) fn new(window: &mut Window, cx: &mut Context<Self>) -> PlayersPage {
        let fide_search = Self::fide_search(cx);
        let hint =
            [text::players::LICHESS_USERNAME, text::players::FIDE_PLAYER][usize::from(fide_search)];
        let input = cx.new(|cx| InputState::new(window, cx).placeholder(hint));
        let perf_select = cx.new(|cx| SelectState::new(Vec::new(), None, window, cx));
        let history =
            cx.new(|cx| RatingSpeeds::new(text::players::BUILT_FROM_THE_LAST_200_RATED, cx));
        let fide_history = cx.new(RatingSpeeds::fide);
        let accounts = kchess_ui_app::accounts::handle(cx);
        let board_perf = kchess_ui_app::prefs::get(cx)
            .leaderboard_perf
            .unwrap_or(LeaderboardCategory::Perf(Perf::Speed(Speed::Blitz)));
        let board_items = board_choices();
        let chosen = SharedString::from(board_perf.as_str());
        let board_select = cx.new(|cx| {
            let mut select = SelectState::new(board_items, None, window, cx);
            select.set_selected_value(&chosen, window, cx);
            select
        });
        let board_title = kchess_ui_app::prefs::get(cx)
            .leaderboard_title
            .unwrap_or(LeaderboardTitles::All);
        let title_select = cx.new(|cx| SelectState::new(Vec::new(), None, window, cx));
        kchess_ui::relabel::on_change(window, cx, Self::relabel);
        let subscriptions = vec![
            player_search::follow_name_field(
                &input,
                |page: &mut Self| &mut page.names,
                true,
                window,
                cx,
                Self::name_field,
            ),
            cx.subscribe(&perf_select, Self::perf_chosen),
            cx.subscribe(&board_select, Self::board_chosen),
            cx.subscribe(
                &title_select,
                |this, _, event: &SelectEvent<Vec<Choice>>, cx| {
                    if let SelectEvent::Confirm(Some(value)) = event
                        && let Some(filter) = LeaderboardTitles::from_key(value)
                    {
                        this.show_titles(filter, cx);
                    }
                },
            ),
            cx.observe(&accounts, |this, _, cx| {
                this.account_changed(cx);
                cx.notify();
            }),
            kchess_ui_app::accounts::on_sign_in(cx, Self::signed_in),
        ];
        PlayersPage {
            reads: PageReads::default(),
            site: GameSite::Lichess,
            chesscom: None,
            chesscom_speed: kchess_contracts::types::ChesscomSpeed::Blitz,
            list_scroll: widgets::NestedScroll::new(),
            input,
            profile: None,
            redo: None,
            status: None,
            perf: "blitz".into(),
            perf_select,
            stats: None,
            stats_loading: Loading::default(),
            record: None,
            extras_failed: Vec::new(),
            games: None,
            games_error: false,
            games_unanswered: false,
            looked_up: String::new(),
            events: tournaments::PlayerEvents::default(),
            history,
            days: None,
            days_error: false,
            relation: None,
            extras_account: None,
            account_epoch: Epoch::default(),
            notes: None,
            notes_loading: Loading::default(),
            board: None,
            tops: None,
            board_loading: Loading::default(),
            board_perf,
            board_select,
            board_title,
            title_select,
            title_choices_for: None,
            names: NameMatches::default(),
            profile_loading: Loading::default(),
            fide_search,
            fide: None,
            fide_loading: Loading::default(),
            fide_asked: None,
            fide_history,
            focus: cx.focus_handle(),
            _subscriptions: subscriptions,
        }
        .with_board(cx)
    }

    fn with_board(mut self, cx: &mut Context<Self>) -> Self {
        self.load_board(cx);
        self
    }

    fn load_board(&mut self, cx: &mut Context<Self>) {
        self.board = None;
        self.tops = None;
        let LeaderboardCategory::Perf(perf) = self.board_perf else {
            let tops = self.reads.core(cx).lookup(calls::TopPlayers {});
            self.board_loading.load(
                cx,
                "players",
                |this: &mut Self| &mut this.board_loading,
                tops,
                |this, answer, _| this.tops = answer.ok(),
            );
            cx.notify();
            return;
        };
        let board = self.reads.core(cx).lookup(calls::Leaderboard { perf });
        self.board_loading.load(
            cx,
            "players",
            |this: &mut Self| &mut this.board_loading,
            board,
            |this, answer, cx| {
                this.board = answer.ok();
                kchess_ui::with_window(cx, Self::sync_title_choices);
            },
        );
        cx.notify();
    }

    fn load_missing_board(&mut self, cx: &mut Context<Self>) {
        if self.site == GameSite::Lichess
            && self.board.is_none()
            && self.tops.is_none()
            && !self.board_loading.busy()
        {
            self.load_board(cx);
        }
    }

    fn show_category(&mut self, perf: Perf, window: &mut Window, cx: &mut Context<Self>) {
        let category = LeaderboardCategory::Perf(perf);
        let chosen = SharedString::from(category.as_str());
        self.board_select.update(cx, |select, cx| {
            select.set_selected_value(&chosen, window, cx)
        });
        self.board_perf = category;
        kchess_ui_app::prefs::set(cx, ViewPreference::LeaderboardPerf(Some(category)));
        self.load_board(cx);
    }

    fn show_titles(&mut self, filter: LeaderboardTitles, cx: &mut Context<Self>) {
        if filter != self.board_title {
            self.board_title = filter;
            kchess_ui_app::prefs::set(cx, ViewPreference::LeaderboardTitle(Some(filter)));
            self.title_choices_for = None;
            kchess_ui::with_window(cx, Self::sync_title_choices);
            cx.notify();
        }
    }

    fn sync_title_choices(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(board) = &self.board else {
            return;
        };
        if self.title_choices_for == Some(self.board_loading.current()) {
            return;
        }
        self.title_choices_for = Some(self.board_loading.current());
        let items = title_choices(board, self.board_title);
        let chosen = SharedString::from(self.board_title.as_str());
        self.title_select.update(cx, |select, cx| {
            select.set_items(items, window, cx);
            select.set_selected_value(&chosen, window, cx);
        });
    }

    fn search_names(&mut self, cx: &mut Context<Self>) {
        if self.site != GameSite::Lichess {
            self.names.forget();
            return;
        }
        let typed = self.input.read(cx).value().to_string();
        let shown = self.shown_name();
        self.names.search(
            &typed,
            shown.as_deref(),
            |page: &mut Self| &mut page.names,
            cx,
        );
    }

    #[doc(hidden)]
    pub fn show_player(&mut self, name: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.choose_fide(false, window, cx);
        self.choose_site(GameSite::Lichess, window, cx);
        let shown = self.profile.as_ref().map(|p| p.username.as_str());
        if !self.profile_loading.busy()
            && shown.is_some_and(|shown| shown.eq_ignore_ascii_case(name))
        {
            return;
        }
        let name = name.to_string();
        self.input
            .update(cx, |input, cx| input.set_value(name.clone(), window, cx));
        self.lookup(Some(name), window, cx);
    }

    fn pick_name(&mut self, name: String, window: &mut Window, cx: &mut Context<Self>) {
        if self.site == GameSite::Lichess {
            return self.show_player(&name, window, cx);
        }
        self.input
            .update(cx, |input, cx| input.set_value(name.clone(), window, cx));
        self.lookup_chesscom(name, window, cx);
    }

    fn show_leaderboard(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.profile_loading.stop();
        self.profile = None;
        self.chesscom = None;
        self.fide_loading.stop();
        self.fide = None;
        self.names.clear();
        self.input
            .update(cx, |input, cx| input.set_value("", window, cx));
        self.load_missing_board(cx);
        cx.notify();
    }

    fn shown_name(&self) -> Option<String> {
        self.username()
            .or_else(|| self.chesscom.as_ref().map(|player| player.username.clone()))
    }

    #[doc(hidden)]
    pub fn username(&self) -> Option<String> {
        self.profile
            .as_ref()
            .map(|profile| profile.username.clone())
    }

    pub(crate) fn act(&mut self, action: Action, window: &mut Window, cx: &mut Context<Self>) {
        if !self.actions(cx).contains(&action) {
            return;
        }
        let Some(username) = self.username() else {
            return;
        };
        match action {
            Action::Follow => follow(username, window, cx),
            Action::Challenge => follow_link(Link::ChallengePlayer(username), window, cx),
            Action::Message => self.open_message(window, cx),
            Action::Watch => follow_link(Link::WatchPlayer(username), window, cx),
        }
    }

    fn open_message(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if kchess_ui_app::accounts::handle(cx).read(cx).kid_mode(cx) {
            return;
        }
        let (Some(username), Some(account)) =
            (self.username(), kchess_ui_app::accounts::active(cx))
        else {
            return;
        };
        let dialog = cx.new(|cx| MessageDialog::new(account, username.clone(), window, cx));
        let field = dialog.read(cx).text.clone();
        kchess_ui_board::widgets::open_dialog(window, cx, move |modal, _, _| {
            modal
                .title(text::players::message_3(&username))
                .w(DialogSize::Small)
                .child(dialog.clone())
        });
        window.defer(cx, move |window, cx| {
            field.update(cx, |field, cx| field.focus(window, cx));
        });
    }
}

fn title_shown(filter: LeaderboardTitles, title: Option<&str>) -> bool {
    match filter {
        LeaderboardTitles::All => true,
        LeaderboardTitles::Titled => {
            title.is_some_and(|title| title != LeaderboardTitles::Bot.as_str())
        }
        filter => title == Some(filter.as_str()),
    }
}

fn title_choices(board: &[LeaderboardEntry], chosen: LeaderboardTitles) -> Vec<Choice> {
    let held = |filter: LeaderboardTitles| {
        board
            .iter()
            .filter(|entry| title_shown(filter, entry.title.as_deref()))
            .count()
    };
    let titled = held(LeaderboardTitles::Titled);
    let mut choices = vec![Choice::new(
        LeaderboardTitles::All.as_str(),
        text::players::ALL_PLAYERS,
    )];
    if titled > 0 || chosen == LeaderboardTitles::Titled {
        choices.push(Choice::new(
            LeaderboardTitles::Titled.as_str(),
            text::players::titled_2(titled),
        ));
    }
    choices.extend(titles().filter_map(|title| {
        let count = held(title);
        let name = title.as_str();
        (count > 0 || chosen == title).then(|| Choice::new(name, format!("{name} ({count})")))
    }));
    choices
}

impl Render for PlayersPage {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let palette = *cx.global::<Palette>();
        let followed: Vec<String> = kchess_ui_app::accounts::handle(cx)
            .read(cx)
            .tracked()
            .into_iter()
            .map(|friend| friend.username)
            .collect();
        let search = self.search(&followed, cx, &palette);
        let narrow = !kchess_ui_nav::size_class::SizeClass::of_page(window).is_expanded_or_larger();
        let fide = self
            .fide
            .as_ref()
            .map(|player| self.fide_card(player, &palette));
        let body = self.profile.clone().map(|profile| {
            let profile_card = self.profile_card(&profile, cx, &palette);
            let record = self.record_card(&palette, cx);
            let notes = self.notes_card(&palette, cx);
            let games = self.games_card(cx, &palette);
            let events = self.events_card(cx, &palette);
            let days = self.days_card(narrow, &palette);
            if narrow {
                v_flex()
                    .gap(space::L)
                    .child(profile_card)
                    .child(record)
                    .children(notes)
                    .child(games)
                    .child(events)
                    .child(days)
            } else {
                v_flex()
                    .gap(space::L)
                    .child(
                        h_flex()
                            .items_start()
                            .gap(space::L)
                            .child(
                                v_flex()
                                    .flex_1()
                                    .min_w_0()
                                    .gap(space::L)
                                    .child(profile_card)
                                    .child(games),
                            )
                            .child(
                                v_flex()
                                    .w(px(380.))
                                    .flex_none()
                                    .gap(space::L)
                                    .child(record)
                                    .child(events)
                                    .children(notes),
                            ),
                    )
                    .child(days)
            }
        });
        let body = body.or_else(|| {
            let player = self.chesscom.as_ref()?;
            let profile_card = self.chesscom_profile_card(player, &palette);
            let record = self.chesscom_record_card(player, &palette);
            Some(if narrow {
                v_flex().gap(space::L).child(profile_card).child(record)
            } else {
                h_flex()
                    .items_start()
                    .gap(space::L)
                    .child(div().flex_1().min_w_0().child(profile_card))
                    .child(div().w(px(380.)).flex_none().child(record))
            })
        });
        let open = self.profile.is_some() || self.fide.is_some();
        let board = (self.site == GameSite::Lichess && !open && kchess_ui_app::network::online(cx))
            .then(|| self.board_card(&palette, cx));
        div()
            .id("players-page")
            .track_focus(&self.focus)
            .size_full()
            .overflow_y_scroll()
            .child(
                v_flex()
                    .gap(space::L)
                    .px(side_padding(window))
                    .pt(PAGE_TOP)
                    .pb(PAGE_BOTTOM)
                    .child(search)
                    .children(board)
                    .children(fide)
                    .children(body),
            )
    }
}

impl kchess_ui_nav::page::PageAction for Action {
    fn info(&self) -> kchess_ui_nav::page::ActionInfo {
        use kchess_ui_nav::page::ActionInfo;
        match self {
            Action::Follow => ActionInfo::new(
                "players:follow",
                text::players::FOLLOW_PLAYER,
                "user-plus",
                "friend add",
            ),
            Action::Challenge => ActionInfo::new(
                "players:challenge",
                text::players::CHALLENGE,
                "swords",
                "play game invite",
            ),
            Action::Message => ActionInfo::new(
                "players:message",
                text::players::MESSAGE,
                "message-circle",
                "send write",
            ),
            Action::Watch => {
                ActionInfo::new("players:watch", text::PAGE_WATCH, "tv", "spectate game")
            }
        }
    }
}

impl PageView for PlayersPage {
    const PAGE: kchess_ui_nav::page::Page = kchess_ui_nav::page::Page::Players;

    type Action = Action;

    fn can_step(&self, direction: kchess_ui_nav::swipe::Direction, cx: &App) -> bool {
        let open = self.profile.is_some() || self.fide.is_some() || self.chesscom.is_some();
        if direction < 0 {
            open
        } else {
            !open && self.redo.is_some() && kchess_ui_app::network::online(cx)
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
            self.redo = self
                .fide
                .as_ref()
                .map(|player| PlayerTarget::Fide(player.id))
                .or_else(|| {
                    self.shown_name()
                        .map(|name| PlayerTarget::Online(self.site, name))
                });
            self.show_leaderboard(window, cx);
        } else if let Some(saved) = self.redo.take() {
            match saved {
                PlayerTarget::Fide(id) => self.show_fide(id, window, cx),
                PlayerTarget::Online(site, name) => {
                    self.choose_fide(false, window, cx);
                    self.choose_site(site, window, cx);
                    self.pick_name(name, window, cx);
                }
            }
        }
    }

    fn create(window: &mut Window, cx: &mut Context<Self>) -> Self {
        PlayersPage::new(window, cx)
    }

    fn unanswered(&self, cx: &App) -> Vec<LoadAgain<Self>> {
        let mut again: Vec<LoadAgain<Self>> = Vec::new();
        if self.site != GameSite::Lichess || self.fide.is_some() {
            return again;
        }
        if self.profile_loading.unanswered() && self.asks_for_the_same_name(cx) {
            again.push(|this, window, cx| this.lookup(None, window, cx));
        }
        if self.fide_loading.unanswered() && self.asks_for_the_same_name(cx) {
            again.push(|this, window, cx| {
                if let Some(id) = this.fide_asked {
                    this.show_fide(id, window, cx);
                }
            });
        }
        if self.profile.is_none() {
            if self.board_loading.unanswered() {
                again.push(|this, _, cx| this.load_board(cx));
            }
            return again;
        }
        if self.games_unanswered {
            again.push(|this, _, cx| this.load_activity(loading::ActivityLoad::Retry, cx));
        }
        if self.stats_loading.unanswered() {
            again.push(|this, _, cx| this.load_stats(cx));
        }
        again
    }

    fn shown(this: &Entity<Self>, _again: bool, _window: &mut Window, cx: &mut App) {
        this.read(cx).reads.shown();
    }

    fn hidden(this: &Entity<Self>, _window: &mut Window, cx: &mut App) {
        this.read(cx).reads.hidden();
    }

    fn search_fields(&self) -> Vec<Entity<InputState>> {
        vec![self.input.clone()]
    }

    fn actions(&self, cx: &App) -> Vec<Action> {
        let Some(username) = self.username() else {
            return Vec::new();
        };
        let accounts = kchess_ui_app::accounts::handle(cx).read(cx);
        let followed = accounts
            .all()
            .iter()
            .any(|account| account.username.eq_ignore_ascii_case(&username));
        let not_me = accounts
            .active(cx)
            .as_deref()
            .is_none_or(|me| !me.eq_ignore_ascii_case(&username));
        let mut actions = Vec::new();
        if !followed && !accounts.busy {
            actions.push(Action::Follow);
        }
        if !accounts.connected().is_empty() && not_me {
            actions.push(Action::Challenge);
            if !accounts.kid_mode(cx) {
                actions.push(Action::Message);
            }
        }
        if self.status.as_ref().is_some_and(|status| status.playing) {
            actions.push(Action::Watch);
        }
        actions
    }

    fn act(this: &Entity<Self>, action: Action, window: &mut Window, cx: &mut App) {
        this.update(cx, |page, cx| page.act(action, window, cx));
    }
}

pub fn open_player(username: &str, window: &mut Window, cx: &mut App) {
    let username = username.to_string();
    kchess_ui_nav::shell::show::<PlayersPage>(window, cx, move |players, window, cx| {
        players.show_player(&username, window, cx)
    });
}

pub fn open_fide_player(id: u64, window: &mut Window, cx: &mut App) {
    kchess_ui_nav::shell::show::<PlayersPage>(window, cx, move |players, window, cx| {
        players.show_fide(id, window, cx)
    });
}

#[cfg(test)]
mod tests;

fn board_choices() -> Vec<Choice> {
    std::iter::once(Choice::new(
        LeaderboardCategory::Top.as_str(),
        text::players::ALL_CATEGORIES,
    ))
    .chain(board_perfs().map(|perf| Choice::new(perf.key(), text::perf_named(perf))))
    .collect()
}
