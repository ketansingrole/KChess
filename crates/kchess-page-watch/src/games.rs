use super::*;
use crate::board::{BoardState, ChessBoard, Previews};
use kchess_contracts::check::{GameId, GameIds, StreamUsers, TvChannelKey, Username};
use kchess_contracts::types::{
    ChatLine, FEATURED_CHANNEL, GameStatus, GamesUpdate, LiveGame, LiveStreamer, Named, Simul,
};
use kchess_domain::watch_chat::{self, WatchChat};
use kchess_ui::space;
use kchess_ui::text;
use kchess_ui::theme::font;
use kchess_ui::theme::font::TextRole as _;
use kchess_ui::theme::icon_size;
use kchess_ui_app::loading::Loading;
use kchess_ui_app::log::ResultExt as _;
use std::time::Instant;

const CHAT_TIMER: Duration = Duration::from_secs(1);
pub(super) const MOST_BOARDS: usize = 12;
const LICHESS_MOST_STREAMED_PLAYERS: usize = 300;
const BOARD_MIN_WIDTH: Pixels = px(220.);
const BOARD_GAP: Pixels = kchess_ui::space::CARD_GAP;

#[derive(Default)]
pub(crate) struct Games {
    pub(super) following: Vec<LiveGame>,
    following_feed: Feed<GamesUpdate>,
    following_turn: Epoch,
    pub(super) following_error: Option<Said>,
    pub(super) picked: Vec<String>,
    pub(super) boards: Vec<LiveGame>,
    boards_feed: Feed<GamesUpdate>,
    boards_turn: Epoch,
    pub(super) boards_error: Option<Said>,
    board_previews: Previews,
    pub(super) more: Vec<LiveGame>,
    pub(super) expanded: bool,
    pub(super) more_load: Loading,
    more_channel: Option<String>,
    more_previews: Previews,
    pub(super) streamers: Vec<LiveStreamer>,
    pub(super) streamers_load: Loading,
    pub(super) simuls: Vec<Simul>,
    pub(super) simuls_load: Loading,
    pub(super) chat: WatchChat<ChatLine>,
    chat_timer: Option<Task<()>>,
    chat_origin: Option<Instant>,
    player_lookup: Epoch,
}

#[allow(clippy::too_many_arguments)]
pub(super) fn game_card(
    board_id: ElementId,
    board: Entity<ChessBoard>,
    width: Pixels,
    top: AnyElement,
    bottom: AnyElement,
    status: AnyElement,
    open_label: SharedString,
    open: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    palette: &Palette,
) -> Div {
    v_flex()
        .gap(space::XS)
        .p(space::S)
        .w(width)
        .flex_none()
        .rounded(radii::BOX)
        .border_1()
        .border_color(palette.border)
        .bg(palette.elevated)
        .child(top)
        .child(
            div()
                .id(board_id)
                .test_support()
                .role(Role::Button)
                .keyboard_focus(palette.primary)
                .aria_label(open_label)
                .cursor_pointer()
                .on_click(open)
                .child(div().w_full().h(width - px(16.)).child(board)),
        )
        .child(bottom)
        .child(status)
}

fn preview_state(game: &LiveGame) -> Option<BoardState> {
    let fen = game.fen.as_deref()?;
    let variant = game.variant.played().unwrap_or_default();
    Some(BoardState::preview(
        fen,
        variant,
        Color::White,
        game.last_move.as_deref().filter(|uci| !uci.contains('@')),
    ))
}

fn pairing(game: &LiveGame) -> String {
    format!("{} – {}", label(&game.white), label(&game.black))
}

fn game_status(game: &LiveGame) -> String {
    if !game.finished {
        return text::watch::PLAYING_NOW.into();
    }
    match game.winner {
        Some(Color::White) => "1–0".into(),
        Some(Color::Black) => "0–1".into(),
        None if game
            .status
            .as_ref()
            .and_then(Named::known)
            .is_some_and(GameStatus::aborted) =>
        {
            text::watch::ABORTED.into()
        }
        None => "½–½".into(),
    }
}

