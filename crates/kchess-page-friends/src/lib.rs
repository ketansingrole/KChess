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
use kchess_ui::direction::LogicalEdges as _;
use kchess_ui::relabel::Placeholder as _;
use kchess_ui::space;
use kchess_ui::text;
use kchess_ui::theme::font;

use kchess_contracts::calls;
use kchess_contracts::check::{FriendList, PresenceUsers, Username};
use kchess_contracts::types::{
    Account, FollowedUser, FollowingProblem, FollowingReport, GameRecord, LichessUser,
    TimelineEntry, UserPresence,
};
use kchess_ui_app::loading::{Epoch, Loading};
use kchess_ui_app::log::ResultExt as _;
use kchess_ui_nav::link::{Link, follow};
use kchess_ui_nav::page::{ActionInfo, Page, PageAction, PageView};
use std::collections::BTreeMap;
use std::collections::{HashMap, HashSet};
use std::time::Duration;

use gpui_kit::base::TestSupportExt as _;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::checkbox::Checkbox;
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::menu::{DropdownMenu as _, PopupMenu, PopupMenuItem};
use gpui_kit::component::{Disableable as _, Sizable as _, WindowExt as _, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use kchess_ui::direction::h_flex;

use kchess_ui::icon;
use kchess_ui::theme::{Palette, radii};
use kchess_ui_app::accounts::{self, Accounts, AccountsHandle};
use kchess_ui_app::core::AppCore;
use kchess_ui_app::{network, timer};
use kchess_ui_board::widgets::Pressable as _;
use kchess_ui_board::widgets::{self, KeyboardFocus as _, Look};
use kchess_ui_data::activity;
use kchess_ui_data::player_search::{self, NameField};
use kchess_ui_nav::play_layout::{PAGE_BOTTOM, PAGE_TOP, side_padding};

mod import;
mod list;
use import::ImportDialog;

#[cfg(test)]
mod tests;

const PRESENCE_CHUNK: usize = 50;
const PROFILES_CHUNK: usize = 1000;
const PRESENCE_EVERY: Duration = Duration::from_secs(20);
const PROFILE_FRESH_MS: f64 = 3_600_000.;
const PROFILES_EVERY: Duration = Duration::from_secs(300);

const TIMELINE_FIRST: usize = 12;
const TIMELINE_MORE: usize = 20;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Action {
    Follow,
    Import,
    Sync,
}

fn sync_all(window: &mut Window, cx: &mut App) {
    accounts::handle(cx).update(cx, |accounts, cx| accounts.sync(None, window, cx));
}

#[cfg(any(test, feature = "test-support"))]
thread_local! {
    static PROFILE_READS: std::cell::RefCell<Vec<String>> = const { std::cell::RefCell::new(Vec::new()) };
    static READS_STARTED: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

#[cfg(any(test, feature = "test-support"))]
fn note(line: String) {
    PROFILE_READS.with_borrow_mut(|reads| reads.push(line));
}

pub struct FriendsPage {
    input: Entity<InputState>,
    names: player_search::NameMatches,
    profiles_answered: HashSet<String>,
    profiles: HashMap<String, LichessUser>,
    profiles_asked: Option<std::time::Instant>,
    status: HashMap<String, UserPresence>,
    presence_polls: Epoch,
    presence_awaited: usize,
    order: Option<Vec<String>>,
    loading: bool,
    profiles_work: Option<Task<()>>,
    profiles_everyone: bool,
    versus: BTreeMap<String, GameRecord>,
    versus_reads: Epoch,
    followed: usize,
    importer: Option<Entity<ImportDialog>>,
    timeline: Option<Vec<TimelineEntry>>,
    timeline_loading: Loading,
    timeline_shown: usize,
    focus: FocusHandle,
    rows: ListState,
    on_screen: bool,
    storage_shown: Option<accounts::StorageShown>,
    _poll: Option<Task<()>>,
    _subscriptions: Vec<Subscription>,
}

impl Focusable for FriendsPage {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

fn key(name: &str) -> String {
    name.to_lowercase()
}

fn rank(name: &str, status: &HashMap<String, UserPresence>) -> u8 {
    match status.get(&key(name)) {
        Some(presence) if presence.playing => 0,
        Some(presence) if presence.online => 1,
        _ => 2,
    }
}

fn ago(millis: f64) -> String {
    widgets::time_ago(millis, kchess_games::now_ms() as f64)
}

impl FriendsPage {
    pub(crate) fn new(window: &mut Window, cx: &mut Context<Self>) -> FriendsPage {
        kchess_ui_app::prefs::observe(cx, |prefs| prefs.players_recent.clone());
        let input = cx.new(|cx| {
            InputState::new(window, cx).placeholder_in_language(
                text::friends::LICHESS_USERNAME,
                window,
                cx,
            )
        });
        let accounts = accounts::handle(cx);
        let subscriptions = vec![
            player_search::follow_name_field(
                &input,
                |page: &mut Self| &mut page.names,
                true,
                window,
                cx,
                |this, field, window, cx| match field {
                    NameField::Entered(Some(name)) => this.pick(name, window, cx),
                    NameField::Entered(None) => {}
                    NameField::Changed => this.search_names(cx),
                },
            ),
            cx.observe(&accounts, |this, accounts, cx| {
                let count = accounts.read(cx).tracked().len();
                if count != this.followed {
                    this.followed = count;
                    this.load_profiles(text::friends::THE_PLAYERS_FOLLOWED_CHANGED.as_str(), cx);
                    this.refresh_status(cx);
                    this.load_timeline(cx);
                }
                this.load_versus(cx);
                cx.notify();
            }),
        ];
        FriendsPage {
            input,
            names: Default::default(),
            profiles_answered: HashSet::new(),
            profiles: HashMap::new(),
            profiles_asked: None,
            profiles_work: None,
            profiles_everyone: false,
            status: HashMap::new(),
            presence_polls: Epoch::default(),
            presence_awaited: 0,
            order: None,
            loading: false,
            versus: BTreeMap::new(),
            versus_reads: Epoch::default(),
            followed: 0,
            importer: None,
            timeline: None,
            timeline_loading: Loading::default(),
            timeline_shown: TIMELINE_FIRST,
            focus: cx.focus_handle(),
            rows: widgets::long_list_state(),
            on_screen: false,
            storage_shown: None,
            _poll: None,
            _subscriptions: subscriptions,
        }
    }

    #[cfg(any(test, feature = "test-support"))]
    pub fn online(&self, name: &str) -> bool {
        self.status
            .get(&key(name))
            .is_some_and(|presence| presence.online)
    }

    #[cfg(any(test, feature = "test-support"))]
    pub fn import_error(&self, cx: &App) -> Option<String> {
        self.importer.as_ref()?.read(cx).error()
    }

    #[cfg(any(test, feature = "test-support"))]
    pub fn record(&self, name: &str) -> Option<String> {
        let versus = self.versus.get(&key(name))?;
        Some(format!("{}W {}L {}D", versus.win, versus.loss, versus.draw))
    }

    fn friends(cx: &App) -> Vec<Account> {
        accounts::handle(cx).read(cx).tracked()
    }

    pub(crate) fn shown(&mut self, cx: &mut Context<Self>) {
        self.on_screen = true;
        self.order = None;
        accounts::handle(cx).update(cx, |accounts, cx| accounts.refresh(cx));
        self.load_profiles(text::friends::THE_PAGE_WAS_SHOWN.as_str(), cx);
        self.refresh_status(cx);
        self.load_versus(cx);
        self.load_timeline(cx);
        self._poll = Some(timer::every(PRESENCE_EVERY, cx, |this, cx| {
            this.refresh_status(cx);
            true
        }));
    }

    pub(crate) fn hidden(&mut self) {
        self._poll = None;
        self.on_screen = false;
        self.storage_shown = None;
        self.presence_polls.invalidate();
    }

    fn show_storage(&mut self, cx: &mut Context<Self>) {
        if self.on_screen && self.storage_shown.is_none() {
            self.storage_shown =
                Some(accounts::handle(cx).update(cx, |accounts, cx| accounts.show_storage(cx)));
        }
    }

    fn load_timeline(&mut self, cx: &mut Context<Self>) {
        if Self::friends(cx).is_empty() || !network::online(cx) {
            self.timeline_loading.stop();
            self.timeline = None;
            return;
        }
        let timeline = cx.global::<AppCore>().lookup(calls::Timeline {});
        self.timeline_loading.load(
            cx,
            "friends",
            |this: &mut Self| &mut this.timeline_loading,
            timeline,
            |this, answer, _| {
                if let Ok(entries) = answer {
                    this.timeline = Some(entries);
                }
            },
        );
    }

    fn load_versus(&mut self, cx: &mut Context<Self>) {
        let turn = self.versus_reads.start();
        let overview = cx
            .global::<AppCore>()
            .request(calls::GameLibraryOverview {});
        kchess_ui_app::loading::fetch(cx, "friends", overview, move |this, overview, _| {
            if this.versus_reads.is_current(turn) {
                this.versus = overview.versus;
            }
        });
    }

    fn load_profiles(
        &mut self,
        #[cfg_attr(not(any(test, feature = "test-support")), expect(unused_variables))]
        cause: &'static str,
        cx: &mut Context<Self>,
    ) {
        #[cfg(any(test, feature = "test-support"))]
        let read = {
            let read = text::friends::page_read(
                &cx.entity_id(),
                READS_STARTED.replace(READS_STARTED.get() + 1),
            );
            note(format!("{read}: {cause}"));
            read
        };
        let mut names: Vec<String> = Self::friends(cx)
            .into_iter()
            .map(|friend| friend.username)
            .collect();
        if names.is_empty() {
            return;
        }
        let everyone = self
            .profiles_asked
            .is_none_or(|asked| asked.elapsed() >= PROFILES_EVERY)
            || (self.loading && self.profiles_everyone);
        if everyone {
            self.profiles_answered.clear();
            self.profiles_asked = Some(std::time::Instant::now());
        }
        names.retain(|name| !self.profiles_answered.contains(&key(name)));
        if names.is_empty() {
            return self.show_storage(cx);
        }
        self.profiles_everyone = everyone;
        self.loading = true;
        cx.notify();
        let core = cx.global::<AppCore>().clone();
        self.profiles_work = Some(cx.spawn(async move |this, cx| {
            let mut fresh = HashSet::new();
            for name in &names {
                #[cfg(any(test, feature = "test-support"))]
                note(text::friends::asks_for_the_saved_profile_of(&read, name));
                if let Some(saved) = core
                    .request(calls::build(|| {
                        Ok(calls::CachedProfile {
                            username: Username::new(name.clone())?,
                        })
                    }))
                    .await
                    .warn_on_err()
                    && let Some(profile) = saved.profile
                {
                    let recent = saved.profile_fetched_at.is_some_and(|at| {
                        kchess_games::now_ms() as f64 - (at as f64) < PROFILE_FRESH_MS
                    });
                    if recent && !everyone {
                        fresh.insert(key(name));
                    }
                    this.update(cx, |this, cx| {
                        this.profiles.entry(key(name)).or_insert(profile);
                        cx.notify();
                    })
                    .ok();
                }
            }
            this.update(cx, |this, cx| this.show_storage(cx)).ok();
            let stale: Vec<String> = names
                .iter()
                .filter(|name| !fresh.contains(&key(name)))
                .cloned()
                .collect();
            for chunk in stale.chunks(PROFILES_CHUNK) {
                #[cfg(any(test, feature = "test-support"))]
                note(text::friends::asks_lichess_for(&read, format!("{chunk:?}")));
                if let Some(users) = core
                    .request(calls::build(|| {
                        Ok(calls::Profiles {
                            usernames: FriendList::new(chunk.to_vec())?,
                        })
                    }))
                    .await
                    .warn_on_err()
                {
                    this.update(cx, |this, cx| {
                        this.profiles_answered
                            .extend(chunk.iter().map(|name| key(name)));
                        for user in users.into_iter().filter(|user| !user.username.is_empty()) {
                            this.profiles.insert(key(&user.username), user);
                        }
                        cx.notify();
                    })
                    .ok();
                }
            }
            #[cfg(any(test, feature = "test-support"))]
            note(text::friends::ends(&read));
            this.update(cx, |this, cx| {
                this.loading = false;
                accounts::handle(cx).update(cx, |accounts, cx| accounts.refresh(cx));
                cx.notify();
            })
            .ok();
        }));
    }

    fn refresh_status(&mut self, cx: &mut Context<Self>) {
        let names: Vec<String> = Self::friends(cx)
            .into_iter()
            .map(|friend| friend.username)
            .collect();
        let core = cx.global::<AppCore>().clone();
        let turn = self.presence_polls.start();
        self.presence_awaited = names.chunks(PRESENCE_CHUNK).len();
        for chunk in names.chunks(PRESENCE_CHUNK) {
            let presence = core.request(calls::build(|| {
                Ok(calls::Presence {
                    usernames: PresenceUsers::new(chunk.to_vec())?,
                })
            }));
            kchess_ui_app::loading::fetch(cx, "friends", presence, move |this, report, cx| {
                if this.presence_polls.is_current(turn) {
                    this.presence_arrived(report.users, cx);
                }
            });
        }
    }

    pub(crate) fn presence_arrived(
        &mut self,
        users: impl IntoIterator<Item = (String, UserPresence)>,
        cx: &mut Context<Self>,
    ) {
        for (name, presence) in users {
            self.status.insert(key(&name), presence);
        }
        self.presence_awaited = self.presence_awaited.saturating_sub(1);
        if self.order.is_none() && self.presence_awaited == 0 {
            self.sort(cx);
        }
    }

    fn sort(&mut self, cx: &App) {
        let mut friends = Self::friends(cx);
        friends.sort_by_key(|friend| rank(&friend.username, &self.status));
        self.order = Some(friends.iter().map(|friend| key(&friend.username)).collect());
    }

    fn search_names(&mut self, cx: &mut Context<Self>) {
        let typed = self.input.read(cx).value().to_string();
        self.names
            .search(&typed, None, |page: &mut Self| &mut page.names, cx);
    }

    fn pick(&mut self, name: String, window: &mut Window, cx: &mut Context<Self>) {
        self.names.clear();
        self.input
            .update(cx, |input, cx| input.set_value(name, window, cx));
        self.follow(window, cx);
        cx.notify();
    }

    fn follow(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let name = self.input.read(cx).value().trim().to_string();
        if name.is_empty() || accounts::handle(cx).read(cx).busy {
            return;
        }
        let input = self.input.clone();
        let page = cx.entity().downgrade();
        accounts::handle(cx).update(cx, |accounts, cx| {
            accounts.follow(name, window, cx, move |added, window, cx| {
                if added {
                    input.update(cx, |input, cx| input.set_value("", window, cx));
                    page.update(cx, |page, cx| {
                        page.load_profiles(text::friends::A_FOLLOW_ENDED.as_str(), cx);
                        page.refresh_status(cx);
                    })
                    .ok();
                }
            })
        });
    }

    fn ask_remove(name: String, games: f64, stored: f64, window: &mut Window, cx: &mut App) {
        let account = accounts::handle(cx).read(cx).active(cx);
        let (count, size) = (text::Count::of(games), widgets::format_bytes(stored));
        let description = match account.as_ref() {
            Some(account) => {
                text::friends::remove_description_unfollow(&name, count, &size, account)
            }
            None => text::friends::remove_description(&name, count, &size),
        };
        widgets::confirm_danger(
            window,
            cx,
            text::friends::STOP_FOLLOWING_THIS_PLAYER,
            description,
            text::friends::REMOVE,
            move |window, cx| {
                let name = name.clone();
                accounts::handle(cx).update(cx, |accounts, cx| accounts.remove(name, window, cx));
            },
        );
    }

    fn ask_clear(name: String, games: f64, stored: f64, window: &mut Window, cx: &mut App) {
        let description = text::friends::deletes_s_stored_games_and_cached(
            &name,
            widgets::format_count(games),
            widgets::format_bytes(stored),
        );
        widgets::confirm_danger(
            window,
            cx,
            text::friends::CLEAR_THIS_PLAYERS_SYNCED_DATA,
            description,
            text::friends::CLEAR_DATA,
            move |window, cx| {
                let name = name.clone();
                accounts::handle(cx)
                    .update(cx, |accounts, cx| accounts.clear_data(name, window, cx));
            },
        );
    }

    pub(crate) fn act(&mut self, action: Action, window: &mut Window, cx: &mut Context<Self>) {
        if !self.actions(cx).contains(&action) {
            return;
        }
        match action {
            Action::Follow => self.follow(window, cx),
            Action::Import => self.open_import(window, cx),
            Action::Sync => sync_all(window, cx),
        }
    }

    fn open_import(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let dialog = cx.new(|cx| ImportDialog::new(window, cx));
        self.importer = Some(dialog.clone());
        widgets::open_dialog(window, cx, move |modal, _, _| {
            modal
                .title(text::friends::IMPORT_FOLLOWED_PLAYERS_FROM_LICHESS)
                .w(DialogSize::Medium)
                .child(dialog.clone())
        });
    }
}

impl FriendsPage {
    fn sorted_friends(&self, cx: &App) -> Vec<Account> {
        let mut friends = cx.global::<AccountsHandle>().0.read(cx).tracked();
        friends.sort_by_key(|friend| {
            let name = key(&friend.username);
            let at = self
                .order
                .as_ref()
                .and_then(|order| order.iter().position(|kept| *kept == name));
            (
                at.unwrap_or(usize::MAX),
                rank(&friend.username, &self.status),
            )
        });
        friends
    }
}

impl Render for FriendsPage {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let listed = std::rc::Rc::new(self.sorted_friends(cx));
        widgets::fit_long_list(&self.rows, listed.len());
        let page = cx.entity();
        div()
            .id("friends-page")
            .track_focus(&self.focus)
            .size_full()
            .child(
                list(self.rows.clone(), move |index, window, cx| {
                    page.update(cx, |page, cx| page.render_item(&listed, index, window, cx))
                })
                .size_full(),
            )
    }
}

impl PageAction for Action {
    fn info(&self) -> ActionInfo {
        match self {
            Action::Follow => ActionInfo::new(
                "following:follow",
                text::friends::FOLLOW_PLAYER,
                "plus",
                "friend add",
            ),
            Action::Import => ActionInfo::new(
                "following:import",
                text::friends::IMPORT_FROM_LICHESS,
                "download",
                "followed players",
            ),
            Action::Sync => ActionInfo::new(
                "following:sync",
                text::friends::SYNC_ALL,
                "refresh-cw",
                "games download",
            ),
        }
    }
}

impl PageView for FriendsPage {
    const PAGE: Page = Page::Friends;

    type Action = Action;

    fn create(window: &mut Window, cx: &mut Context<Self>) -> Self {
        FriendsPage::new(window, cx)
    }

    fn shown(this: &Entity<Self>, again: bool, _window: &mut Window, cx: &mut App) {
        if !again {
            this.update(cx, |friends, cx| friends.shown(cx));
        }
    }

    fn hidden(this: &Entity<Self>, _window: &mut Window, cx: &mut App) {
        this.update(cx, |friends, _| friends.hidden());
    }

    fn actions(&self, cx: &App) -> Vec<Action> {
        let accounts = accounts::handle(cx).read(cx);
        let mut actions = Vec::new();
        if !self.input.read(cx).value().trim().is_empty() && !accounts.busy {
            actions.push(Action::Follow);
        }
        if !accounts.connected().is_empty() {
            actions.push(Action::Import);
        }
        if !accounts.tracked().is_empty() && !accounts.syncing() {
            actions.push(Action::Sync);
        }
        actions
    }

    fn act(this: &Entity<Self>, action: Action, window: &mut Window, cx: &mut App) {
        this.update(cx, |page, cx| page.act(action, window, cx));
    }
}
