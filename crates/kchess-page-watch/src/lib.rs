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
use kchess_ui::{dates, theme};
use kchess_ui_app::prefs::{ViewPreference, ViewPreferences};
use kchess_ui_app::{accounts, core, loading, prefs, settings, timer};
use kchess_ui_board::{board, engine_view, game, live_game, notation, position_engine, widgets};

use crate::loading::Epoch;
use kchess_contracts::ErrorKind;
use kchess_contracts::calls;
use kchess_contracts::check::{Bounded, LichessId, PresenceUsers};
use kchess_contracts::said::Said;
use kchess_contracts::types::{
    TvChannel, UserPresence, WatchPhase, WatchPlayer, WatchTarget, WatchTargetFields,
};
use kchess_games::watch::Feed;
use std::time::{Duration, Instant};

use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::{Disableable as _, Sizable as _, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use kchess_ui::direction::h_flex;
use shakmaty::Color;

use crate::core::{AppCore, ClientEvent, CoreEvent};
use crate::game::surface::{Faces, Steps};
use crate::live_game::LiveGameHandle;
use crate::theme::{Palette, radii};
use crate::widgets::Pressable as _;
use crate::widgets::{KeyboardFocus as _, Look};
use kchess_ui::icon;
use kchess_ui_data::event_rows::channel_icon;
use kchess_ui_nav::page::{
    ActionInfo, LoadAgain, Page, PageAction, PageCommand, PageTab, PageView, TabInfo,
};
use kchess_ui_nav::play_layout::{PAGE_BOTTOM, PAGE_TOP, PlayLayout, side_padding};

mod broadcast_engine;
mod broadcasts;
mod draw;
mod feed;
mod games;
mod lists;
mod live;
mod page;
mod players;
mod remote_image;

#[cfg(test)]
mod page_tests;

use broadcasts::Broadcasts;
use draw::live_badge;
use feed::{FeedStarted, Pending, Target};
use live::Live;
use players::{label, origin_of, player_label, player_of};

const HEADER: Pixels = px(48.);

pub use kchess_contracts::types::WatchTab as Tab;

impl PageTab<WatchPage> for Tab {
    const ALL: &'static [Tab] = Tab::ALL;
    const KEPT: fn(&ViewPreferences) -> Option<Tab> = |prefs| prefs.watch_tab;
    const KEEP: fn(Option<Tab>) -> ViewPreference = ViewPreference::WatchTab;

    fn info(self) -> TabInfo {
        let (label, title, icon, keywords) = match self {
            Tab::Tv => (
                text::watch::TV,
                text::watch::LICHESS_TV,
                "tv",
                "channels top rated",
            ),
            Tab::Friends => (
                text::PAGE_FRIENDS,
                text::watch::FOLLOWING_GAMES,
                "users",
                "friends players live",
            ),
            Tab::Streamers => (
                text::watch::STREAMERS,
                text::watch::STREAMERS,
                "video-person",
                "streaming live stream twitch youtube",
            ),
            Tab::Simuls => (
                text::watch::SIMULS,
                text::watch::SIMULS,
                "simul",
                "simul simultaneous exhibition host",
            ),
            Tab::Boards => (
                text::watch::BOARDS,
                text::watch::BOARDS_SIDE_BY_SIDE,
                "layout-grid",
                "multi board several games side by side",
            ),
            Tab::Broadcasts => (
                text::watch::BROADCASTS,
                text::watch::BROADCASTS,
                "radio",
                "over the board events rounds",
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

pub struct WatchPage {
    tab: Tab,
    channels: Vec<TvChannel>,
    target: Option<Target>,
    failure: Option<ErrorKind>,
    error: Option<Said>,
    reconnecting: Option<Said>,
    channels_error: Option<Said>,
    channels_unanswered: bool,
    channel_reads: Epoch,
    watching: Feed<CoreEvent>,
    watching_round: Feed<CoreEvent>,
    epoch: Epoch,
    feed_started: Option<FeedStarted>,
    live: Live,
    broadcasts: Broadcasts,
    games: games::Games,
    presence: std::collections::HashMap<String, UserPresence>,
    presence_error: Option<Said>,
    presence_polls: Epoch,
    live_panel: Entity<kchess_ui_nav::part::Part<WatchPage>>,
    live_list: Entity<kchess_ui_nav::part::Part<WatchPage>>,
    live_faces: [Entity<kchess_ui_nav::part::Part<WatchPage>>; 2],
    live_faces_shown: Faces<[Option<(String, bool)>; 2]>,
    live_clocks: Faces<[bool; 2]>,
    layout: PlayLayout,
    players_in_view: widgets::LongRows,
    shown: bool,
    focus: FocusHandle,
    wheel: crate::game::view::Wheel,
    _tick: Option<Task<()>>,
    _subscriptions: Vec<Subscription>,
}

impl Focusable for WatchPage {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

#[derive(Clone, PartialEq, Debug)]
pub enum Action {
    Live(live::Action),
    Channel(String, String),
}

impl PageAction for Action {
    fn info(&self) -> ActionInfo {
        match self {
            Action::Live(action) => {
                let (id, label, glyph, keywords) = match action {
                    live::Action::Flip => return ActionInfo::flip("watch:flip"),
                    live::Action::AllBoards => (
                        "all-boards",
                        text::watch::ALL_BOARDS,
                        "layout-grid",
                        "round broadcast",
                    ),
                    live::Action::Analyse => {
                        ("analyse", text::watch::ANALYSE, "microscope", "analysis")
                    }
                    live::Action::Stop => {
                        ("stop", text::watch::STOP_WATCHING, "square", "close end")
                    }
                };
                ActionInfo::new(format!("watch:{id}"), label, glyph, keywords)
            }
            Action::Channel(key, name) => ActionInfo::new(
                format!("watch:channel:{key}"),
                text::watch::watch_3(name),
                "tv",
                "tv channel",
            ),
        }
    }
}

impl Steps for WatchPage {
    fn steps(&self, _: &App) -> Option<(usize, usize)> {
        match self.tab {
            Tab::Broadcasts => self.broadcasts.steps(),
            Tab::Tv | Tab::Friends | Tab::Streamers | Tab::Simuls => self.live.steps(),
            Tab::Boards => None,
        }
    }

    fn step_to(&mut self, ply: usize, _: &mut Window, cx: &mut Context<Self>) {
        match self.tab {
            Tab::Broadcasts => {
                self.broadcasts.go_to(ply, cx);
                self.engine_changed(cx);
            }
            Tab::Tv | Tab::Friends | Tab::Streamers | Tab::Simuls => self.live.go_to(ply, cx),
            Tab::Boards => {}
        }
        cx.notify();
    }

    fn wheel(&mut self) -> &mut crate::game::view::Wheel {
        &mut self.wheel
    }
}

impl PageView for WatchPage {
    const PAGE: Page = Page::Watch;

    type Action = Action;

    fn create(window: &mut Window, cx: &mut Context<Self>) -> Self {
        WatchPage::new(window, cx)
    }

    fn shown(this: &Entity<Self>, again: bool, window: &mut Window, cx: &mut App) {
        if !again {
            this.update(cx, |watch, cx| watch.shown(window, cx));
        }
    }

    fn hidden(this: &Entity<Self>, _window: &mut Window, cx: &mut App) {
        this.update(cx, |watch, cx| watch.hidden(cx));
    }

    fn follow(&mut self, link: kchess_ui_nav::link::Link, _: &mut Window, cx: &mut Context<Self>) {
        match link {
            kchess_ui_nav::link::Link::WatchPlayer(name) => self.watch_player(&name, cx),
            kchess_ui_nav::link::Link::WatchGame(id) => self.watch_game(&id, cx),
            _ => {}
        }
    }

    fn unanswered(&self, cx: &App) -> Vec<LoadAgain<Self>> {
        let mut again: Vec<LoadAgain<Self>> = Vec::new();
        if self.tab == Tab::Broadcasts {
            again.extend(self.broadcasts.unanswered());
            return again;
        }
        if self.tab == Tab::Tv && self.channels.is_empty() && self.channels_unanswered {
            again.push(|this, _, cx| this.load_channels(cx));
        }
        if self.tab == Tab::Streamers && self.games.streamers_load.unanswered() {
            again.push(|this, _, cx| this.load_streamers(cx));
        }
        if self.tab == Tab::Simuls && self.games.simuls_load.unanswered() {
            again.push(|this, _, cx| this.load_simuls(cx));
        }
        if self.feed_unanswered() && !Self::playing_own_game(cx) {
            again.push(|this, _, cx| {
                if let Some(target) = this.target.clone() {
                    this.watch(target, cx);
                }
            });
        }
        if self.tab == Tab::Tv && self.games.more_load.unanswered() {
            again.push(|this, _, cx| {
                if let Some(channel) = this.games.more_channel.take() {
                    this.load_more_games(&channel, cx);
                }
            });
        }
        again
    }

    fn can_step(&self, direction: kchess_ui_nav::swipe::Direction, _cx: &App) -> bool {
        WatchPage::can_step(self, direction)
    }

    fn location(&self, _cx: &App) -> Option<SharedString> {
        Some(self.tab.info().label.into())
    }

    fn step(
        &mut self,
        direction: kchess_ui_nav::swipe::Direction,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        WatchPage::step(self, direction, window, cx);
    }

    fn search_fields(&self) -> Vec<Entity<gpui_kit::component::input::InputState>> {
        vec![self.broadcasts.query.clone()]
    }

    fn actions(&self, cx: &App) -> Vec<Action> {
        WatchPage::actions(self)
            .into_iter()
            .map(Action::Live)
            .chain(
                self.other_channels(cx)
                    .into_iter()
                    .map(|(key, name)| Action::Channel(key, name)),
            )
            .collect()
    }

    fn act(this: &Entity<Self>, action: Action, window: &mut Window, cx: &mut App) {
        match action {
            Action::Live(action) => this.update(cx, |watch, cx| watch.act(action, window, cx)),
            Action::Channel(key, _) => open_channel(key, window, cx),
        }
    }

    fn places(_: &App) -> Vec<PageCommand> {
        kchess_ui_nav::page::tab_places::<Self, Tab>("watch", WatchPage::choose_tab)
    }
}

pub fn open_channel(channel: String, window: &mut Window, cx: &mut App) {
    kchess_ui_nav::shell::show::<WatchPage>(window, cx, move |watch, window, cx| {
        watch.open_channel(channel, window, cx)
    });
}

pub fn watch_game(id: &str, window: &mut Window, cx: &mut App) {
    let id = id.to_string();
    kchess_ui_nav::shell::show::<WatchPage>(window, cx, move |watch, _, cx| {
        watch.watch_game(&id, cx)
    });
}

pub fn open_broadcast(link: crate::game::BroadcastLink, window: &mut Window, cx: &mut App) {
    kchess_ui_nav::shell::show::<WatchPage>(window, cx, move |watch, window, cx| {
        watch.open_broadcast(link, window, cx)
    });
}
