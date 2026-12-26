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
use kchess_ui::relabel::Placeholder as _;

use kchess_ui::text;
use kchess_ui::{dates, theme};
use kchess_ui_app::{accounts, core, loading, log};
use kchess_ui_board::{board, game, notation};
use kchess_ui_nav::play_layout;

use crate::loading::Epoch;
use futures::FutureExt as _;
use futures::future::LocalBoxFuture;
use kchess_contracts::calls;
use kchess_contracts::check::{DatabaseId, Fen, GameDbGameId, GameId};
use kchess_contracts::types::{
    ExplorerGame, LookupMove, LookupOptions, LookupOptionsFields, PositionLookup,
    PositionLookupKind, Speed, TablebaseCategory,
};
use kchess_ui_app::log::ResultExt as _;
use std::time::{Duration, Instant};

use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::select::{Select, SelectEvent, SelectState};
use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::component::{Disableable as _, Selectable as _, Sizable as _, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use kchess_contracts::{CoreError, ErrorKind, Level};
use kchess_ui::direction::h_flex;
use shakmaty::Color;

use crate::board::{BoardState, ChessBoard};
use crate::core::AppCore;
use crate::game::STANDARD_FEN;
use crate::game::played::GameOrigin;
use crate::play_layout::Measured;
use crate::theme::{Palette, radii};
use crate::widgets::Pressable as _;
use kchess_domain::misc::constants::EXPLORER_RATINGS;
use kchess_domain::variant::Variant;
use kchess_ui::icon;
use kchess_ui_board::analysis::{Open, Opening};
use kchess_ui_board::live_game::Refused;
use kchess_ui_board::widgets::{self, Choice, KeyboardFocus as _, Pill};
use kchess_ui_data::game_db::{self, GameDbHandle};
use kchess_ui_nav::link::Link;

mod draw;
mod prefs;

pub use draw::result_bar;
use draw::*;
use prefs::*;

const FOLLOW_DELAY: Duration = Duration::from_millis(350);
const TILE_MIN: Pixels = px(120.);
const TILE_GAP: Pixels = px(10.);

const KINDS: [PositionLookupKind; 5] = [
    PositionLookupKind::Opening,
    PositionLookupKind::Masters,
    PositionLookupKind::Player,
    PositionLookupKind::Database,
    PositionLookupKind::Tablebase,
];

const MIN_ELOS: [u32; 5] = [0, 2000, 2200, 2400, 2600];

fn kind_label(kind: PositionLookupKind) -> &'static str {
    match kind {
        PositionLookupKind::Opening => text::NAV_LICHESS.as_str(),
        PositionLookupKind::Masters => text::explorer::MASTERS.as_str(),
        PositionLookupKind::Player => text::explorer::PLAYER.as_str(),
        PositionLookupKind::Tablebase => text::explorer::TABLEBASE.as_str(),
        PositionLookupKind::Database => text::PAGE_DATABASE_SHORT.as_str(),
    }
}

fn holds_variant(kind: PositionLookupKind, variant: Variant) -> bool {
    match kind {
        PositionLookupKind::Opening | PositionLookupKind::Player => true,
        PositionLookupKind::Tablebase => matches!(variant, Variant::Atomic | Variant::Antichess),
        PositionLookupKind::Masters | PositionLookupKind::Database => false,
    }
}

fn variants_only(variant: Option<Variant>) -> bool {
    variant.is_some_and(|variant| variant != Variant::Chess960)
}

fn answers(kind: PositionLookupKind, variant: Option<Variant>) -> bool {
    !variants_only(variant) || variant.is_some_and(|variant| holds_variant(kind, variant))
}

fn looked_up_variant(kind: PositionLookupKind, variant: Option<Variant>) -> Option<Variant> {
    variant.filter(|variant| holds_variant(kind, *variant))
}