impl WatchPage {
    pub(super) fn follow_players_games(&mut self, cx: &mut Context<Self>) {
        self.stop_following(cx);
        let names: Vec<String> = crate::accounts::handle(cx)
            .read(cx)
            .tracked()
            .into_iter()
            .map(|friend| friend.username)
            .take(LICHESS_MOST_STREAMED_PLAYERS)
            .collect();
        if names.is_empty() || Self::playing_own_game(cx) {
            return;
        }
        let turn = self.games.following_turn.start();
        self.games.following_feed.start();
        let asked = cx.global::<AppCore>().request(calls::build(|| {
            Ok(calls::WatchPlayersGames {
                usernames: StreamUsers::new(names)?,
            })
        }));
        cx.spawn(async move |this, cx| {
            let answer = asked.await;
            this.update(cx, |this, cx| {
                if !this.games.following_turn.is_current(turn) {
                    // gpui-lints: allow(dropped_failure) a superseded start's failure is nobody's
                    if let Ok(session) = answer {
                        stop_games(Some(session), cx);
                    }
                    return;
                }
                match answer {
                    Ok(session) => {
                        for update in this.games.following_feed.follow(session) {
                            this.take_following(update);
                        }
                    }
                    Err(cause) => {
                        this.games.following_feed.stop();
                        this.games.following_error =
                            Some(kchess_ui_app::loading::failed("watch", &cause))
                    }
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    pub(super) fn stop_following(&mut self, cx: &mut Context<Self>) {
        self.games.following_turn.invalidate();
        stop_games(self.games.following_feed.stop(), cx);
        self.games.following.clear();
        self.games.following_error = None;
    }

    pub(super) fn receive_games(&mut self, update: GamesUpdate, cx: &mut Context<Self>) {
        let session = update.session;
        let (following, boards) = kchess_games::watch::deliver(
            &mut self.games.following_feed,
            &mut self.games.boards_feed,
            session,
            update,
        );
        if following.is_none() && boards.is_none() {
            return;
        }
        if let Some(update) = following {
            self.take_following(update);
        }
        if let Some(update) = boards {
            self.take_boards(update, cx);
        }
        cx.notify();
    }

    fn take_following(&mut self, update: GamesUpdate) {
        self.games.following = update.games;
        if update.ended == Some(true) {
            self.games.following_feed.stop();
            self.games.following_error = Some(
                update
                    .error
                    .unwrap_or_else(|| text::watch::THE_LIST_STOPPED_UPDATING.into()),
            );
        }
    }

    fn take_boards(&mut self, update: GamesUpdate, cx: &mut Context<Self>) {
        let picked = &self.games.picked;
        self.games.boards = update
            .games
            .into_iter()
            .filter(|game| picked.contains(&game.id))
            .collect();
        for game in &self.games.boards {
            if let Some(state) = preview_state(game) {
                self.games.board_previews.show(game.id.clone(), state, cx);
            }
        }
        if update.ended == Some(true) {
            self.games.boards_feed.stop();
            self.games.boards_error = Some(
                update
                    .error
                    .unwrap_or_else(|| text::watch::THE_BOARDS_STOPPED_UPDATING.into()),
            );
        }
    }

    pub(super) fn on_boards(&self, id: &str) -> bool {
        self.games.picked.iter().any(|picked| picked == id)
    }

    pub(super) fn boards_full(&self) -> bool {
        self.games.picked.len() >= MOST_BOARDS
    }

    pub(super) fn add_board(&mut self, id: String, cx: &mut Context<Self>) {
        if self.on_boards(&id) || self.boards_full() {
            return;
        }
        self.games.picked.push(id.clone());
        match self.games.boards_feed.session() {
            Some(session) => self.add_to_boards(session, vec![id], cx),
            None if !self.games.boards_feed.starting() => self.start_boards(cx),
            None => {}
        }
        cx.notify();
    }

    pub(super) fn remove_board(&mut self, id: &str, cx: &mut Context<Self>) {
        if !self.on_boards(id) {
            return;
        }
        self.games.picked.retain(|picked| picked != id);
        self.games.boards.retain(|game| game.id != id);
        self.games.board_previews.remove(&id.to_string());
        if self.games.picked.is_empty() {
            self.stop_boards(cx);
            self.games.boards_error = None;
        } else {
            self.start_boards(cx);
        }
        cx.notify();
    }

    pub(super) fn start_boards(&mut self, cx: &mut Context<Self>) {
        self.stop_boards(cx);
        if self.games.picked.is_empty() || Self::playing_own_game(cx) {
            return;
        }
        self.games.boards_error = None;
        let ids = self.games.picked.clone();
        let turn = self.games.boards_turn.start();
        self.games.boards_feed.start();
        let asked = cx.global::<AppCore>().request(calls::build(|| {
            Ok(calls::WatchGames {
                ids: GameIds::new(ids.clone())?,
            })
        }));
        cx.spawn(async move |this, cx| {
            let answer = asked.await;
            this.update(cx, |this, cx| {
                if !this.games.boards_turn.is_current(turn) {
                    // gpui-lints: allow(dropped_failure) a superseded start's failure is nobody's
                    if let Ok(session) = answer {
                        stop_games(Some(session), cx);
                    }
                    return;
                }
                match answer {
                    Ok(session) => {
                        for update in this.games.boards_feed.follow(session) {
                            this.take_boards(update, cx);
                        }
                        let picked_while_starting: Vec<String> = this
                            .games
                            .picked
                            .iter()
                            .filter(|id| !ids.contains(id))
                            .cloned()
                            .collect();
                        if !picked_while_starting.is_empty() {
                            this.add_to_boards(session, picked_while_starting, cx);
                        }
                    }
                    Err(cause) => {
                        this.games.boards_feed.stop();
                        this.games.boards_error =
                            Some(kchess_ui_app::loading::failed("watch", &cause))
                    }
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    fn add_to_boards(&mut self, session: u64, ids: Vec<String>, cx: &mut Context<Self>) {
        let turn = self.games.boards_turn.current();
        let added = cx.global::<AppCore>().request(calls::build(|| {
            Ok(calls::AddWatchedGames {
                session: Bounded::new(session)?,
                ids: GameIds::new(ids)?,
            })
        }));
        cx.spawn(async move |this, cx| {
            let answer = added.await;
            this.update(cx, |this, cx| {
                if !this.games.boards_turn.is_current(turn) {
                    return;
                }
                if let Err(cause) = answer {
                    this.games.boards_error = Some(kchess_ui_app::loading::failed("watch", &cause));
                    cx.notify();
                }
            })
            .ok();
        })
        .detach();
    }

    pub(super) fn stop_boards(&mut self, cx: &mut Context<Self>) {
        self.games.boards_turn.invalidate();
        stop_games(self.games.boards_feed.stop(), cx);
    }

    fn more_games_shown_or_on_their_way(&self, channel: &str) -> bool {
        self.games.more_channel.as_deref() == Some(channel)
            && (!self.games.more.is_empty() || self.games.more_load.busy())
    }

    pub(super) fn load_more_games(&mut self, channel: &str, cx: &mut Context<Self>) {
        if self.more_games_shown_or_on_their_way(channel) {
            return;
        }
        self.games.more.clear();
        self.games.more_previews.clear();
        self.games.more_channel = Some(channel.to_string());
        if channel == FEATURED_CHANNEL {
            self.games.more_load.stop();
            return;
        }
        let request = cx.global::<AppCore>().lookup(calls::build(|| {
            Ok(calls::TvChannelGames {
                channel: TvChannelKey::new(channel.to_string())?,
            })
        }));
        self.games.more_load.load(
            cx,
            "watch",
            |page| &mut page.games.more_load,
            request,
            |page, answer, cx| {
                page.games.more = answer.unwrap_or_default();
                for game in &page.games.more {
                    if let Some(state) = preview_state(game) {
                        page.games.more_previews.show(game.id.clone(), state, cx);
                    }
                }
            },
        );
    }

    pub(super) fn load_streamers(&mut self, cx: &mut Context<Self>) {
        let request = cx.global::<AppCore>().lookup(calls::LiveStreamers {});
        self.games.streamers_load.load(
            cx,
            "watch",
            |page| &mut page.games.streamers_load,
            request,
            |page, answer, _| page.games.streamers = answer.unwrap_or_default(),
        );
    }

    pub(super) fn load_simuls(&mut self, cx: &mut Context<Self>) {
        let request = cx.global::<AppCore>().lookup(calls::CurrentSimuls {});
        self.games.simuls_load.load(
            cx,
            "watch",
            |page| &mut page.games.simuls_load,
            request,
            |page, answer, _| page.games.simuls = answer.unwrap_or_default(),
        );
    }

    fn watch_from_list(&mut self, id: &str, cx: &mut Context<Self>) {
        self.stop(cx);
        self.error = None;
        self.watch(Target::Game(id.to_string()), cx);
    }

    pub(crate) fn watch_player(&mut self, name: &str, cx: &mut Context<Self>) {
        if !matches!(self.tab, Tab::Streamers | Tab::Simuls | Tab::Friends) {
            self.tab = Tab::Friends;
            crate::prefs::set(cx, ViewPreference::WatchTab(Some(Tab::Friends)));
            self.refresh_presence(cx);
            self.follow_players_games(cx);
        }
        self.stop(cx);
        self.error = None;
        let turn = self.games.player_lookup.start();
        let name = name.to_string();
        let found = cx.global::<AppCore>().lookup(calls::build(|| {
            Ok(calls::CurrentGame {
                username: Username::new(name.clone())?,
            })
        }));
        let task = cx.spawn(async move |this, cx| {
            let answer = found.await;
            this.update(cx, |this, cx| {
                if !this.games.player_lookup.is_current(turn) {
                    return;
                }
                match answer {
                    Ok(game) if game.ongoing => this.watch(Target::Game(game.game_id), cx),
                    Ok(_) => this.error = Some(text::watch::said::is_not_playing_now(&name)),
                    Err(cause) => {
                        this.error = Some(kchess_ui_app::loading::failed("watch", &cause))
                    }
                }
                cx.notify();
            })
            .ok();
        });
        self.games.player_lookup.hold(task);
    }

    pub(super) fn forget_player_lookup(&mut self) {
        self.games.player_lookup.invalidate();
    }

    pub(super) fn read_chat(&mut self, cx: &mut Context<Self>) {
        let Some(frame) = self.live.game.frame() else {
            return;
        };
        let (id, finished) = (frame.game_id.clone(), frame.finished);
        let now = self.chat_now(cx);
        let Some(read) = self.games.chat.frame(&id, finished, now) else {
            return;
        };
        self.request_chat(read, cx);
        self.games.chat_timer = Some(kchess_ui_app::timer::every(CHAT_TIMER, cx, |this, cx| {
            let now = this.chat_now(cx);
            if let Some(read) = this.games.chat.tick(now) {
                this.request_chat(read, cx);
            }
            this.games.chat.next_due().is_some()
        }));
    }

    fn chat_now(&mut self, cx: &mut Context<Self>) -> f64 {
        let now = cx.background_executor().now();
        let origin = *self.games.chat_origin.get_or_insert(now);
        now.saturating_duration_since(origin).as_secs_f64()
    }

    fn request_chat(&mut self, read: watch_chat::Read, cx: &mut Context<Self>) {
        let answer = cx.global::<AppCore>().request(calls::build(|| {
            Ok(calls::GameChat {
                id: GameId::new(read.game.clone())?,
            })
        }));
        cx.spawn(async move |this, cx| {
            let lines = answer.await.warn_on_err();
            this.update(cx, |this, cx| {
                if this.games.chat.settle(&read, lines) {
                    cx.notify();
                }
            })
            .ok();
        })
        .detach();
    }

    pub(super) fn clear_chat(&mut self) {
        self.games.chat.clear();
        self.games.chat_timer = None;
    }

    pub(super) fn chat_section(&self, palette: &Palette) -> Option<AnyElement> {
        let lines = self.games.chat.lines();
        if lines.is_empty() {
            return None;
        }
        let rows = lines
            .iter()
            .map(|line| widgets::ChatRow {
                user: line.user.clone().into(),
                text: line.text.clone().into(),
                muted: false,
            })
            .collect();
        Some(
            v_flex()
                .gap(space::XS)
                .child(widgets::heading(text::watch::CHAT, palette))
                .child(widgets::chat_log("watch-chat", rows, px(96.), palette).test_support())
                .into_any_element(),
        )
    }

    fn board_button(&self, id: ElementId, game: &str, cx: &mut Context<Self>) -> Button {
        let on = self.on_boards(game);
        let game = game.to_string();
        Button::new(id)
            .small()
            .size(kchess_ui::widgets::ICON_TARGET)
            .ghost()
            .icon(icon("layout-grid"))
            .accessibility_label(if on {
                text::watch::ON_THE_BOARDS
            } else {
                text::watch::ADD_TO_BOARDS
            })
            .tooltip(if on {
                text::watch::ON_THE_BOARDS
            } else {
                text::watch::ADD_TO_BOARDS
            })
            .disabled(on || self.boards_full() || Self::playing_own_game(cx))
            .on_click(cx.listener(move |this, _, _, cx| this.add_board(game.clone(), cx)))
    }

    pub(super) fn following_rows(
        &self,
        playing: Vec<(String, Option<String>)>,
        cx: &mut Context<Self>,
        palette: &Palette,
    ) -> Vec<AnyElement> {
        let disabled = Self::playing_own_game(cx);
        let mut rows = Vec::new();
        let names = crate::accounts::handle(cx).read(cx).tracked();
        let as_followed = |player: &WatchPlayer| {
            names
                .iter()
                .find(|friend| friend.username.eq_ignore_ascii_case(&player.name))
                .map_or_else(|| player.name.clone(), |friend| friend.username.clone())
        };
        for (index, game) in self.games.following.iter().enumerate() {
            let id = game.id.clone();
            rows.push(
                h_flex()
                    .id(("watch-following-game", index))
                    .test_support()
                    .gap(space::S)
                    .p(space::S)
                    .child(
                        icon("swords")
                            .size(icon_size::MEDIUM)
                            .text_color(palette.text_muted),
                    )
                    .child(
                        v_flex()
                            .flex_1()
                            .min_w_0()
                            .text_label()
                            .child(div().truncate().child(as_followed(&game.white)))
                            .child(div().truncate().child(as_followed(&game.black))),
                    )
                    .child(self.board_button(("watch-following-board", index).into(), &id, cx))
                    .child(
                        Button::new(("watch-following-watch", index))
                            .small()
                            .primary()
                            .label(text::PAGE_WATCH)
                            .disabled(disabled)
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.watch(Target::Game(id.clone()), cx)
                            })),
                    )
                    .into_any_element(),
            );
        }
        let in_listed_game = |name: &str| {
            self.games.following.iter().any(|game| {
                game.white.name.eq_ignore_ascii_case(name)
                    || game.black.name.eq_ignore_ascii_case(name)
            })
        };
        for (index, (name, game)) in playing
            .into_iter()
            .filter(|(name, _)| !in_listed_game(name))
            .enumerate()
        {
            let watched = name.clone();
            rows.push(
                h_flex()
                    .gap(space::S)
                    .p(space::S)
                    .child(
                        icon("swords")
                            .size(icon_size::MEDIUM)
                            .text_color(palette.text_muted),
                    )
                    .child(
                        v_flex()
                            .flex_1()
                            .min_w_0()
                            .child(
                                kchess_ui_data::player_search::player_link(
                                    ("watch-friend", index),
                                    name,
                                    palette.primary,
                                )
                                .text_label(),
                            )
                            .child(widgets::caption(text::watch::PLAYING_NOW, palette)),
                    )
                    .children(game.map(|game| {
                        self.board_button(("watch-friend-board", index).into(), &game, cx)
                    }))
                    .child(
                        Button::new(("watch-friend-game", index))
                            .small()
                            .primary()
                            .label(text::PAGE_WATCH)
                            .disabled(disabled)
                            .on_click(
                                cx.listener(move |this, _, _, cx| this.watch_player(&watched, cx)),
                            ),
                    )
                    .into_any_element(),
            );
        }
        rows
    }

    #[allow(clippy::too_many_arguments)]
    fn watch_list(
        &self,
        heading: &'static str,
        refresh: (&'static str, &'static str),
        on_refresh: fn(&mut Self, &mut Context<Self>),
        load: &Loading,
        empty: (&'static str, &'static str),
        rows: Vec<WatchRow>,
        cx: &mut Context<Self>,
        palette: &Palette,
    ) -> Div {
        let disabled = Self::playing_own_game(cx);
        let header = h_flex()
            .justify_between()
            .px(space::S)
            .child(widgets::heading(heading, palette))
            .child(
                Button::new(refresh.0)
                    .ghost()
                    .small()
                    .size(kchess_ui::widgets::ICON_TARGET)
                    .icon(icon("refresh-cw"))
                    .accessibility_label(refresh.1)
                    .on_click(cx.listener(move |this, _, _, cx| on_refresh(this, cx))),
            );
        let none = rows.is_empty() && !load.busy() && load.error().is_none();
        super::lists::list_card(palette)
            .child(header)
            .children(load.error().map(|error| {
                div()
                    .px(space::S)
                    .text_size(font::SMALL)
                    .text_color(palette.error)
                    .child(error)
            }))
            .when(none, |card| {
                card.child(
                    div()
                        .id(empty.0)
                        .test_support()
                        .px(space::S)
                        .child(widgets::hint(empty.1, palette)),
                )
            })
            .child(
                v_flex()
                    .id(SharedString::from(format!("{}-list", rows_id(refresh.0))))
                    .gap(space::XXS)
                    .overflow_y_scroll()
                    .children(rows.into_iter().enumerate().map(|(index, row)| {
                        let WatchRow {
                            id,
                            shown,
                            line,
                            watch,
                        } = row;
                        let enabled = !disabled && watch.is_some();
                        h_flex()
                            .id((id, index))
                            .test_support()
                            .when(watch.is_some(), |row| {
                                row.role(Role::Button)
                                    .keyboard_focus(palette.primary)
                                    .aria_label(text::watch::watch(&shown))
                            })
                            .when(watch.is_none(), |row| {
                                row.aria_label(match &line {
                                    Some(line) => format!("{shown}, {line}"),
                                    None => shown.clone(),
                                })
                            })
                            .gap(space::M)
                            .p(space::S)
                            .rounded(radii::BOX)
                            .when(disabled && watch.is_some(), |row| {
                                row.opacity(kchess_ui::theme::fade::DISABLED)
                            })
                            .when_some(watch.filter(|_| enabled), |row, watch| {
                                row.cursor_pointer()
                                    .pressable(palette)
                                    .on_click(cx.listener(move |this, _, _, cx| match &watch {
                                        Watch::Player(name) => this.watch_player(name, cx),
                                        Watch::Game(id) => this.watch_from_list(id, cx),
                                    }))
                            })
                            .child(
                                v_flex()
                                    .min_w_0()
                                    .child(div().text_label().truncate().child(shown))
                                    .children(line.map(|line| {
                                        div()
                                            .text_size(font::SMALL)
                                            .text_color(palette.text_muted)
                                            .truncate()
                                            .child(line)
                                    })),
                            )
                    })),
            )
    }

    pub(super) fn streamers_list(&self, cx: &mut Context<Self>, palette: &Palette) -> Div {
        let rows = self
            .games
            .streamers
            .iter()
            .map(|streamer| WatchRow {
                id: "watch-streamer",
                shown: player_label(streamer.title.as_deref(), &streamer.name, None),
                line: streamer
                    .status
                    .clone()
                    .or_else(|| streamer.headline.clone()),
                watch: Some(Watch::Player(streamer.name.clone())),
            })
            .collect();
        self.watch_list(
            text::watch::STREAMING_NOW.as_str(),
            (
                "watch-streamers-refresh",
                text::watch::REFRESH_STREAMERS.as_str(),
            ),
            Self::load_streamers,
            &self.games.streamers_load,
            (
                "watch-streamers-none",
                text::watch::NOBODY_IS_STREAMING_RIGHT_NOW.as_str(),
            ),
            rows,
            cx,
            palette,
        )
    }

    pub(super) fn simuls_list(&self, cx: &mut Context<Self>, palette: &Palette) -> Div {
        let rows = self
            .games
            .simuls
            .iter()
            .map(|simul| WatchRow {
                id: "watch-simul",
                shown: simul.name.clone(),
                line: Some(simul_line(simul)),
                watch: simul.running.then(|| match &simul.host_game {
                    Some(game) => Watch::Game(game.clone()),
                    None => Watch::Player(simul.host.clone()),
                }),
            })
            .collect();
        self.watch_list(
            text::watch::SIMULS.as_str(),
            ("watch-simuls-refresh", text::watch::REFRESH_SIMULS.as_str()),
            Self::load_simuls,
            &self.games.simuls_load,
            (
                "watch-simuls-none",
                text::watch::NO_SIMULS_RIGHT_NOW.as_str(),
            ),
            rows,
            cx,
            palette,
        )
    }

    pub(super) fn more_games(
        &mut self,
        cx: &mut Context<Self>,
        palette: &Palette,
    ) -> Option<AnyElement> {
        if self.tab != Tab::Tv || self.live.game.frame().is_none() {
            return None;
        }
        if let Some(error) = self.games.more_load.error() {
            let channel = self.games.more_channel.clone().unwrap_or_default();
            return Some(
                widgets::retry_line(
                    "watch-more-retry",
                    error,
                    palette.error,
                    cx.listener(move |this, _: &ClickEvent, _, cx| {
                        this.games.more_channel = None;
                        this.load_more_games(&channel, cx);
                    }),
                )
                .id("watch-more-error")
                .test_support()
                .into_any_element(),
            );
        }
        if self.games.more.is_empty() {
            return None;
        }
        let disabled = Self::playing_own_game(cx);
        let games = self.games.more.clone();
        let cells: Vec<AnyElement> = games
            .iter()
            .enumerate()
            .map(|(index, game)| {
                let board = self.games.more_previews.board(
                    game.id.clone(),
                    || {
                        preview_state(game).unwrap_or_else(|| {
                            BoardState::preview(
                                kchess_domain::rules::INITIAL_FEN,
                                Default::default(),
                                Color::White,
                                None,
                            )
                        })
                    },
                    cx,
                );
                let id = game.id.clone();
                let name = |player: &WatchPlayer| {
                    div()
                        .text_size(font::SMALL)
                        .truncate()
                        .child(label(player))
                        .into_any_element()
                };
                game_card(
                    ("watch-more-board", index).into(),
                    board,
                    px(190.),
                    name(&game.black),
                    name(&game.white),
                    h_flex()
                        .justify_between()
                        .items_center()
                        .child(widgets::caption(game_status(game), palette))
                        .child(self.board_button(("watch-more-add", index).into(), &game.id, cx))
                        .into_any_element(),
                    text::watch::watch_2(pairing(game)).into(),
                    cx.listener(move |this, _, _, cx| {
                        if !disabled {
                            this.watch(Target::Game(id.clone()), cx)
                        }
                    }),
                    palette,
                )
                .into_any_element()
            })
            .collect();
        Some(
            h_flex()
                .flex_wrap()
                .gap(space::M)
                .children(cells)
                .into_any_element(),
        )
    }

    fn picked_board(
        &mut self,
        index: usize,
        id: &String,
        cell_width: Pixels,
        palette: &Palette,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let game = self
            .games
            .boards
            .iter()
            .find(|game| game.id == *id)
            .cloned();
        let board = self.games.board_previews.board(
            id.clone(),
            || {
                game.as_ref().and_then(preview_state).unwrap_or_else(|| {
                    BoardState::preview(
                        kchess_domain::rules::INITIAL_FEN,
                        Default::default(),
                        Color::White,
                        None,
                    )
                })
            },
            cx,
        );
        let name = |side: Color| {
            div()
                .text_size(font::SMALL)
                .truncate()
                .child(game.as_ref().map_or_else(String::new, |game| {
                    label(player_of(&game.white, &game.black, side))
                }))
                .into_any_element()
        };
        let status = game
            .as_ref()
            .map_or_else(|| text::watch::CONNECTING.into(), game_status);
        let open = id.clone();
        let removed = id.clone();
        game_card(
            ("watch-board", index).into(),
            board,
            cell_width,
            name(Color::Black),
            name(Color::White),
            h_flex()
                .justify_between()
                .items_center()
                .child(
                    div()
                        .id(("watch-board-status", index))
                        .test_support()
                        .text_size(font::SMALL)
                        .text_color(palette.text_muted)
                        .child(status),
                )
                .child(
                    Button::new(("watch-board-remove", index))
                        .small()
                        .size(kchess_ui::widgets::ICON_TARGET)
                        .ghost()
                        .icon(icon("x"))
                        .accessibility_label(text::watch::REMOVE_BOARD)
                        .on_click(
                            cx.listener(move |this, _, _, cx| this.remove_board(&removed, cx)),
                        ),
                )
                .into_any_element(),
            game.as_ref()
                .map_or_else(
                    || text::watch::WATCH_GAME.into(),
                    |game| text::watch::watch_2(pairing(game)),
                )
                .into(),
            cx.listener(move |this, _, _, cx| this.watch_game(&open, cx)),
            palette,
        )
        .into_any_element()
    }

    pub(super) fn boards_body(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
        palette: &Palette,
    ) -> AnyElement {
        let mut body = v_flex().gap(space::M);
        if let Some(error) = self.games.boards_error.as_ref().map(text::said) {
            body = body.child(
                widgets::retry_line(
                    "watch-boards-retry",
                    error,
                    palette.error,
                    cx.listener(|this, _: &ClickEvent, _, cx| this.start_boards(cx)),
                )
                .id("watch-boards-error")
                .test_support(),
            );
        }
        if self.games.picked.is_empty() {
            return body
                .child(widgets::card(palette).child(widgets::empty_state(
                    icon("layout-grid"),
                    text::watch::ADD_GAMES_FROM_FOLLOWING_OR_TV,
                    text::watch::EACH_BOARD_FOLLOWS_ITS_GAME_LIVE,
                    palette,
                )))
                .into_any_element();
        }
        let width = self.layout.width(window) - side_padding(window) * 2.;
        let (count, cell_width) = widgets::columns(width, BOARD_MIN_WIDTH, BOARD_GAP);
        let picked = self.games.picked.clone();
        let cells: Vec<AnyElement> = picked
            .iter()
            .enumerate()
            .map(|(index, id)| self.picked_board(index, id, cell_width, palette, cx))
            .collect();
        let mut cells = cells.into_iter().peekable();
        let mut rows = Vec::new();
        while cells.peek().is_some() {
            rows.push(h_flex().gap(BOARD_GAP).children(cells.by_ref().take(count)));
        }
        body.children(rows).into_any_element()
    }
}

pub(crate) fn stop_games(session: Option<u64>, cx: &mut App) {
    let Some(session) = session else {
        return;
    };
    let stopping = cx.global::<AppCore>().request(calls::build(|| {
        Ok(calls::StopGames {
            session: Bounded::new(session)?,
        })
    }));
    cx.background_spawn(async move {
        if let Err(cause) = stopping.await {
            crate::log::write(
                kchess_contracts::Level::Warn,
                "watch",
                &format!("stopping games failed: {}", cause.message),
            );
        }
    })
    .detach();
}

enum Watch {
    Player(String),
    Game(String),
}

struct WatchRow {
    id: &'static str,
    shown: String,
    line: Option<String>,
    watch: Option<Watch>,
}

fn rows_id(refresh: &'static str) -> &'static str {
    refresh.strip_suffix("-refresh").unwrap_or(refresh)
}

fn simul_line(simul: &Simul) -> String {
    let mut parts = Vec::new();
    if let Some(rating) = simul.host_rating {
        parts.push(rating.to_string());
    }
    if !simul.variants.is_empty() {
        parts.push(simul.variants.join(", "));
    }
    if simul.running {
        parts.push(match simul.pairings {
            1 => text::watch::N1_GAME.to_string(),
            games => text::watch::games(games),
        });
    } else {
        parts.push(match simul.applicants {
            1 => text::watch::N1_WAITING.to_string(),
            waiting => text::watch::waiting(waiting),
        });
        if let Some(at) = simul.starts_at {
            parts.push(text::watch::starts_2(crate::dates::local_format(
                at as f64,
                kchess_ui::locale::Form::DayTime,
            )));
        }
    }
    parts.join(" · ")
}