fn database_heading(name: Option<String>, player: &str) -> String {
    let name = name.unwrap_or_else(|| text::PAGE_DATABASE.into());
    match player.trim() {
        "" => name,
        player => format!("{name} · {player}"),
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Layout {
    List,
    Grid,
}

impl Layout {
    fn always_follows(self) -> bool {
        self == Layout::Grid
    }

    fn offers(self, kind: PositionLookupKind) -> bool {
        self == Layout::List || kind != PositionLookupKind::Tablebase
    }
}

pub enum ExplorerEvent {
    Play(String),
}

impl EventEmitter<ExplorerEvent> for PositionExplorer {}

pub struct PositionExplorer {
    layout: Layout,
    fen: String,
    moves: Option<Vec<String>>,
    result: Option<PositionLookup>,
    failure: Option<CoreError>,
    refused: Refused,
    busy: bool,
    epoch: Epoch,
    show_filters: bool,
    accounts: Vec<String>,
    player: Entity<InputState>,
    since: Entity<InputState>,
    db_player: Entity<InputState>,
    databases: Entity<SelectState<Vec<Choice>>>,
    listed: Vec<(String, String)>,
    looked_up: Prefs,
    variant: Option<Variant>,
    lookup_task: Option<Task<()>>,
    follow_task: kchess_ui_app::timer::Debounce,
    moved_at: Option<Instant>,
    previews: crate::board::Previews,
    area: Measured,
    latest_guess: Option<Task<()>>,
    _subscriptions: Vec<Subscription>,
}

impl PositionExplorer {
    fn subscribe(
        player: &Entity<InputState>,
        since: &Entity<InputState>,
        db_player: &Entity<InputState>,
        databases: &Entity<SelectState<Vec<Choice>>>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Vec<Subscription> {
        vec![
            cx.observe(&crate::accounts::handle(cx), |this, accounts, cx| {
                let signed_out = this
                    .failure
                    .as_ref()
                    .is_some_and(|failure| failure.kind == Some(ErrorKind::Login));
                if signed_out && !accounts.read(cx).connected().is_empty() {
                    this.lookup(None, false, None, cx);
                }
            }),
            Refused::watch(cx, |this| &mut this.refused, Self::look_again),
            cx.subscribe_in(
                player,
                window,
                |this, state, event: &InputEvent, window, cx| match event {
                    InputEvent::Change => {
                        let name = state.read(cx).value().to_string();
                        this.update_prefs(cx, |prefs| prefs.player = name);
                    }
                    InputEvent::PressEnter { .. } => this.lookup(None, true, Some(window), cx),
                    _ => {}
                },
            ),
            cx.subscribe(since, |this, state, event: &InputEvent, cx| {
                if matches!(event, InputEvent::Change) {
                    let since = state.read(cx).value().trim().to_string();
                    this.update_prefs(cx, |prefs| prefs.since = since);
                    this.filters_changed(cx);
                }
            }),
            cx.subscribe_in(
                db_player,
                window,
                |this, state, event: &InputEvent, window, cx| match event {
                    InputEvent::Change => {
                        let name = state.read(cx).value().to_string();
                        this.update_prefs(cx, |prefs| prefs.db_player = name);
                        this.filters_changed(cx);
                    }
                    InputEvent::PressEnter { .. } => this.lookup(None, true, Some(window), cx),
                    _ => {}
                },
            ),
            cx.subscribe(
                databases,
                |this, _, event: &SelectEvent<Vec<Choice>>, cx| {
                    if let SelectEvent::Confirm(Some(id)) = event {
                        let id = id.to_string();
                        this.update_prefs(cx, |prefs| prefs.database = id);
                        this.result = None;
                        this.lookup(None, false, None, cx);
                    }
                },
            ),
            cx.observe_in(
                &cx.global::<GameDbHandle>().0.clone(),
                window,
                |this, _, window, cx| {
                    this.sync_databases(window, cx);
                    cx.notify();
                },
            ),
        ]
    }

    pub fn new(layout: Layout, window: &mut Window, cx: &mut Context<Self>) -> PositionExplorer {
        kchess_ui_app::prefs::observe(cx, |prefs| prefs.explorer.clone());
        let prefs = Self::prefs(cx);
        let player = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder_in_language(text::explorer::LICHESS_USERNAME, window, cx)
                .default_value(prefs.player.clone())
        });
        let since = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder_in_language(text::explorer::YYYY_MM, window, cx)
                .default_value(prefs.since.clone())
        });
        let db_player = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder_in_language(text::explorer::PLAYER, window, cx)
                .default_value(prefs.db_player.clone())
        });
        let databases = cx.new(|cx| SelectState::new(Vec::new(), None, window, cx));
        let subscriptions = Self::subscribe(&player, &since, &db_player, &databases, window, cx);
        if !layout.offers(prefs.kind) {
            Self::save_prefs(
                cx,
                Prefs {
                    kind: PositionLookupKind::Opening,
                    ..prefs
                },
            );
        }
        let mut explorer = PositionExplorer {
            layout,
            fen: String::new(),
            moves: None,
            result: None,
            failure: None,
            refused: Refused::default(),
            busy: false,
            epoch: Epoch::default(),
            show_filters: false,
            accounts: Vec::new(),
            player,
            since,
            db_player,
            databases,
            listed: Vec::new(),
            looked_up: Prefs::default(),
            variant: None,
            lookup_task: None,
            follow_task: Default::default(),
            moved_at: None,
            previews: Default::default(),
            area: Measured::default(),
            latest_guess: None,
            _subscriptions: subscriptions,
        };
        explorer.load_accounts(window, cx);
        explorer.sync_databases(window, cx);
        explorer
    }

    fn sync_databases(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let listed: Vec<(String, String)> = cx
            .global::<GameDbHandle>()
            .0
            .read(cx)
            .databases(cx)
            .iter()
            .map(|database| (database.id.clone(), database.name.clone()))
            .collect();
        if listed == self.listed && !self.listed.is_empty() {
            return;
        }
        let waiting = self.needs_database(cx);
        let chosen = Self::prefs(cx).database;
        let chosen = if listed.iter().any(|(id, _)| *id == chosen) {
            chosen
        } else {
            listed.first().map(|(id, _)| id.clone()).unwrap_or_default()
        };
        let items = listed
            .iter()
            .map(|(id, name)| Choice::new(id.clone(), name.clone()))
            .collect();
        self.listed = listed;
        self.databases
            .update(cx, |select, cx| select.set_items(items, window, cx));
        let value = SharedString::from(chosen.clone());
        self.databases.update(cx, |select, cx| {
            select.set_selected_value(&value, window, cx)
        });
        if Self::prefs(cx).database != chosen {
            self.update_prefs(cx, |prefs| prefs.database = chosen);
        }
        if waiting && !self.needs_database(cx) {
            self.lookup(None, false, None, cx);
        }
        cx.notify();
    }

    fn needs_database(&self, cx: &App) -> bool {
        let prefs = self.shown_prefs(cx);
        prefs.kind == PositionLookupKind::Database
            && !cx
                .global::<GameDbHandle>()
                .0
                .read(cx)
                .databases(cx)
                .iter()
                .any(|database| database.id == prefs.database)
    }

    fn database_name(id: &str, cx: &App) -> Option<String> {
        cx.global::<GameDbHandle>()
            .0
            .read(cx)
            .databases(cx)
            .iter()
            .find(|database| database.id == id)
            .map(|database| database.name.clone())
    }

    fn prefs(cx: &App) -> Prefs {
        kchess_ui_app::prefs::get(cx)
            .explorer
            .clone()
            .unwrap_or_default()
    }

    fn answers(&self, kind: PositionLookupKind) -> bool {
        answers(kind, self.variant)
    }

    fn shown_prefs(&self, cx: &App) -> Prefs {
        let mut prefs = Self::prefs(cx);
        if !self.answers(prefs.kind) {
            prefs.kind = PositionLookupKind::Opening;
        }
        prefs
    }

    fn options(&self, prefs: &Prefs) -> LookupOptionsFields {
        LookupOptionsFields {
            variant: looked_up_variant(prefs.kind, self.variant),
            ..prefs.options()
        }
    }

    fn save_prefs(cx: &mut App, prefs: Prefs) {
        kchess_ui_app::prefs::set(
            cx,
            kchess_ui_app::prefs::ViewPreference::Explorer(Some(prefs)),
        );
    }

    fn update_prefs(&mut self, cx: &mut Context<Self>, change: impl FnOnce(&mut Prefs)) {
        let mut prefs = Self::prefs(cx);
        change(&mut prefs);
        Self::save_prefs(cx, prefs);
        cx.notify();
    }

    fn load_accounts(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let data = cx.global::<AppCore>().request(calls::LoadData {});
        // gpui-lints: allow(unguarded_answer) asked once, as the view is built
        cx.spawn_in(window, async move |this, cx| {
            let Some(data) = data.await.warn_on_err() else {
                return;
            };
            let accounts: Vec<String> = data
                .accounts
                .into_iter()
                .filter(|account| account.connected)
                .map(|account| account.username)
                .collect();
            this.update_in(cx, |this, window, cx| {
                if Self::prefs(cx).player.is_empty()
                    && let Some(first) = accounts.first()
                {
                    let waiting = this.needs_player(cx);
                    this.set_player(first.clone(), window, cx);
                    if waiting && this.following(cx) && !this.fen.is_empty() {
                        this.lookup_at_once(cx);
                    }
                }
                this.accounts = accounts;
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    fn set_player(&mut self, name: String, window: &mut Window, cx: &mut Context<Self>) {
        self.player
            .update(cx, |input, cx| input.set_value(name.clone(), window, cx));
        self.update_prefs(cx, |prefs| prefs.player = name);
    }

    fn following(&self, cx: &App) -> bool {
        self.layout.always_follows() || Self::prefs(cx).follow
    }

    fn needs_player(&self, cx: &App) -> bool {
        let prefs = self.shown_prefs(cx);
        prefs.kind == PositionLookupKind::Player && !crate::game::is_username(prefs.player.trim())
    }

    pub fn show(
        &mut self,
        variant: Variant,
        fen: &str,
        moves: Option<Vec<String>>,
        opened: bool,
        cx: &mut Context<Self>,
    ) {
        let variant = Some(variant).filter(|variant| *variant != Variant::Standard);
        if self.fen == fen && self.moves == moves && self.variant == variant {
            if opened
                && self.following(cx)
                && self.result.is_none()
                && self.failure.is_none()
                && !self.busy
            {
                self.lookup(None, false, None, cx);
            }
            return;
        }
        self.fen = fen.to_string();
        self.moves = moves;
        self.variant = variant;
        self.epoch.invalidate();
        self.result = None;
        self.failure = None;
        self.refused.asking();
        self.busy = false;
        self.lookup_task = None;
        let now = cx.background_executor().now();
        let settled = self
            .moved_at
            .replace(now)
            .is_none_or(|moved| now.duration_since(moved) >= FOLLOW_DELAY);
        if self.following(cx) {
            if settled {
                self.lookup_at_once(cx);
            } else {
                self.follow_lookup(cx);
            }
        }
        cx.notify();
    }

    fn follow_lookup(&mut self, cx: &mut Context<Self>) {
        self.follow_task.restart(FOLLOW_DELAY, cx, |this, cx| {
            this.lookup(None, false, None, cx);
        });
    }

    fn lookup_at_once(&mut self, cx: &mut Context<Self>) {
        self.follow_task.cancel();
        self.lookup(None, false, None, cx);
    }

    fn filters_changed(&mut self, cx: &mut Context<Self>) {
        let answered_on_this_computer = self.shown_prefs(cx).kind == PositionLookupKind::Database
            && (self.result.is_some() || self.following(cx));
        if self.layout.always_follows() || answered_on_this_computer {
            self.follow_lookup(cx);
        }
    }

    fn look_again(&mut self, cx: &mut Context<Self>) {
        self.lookup(None, false, None, cx);
    }

    fn lookup(
        &mut self,
        kind: Option<PositionLookupKind>,
        asked: bool,
        window: Option<&mut Window>,
        cx: &mut Context<Self>,
    ) {
        if let Some(kind) = kind
            && kind != self.shown_prefs(cx).kind
        {
            self.update_prefs(cx, |prefs| prefs.kind = kind);
            self.result = None;
            self.failure = None;
            self.refused.asking();
        }
        if self.needs_player(cx) || self.needs_database(cx) {
            self.epoch.invalidate();
            self.lookup_task = None;
            self.busy = false;
            self.result = None;
            self.failure = None;
            self.refused.asking();
            if asked
                && self.needs_player(cx)
                && let Some(window) = window
            {
                self.player.update(cx, |input, cx| input.focus(window, cx));
            }
            cx.notify();
            return;
        }
        let request = self.epoch.start();
        let prefs = self.shown_prefs(cx);
        let call = cx.global::<AppCore>().lookup(calls::build(|| {
            Ok(calls::PositionLookup {
                kind: prefs.kind,
                fen: Fen::new(self.fen.clone())?,
                options: Some(LookupOptions::new(self.options(&prefs))?),
            })
        }));
        self.busy = true;
        self.failure = None;
        self.refused.asking();
        cx.notify();
        let looked_up = prefs;
        self.lookup_task = Some(cx.spawn(async move |this, cx| {
            let outcome = call.await;
            this.update(cx, |this, cx| {
                if !this.epoch.is_current(request) {
                    return;
                }
                this.busy = false;
                this.refused
                    .answered(&outcome, |this| &mut this.refused, Self::look_again, cx);
                match outcome {
                    Ok(data) => {
                        this.result = Some(data);
                        this.looked_up = looked_up;
                        this.prune_previews();
                    }
                    Err(cause) => {
                        crate::log::write(
                            Level::Warn,
                            "position-explorer",
                            &format!("Lookup failed: {}", cause.message),
                        );
                        this.failure = Some(if cause.message.is_empty() {
                            cause.with_message(text::explorer::LOOKUP_FAILED)
                        } else {
                            cause
                        });
                    }
                }
                cx.notify();
            })
            .ok();
        }));
    }

    fn result_kind(&self) -> Option<PositionLookupKind> {
        self.result.as_ref().map(|result| result.saved.kind)
    }

    fn game_pgn(&self, id: &str, cx: &App) -> LocalBoxFuture<'static, Result<String, CoreError>> {
        let core = cx.global::<AppCore>();
        match self.result_kind() {
            Some(PositionLookupKind::Masters) => core
                .lookup(calls::build(|| {
                    Ok(calls::MastersGame {
                        id: GameId::new(id.to_string())?,
                    })
                }))
                .boxed_local(),
            Some(PositionLookupKind::Database) => {
                let database = self.looked_up.database.clone();
                match id.parse::<u64>() {
                    Ok(game) => core
                        .lookup(calls::build(|| {
                            Ok(calls::GameDbGame {
                                database: DatabaseId::new(database)?,
                                game: GameDbGameId::new(game)?,
                            })
                        }))
                        .boxed_local(),
                    Err(_) => futures::future::ready(Err(CoreError::new(
                        text::explorer::THAT_GAME_IS_NOT_LISTED,
                    )))
                    .boxed_local(),
                }
            }
            _ => core
                .lookup(calls::build(|| {
                    Ok(calls::ExportGame {
                        id: GameId::new(id.to_string())?,
                    })
                }))
                .boxed_local(),
        }
    }

    fn open_game(&mut self, game: ExplorerGame, window: &mut Window, cx: &mut Context<Self>) {
        let known_by_lichess_id = !matches!(
            self.result_kind(),
            Some(PositionLookupKind::Masters | PositionLookupKind::Database)
        );
        let id = game.id.clone();
        let turn = kchess_ui_board::analysis::start_open(cx);
        let call = self.game_pgn(&id, cx);
        let task = cx.spawn_in(window, async move |_, cx| {
            let outcome = call.await;
            cx.update(|window, cx| {
                if !kchess_ui_board::analysis::is_latest_open(turn, cx) {
                    return;
                }
                let pgn = match outcome {
                    Ok(pgn) => pgn,
                    Err(cause) => {
                        kchess_ui_app::notifications::error(
                            Some(text::explorer::COULD_NOT_OPEN_THE_GAME.as_str()),
                            kchess_ui_app::loading::failure("explorer", &cause),
                            window,
                            cx,
                        );
                        return;
                    }
                };
                let origin = GameOrigin {
                    game_id: known_by_lichess_id.then_some(id),
                    white: Some(game.white.clone()),
                    black: Some(game.black.clone()),
                    ..GameOrigin::default()
                };
                kchess_ui_board::analysis::open(
                    Open::Pgn {
                        pgn,
                        opening: Opening {
                            origin: Some(origin),
                            ..Opening::default()
                        },
                        unreadable: true,
                    },
                    window,
                    cx,
                );
            })
            .ok();
        });
        kchess_ui_board::analysis::hold_open(task, cx);
    }

    fn guess_game(&mut self, game: ExplorerGame, window: &mut Window, cx: &mut Context<Self>) {
        let call = self.game_pgn(&game.id, cx);
        let winner = game.winner;
        self.latest_guess = Some(cx.spawn_in(window, async move |_, cx| {
            let outcome = call.await;
            cx.update(|window, cx| match outcome {
                Ok(pgn) => kchess_ui_nav::link::follow(
                    Link::guess_moves_as_winner(pgn, winner),
                    window,
                    cx,
                ),
                Err(cause) => kchess_ui_app::notifications::error(
                    Some(text::explorer::COULD_NOT_OPEN_THE_GAME.as_str()),
                    kchess_ui_app::loading::failure("explorer", &cause),
                    window,
                    cx,
                ),
            })
            .ok();
        }));
    }

    fn prune_previews(&mut self) {
        let Some(result) = &self.result else {
            return;
        };
        let fen = &result.saved.fen;
        let shown: std::collections::HashSet<String> = result
            .saved
            .moves
            .iter()
            .map(|entry| {
                let next = next_fen(fen, &entry.uci);
                format!("{next} {}", entry.uci)
            })
            .collect();
        self.previews.retain(|key| shown.contains(key));
    }

    fn preview(&mut self, fen: &str, uci: &str, cx: &mut Context<Self>) -> Entity<ChessBoard> {
        let variant = self.variant.unwrap_or_default();
        self.previews.board(
            format!("{fen} {uci}"),
            || BoardState::preview(fen, variant, Color::White, Some(uci)),
            cx,
        )
    }

    fn heading(&self, result: &PositionLookup, cx: &App) -> String {
        let saved = &result.saved;
        let prefs = &self.looked_up;
        if let Some(opening) = &saved.opening
            && self.layout == Layout::List
        {
            return opening.clone();
        }
        match saved.kind {
            PositionLookupKind::Tablebase => {
                text::explorer::tablebase_for_the_side_to_move(category(saved.category, false))
            }
            PositionLookupKind::Masters => text::explorer::MASTER_GAMES_OVER_THE_BOARD.into(),
            PositionLookupKind::Player => {
                text::explorer::games_of_as(&prefs.player, text::side_named(prefs.color).as_str())
            }
            PositionLookupKind::Opening => text::explorer::LICHESS_GAMES.into(),
            PositionLookupKind::Database => {
                let name = Self::database_name(&prefs.database, cx);
                database_heading(name, &prefs.db_player)
            }
        }
    }
}

fn next_fen(fen: &str, uci: &str) -> String {
    kchess_domain::replay::replay_positions(fen, &[uci.to_string()])
        .get(1)
        .map_or_else(|| fen.to_string(), |position| position.fen.clone())
}

#[cfg(test)]
mod tests;
