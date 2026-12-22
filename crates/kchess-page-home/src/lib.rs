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
use kchess_ui::direction::LogicalEdges as _;
use kchess_ui::space;
use kchess_ui::theme::font;
use kchess_ui::theme::font::TextRole as _;
use kchess_ui::theme::icon_size;

use kchess_ui::text::{self, Message};
use kchess_ui::{dates, theme};
use kchess_ui_app::live::Live;
use kchess_ui_app::{accounts, core, loading, log, network, played, settings};
use kchess_ui_board::{board, game, widgets};
use kchess_ui_data::rating_history;

use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::{Icon, Sizable as _, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use kchess_contracts::Variant;
use kchess_contracts::calls;
use kchess_contracts::types::{ComputerSession, HistoryKind, PlayedGame, SessionDocument};
use kchess_domain::variant::Setup;
use kchess_ui::direction::h_flex;
use kchess_ui_nav::page::PageView;
use shakmaty::{Color, Position as _};

use crate::board::ChessBoard;
use crate::core::AppCore;
use crate::game::view;
use crate::played::PlayedHandle;
use crate::theme::{Palette, radii};
use crate::widgets::KeyboardFocus as _;
use crate::widgets::Pressable as _;
use kchess_domain::games::Host;
use kchess_domain::games::computer::ComputerGame;
use kchess_domain::training::today::{Due, Today};
use kchess_ui::icon;
use kchess_ui_nav::link::Link;
use kchess_ui_nav::page::Page;
use kchess_ui_nav::play_layout::{Measured, PAGE_BOTTOM, PAGE_TOP, column_width, side_padding};

#[cfg_attr(
    not(feature = "test-support"),
    allow(unreachable_pub, reason = "public for the end-to-end tests")
)]
mod lichess;

fn variant_of(game: &PlayedGame) -> Option<String> {
    (game.setup.variant != Variant::Standard)
        .then(|| text::variant_named(game.setup.variant).as_str().to_string())
}

const RECENT: usize = 6;
const PUZZLE_DATABASE_BYTES: f64 = 300. * 1024. * 1024.;
const TILE: Pixels = px(200.);
const TILE_HEIGHT: Pixels = px(56.);
const BOARD: Pixels = px(300.);
const BOARD_SMALL: Pixels = px(200.);
const CONTENT_MAX: Pixels = px(1280.);
const GAP: Pixels = kchess_ui::space::CARD_GAP;
const COLUMN_GAP: Pixels = px(24.);

pub struct HomePage {
    continue_game: Option<(Unfinished, ComputerSession)>,
    continue_live: Entity<Live<calls::Session>>,
    board: Option<(String, Entity<ChessBoard>)>,
    last_opening: Option<((String, usize), Option<String>)>,
    activity: Option<(String, Entity<lichess::LichessActivity>)>,
    recent: std::cell::RefCell<(Option<u64>, Vec<PlayedGame>)>,
    today: Today,
    today_read: loading::Epoch,
    area: Measured,
    focus: FocusHandle,
    _subscriptions: Vec<Subscription>,
}

impl Focusable for HomePage {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

struct Unfinished {
    opponent: (String, Option<String>),
    state: Vec<String>,
}

fn continue_line(session: &ComputerSession) -> Option<Unfinished> {
    let host = Host {
        now: 0.,
        allowed: true,
        ready: false,
    };
    let game = ComputerGame::resume(Some(session.clone().into()), &host).ok()?;
    let moves = game.moves();
    if moves.is_empty() || game.over() {
        return None;
    }
    let you_play = if game.color() == Color::Black {
        text::YOU_PLAY_BLACK
    } else {
        text::YOU_PLAY_WHITE
    };
    let (to_move, number) = turn_and_move_number_reached(game.setup(), moves);
    let level = kchess_domain::training::engine_levels::info(game.level());
    let name = level.label.as_str();
    let strength = Some(match level.elo {
        Some(elo) => format!("~{}", kchess_domain::js::number_to_string(elo)),
        None => text::FULL_STRENGTH.to_string(),
    });
    let variant = Some(game.setup().variant)
        .filter(|variant| *variant != kchess_domain::variant::Variant::Standard)
        .map(|variant| text::variant_named(variant).as_str().to_string());
    Some(Unfinished {
        opponent: (text::stockfish_level(name), strength),
        state: variant
            .into_iter()
            .chain([
                text::move_number(number),
                you_play.to_string(),
                if to_move == game.color() {
                    text::YOUR_MOVE
                } else {
                    text::STOCKFISH_TO_MOVE
                }
                .to_string(),
            ])
            .collect(),
    })
}

fn turn_and_move_number_reached(setup: &Setup, moves: &[String]) -> (Color, usize) {
    view::position_at(setup, moves, moves.len()).map_or_else(
        || {
            let white_on_even_plies = moves.len().is_multiple_of(2);
            (Color::from_white(white_on_even_plies), moves.len() / 2 + 1)
        },
        |reached| (reached.turn(), reached.fullmoves().get() as usize),
    )
}

fn short_date(millis: f64) -> String {
    crate::dates::local_format(millis, kchess_ui::locale::Form::MonthDay)
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Action {
    Review,
}

fn played_games(cx: &App, limit: usize) -> Vec<PlayedGame> {
    newest(cx.global::<PlayedHandle>().0.read(cx).games(), limit)
}

fn newest(games: &[PlayedGame], limit: usize) -> Vec<PlayedGame> {
    let mut games: Vec<&PlayedGame> = games
        .iter()
        .filter(|game| game.source != HistoryKind::Clock)
        .collect();
    games.sort_by(|a, b| b.started_at.total_cmp(&a.started_at));
    games.into_iter().take(limit).cloned().collect()
}

fn shown_account(
    active: Option<String>,
    chesscom: &[kchess_contracts::types::ChesscomAccount],
) -> Option<String> {
    active.or_else(|| {
        chesscom
            .first()
            .map(|player| kchess_domain::chesscom::account_of(&player.username))
    })
}

type Shown = (
    Option<(String, Option<String>)>,
    Option<AnyElement>,
    Option<String>,
);

fn about(
    title: Option<(String, Option<String>)>,
    detail: Option<AnyElement>,
    palette: &Palette,
) -> Div {
    v_flex()
        .min_w_0()
        .gap(space::XXS)
        .children(title.map(|(name, strength)| {
            h_flex()
                .flex_wrap()
                .items_baseline()
                .gap_x(space::S_NUDGE)
                .child(
                    div()
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(palette.highlighted)
                        .child(name),
                )
                .children(strength.map(|strength| {
                    div()
                        .whitespace_nowrap()
                        .text_color(palette.text_muted)
                        .child(strength)
                }))
        }))
        .children(detail.map(|detail| {
            div()
                .mt(space::XXS)
                .text_size(font::BODY)
                .text_color(palette.text_muted)
                .child(detail)
        }))
}

impl HomePage {
    pub(crate) fn new(window: &mut Window, cx: &mut Context<Self>) -> HomePage {
        let played = cx.global::<PlayedHandle>().0.clone();
        let settings = cx.global::<crate::settings::SettingsHandle>().0.clone();
        let account_now = |cx: &App| {
            let accounts = crate::accounts::handle(cx).read(cx);
            shown_account(accounts.active(cx), accounts.chesscom())
        };
        let continue_live = Live::new(
            calls::Session {
                kind: kchess_contracts::types::SessionKind::Computer,
            },
            "library",
            cx,
        );
        let mut page = HomePage {
            continue_game: None,
            continue_live: continue_live.clone(),
            board: None,
            last_opening: None,
            activity: None,
            recent: Default::default(),
            today: Today::default(),
            today_read: loading::Epoch::default(),
            area: Measured::default(),
            focus: cx.focus_handle(),
            _subscriptions: vec![
                cx.observe(&played, |home, _, cx| {
                    home.sync_card(cx);
                    cx.notify();
                }),
                cx.observe_in(
                    &crate::accounts::handle(cx),
                    window,
                    move |home, _, window, cx| {
                        home.follow_activity(account_now(cx), window, cx);
                        cx.notify();
                    },
                ),
                cx.observe_global_in::<kchess_ui_app::prefs::Preferences>(
                    window,
                    move |home, window, cx| home.follow_activity(account_now(cx), window, cx),
                ),
                cx.observe(&settings, |_, _, cx| cx.notify()),
                cx.observe(&continue_live, |home, live, cx| {
                    home.adopt_continue(live, cx)
                }),
            ],
        };
        page.follow_activity(account_now(cx), window, cx);
        page.sync_card(cx);
        page.refresh(cx);
        page
    }

    fn follow_activity(
        &mut self,
        account: Option<String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(account) = account else {
            if self.activity.take().is_some() {
                cx.notify();
            }
            return;
        };
        if self
            .activity
            .as_ref()
            .is_some_and(|(shown, _)| *shown == account)
        {
            return;
        }
        let view = self
            .activity
            .take()
            .map(|(_, view)| view)
            .unwrap_or_else(|| cx.new(|cx| lichess::LichessActivity::new(window, cx)));
        view.update(cx, |view, cx| view.load(&account, cx));
        self.activity = Some((account, view));
        cx.notify();
    }

    fn now_card(
        &self,
        latest: Option<&PlayedGame>,
        stacked: bool,
        palette: &Palette,
        cx: &App,
    ) -> Div {
        let board = self.board.as_ref().map(|(_, board)| board.clone());
        let (title, detail, opens) = match (&self.continue_game, latest) {
            (Some((game, _)), _) => (
                Some(game.opponent.clone()),
                Some(if stacked {
                    v_flex().children(game.state.clone()).into_any_element()
                } else {
                    widgets::dotted(game.state.clone()).into_any_element()
                }),
                None,
            ),
            (None, Some(game)) => self.last_game(game, palette, cx),
            (None, None) => (None, None, None),
        };
        let unfinished = self.continue_game.is_some();
        let side_length = if stacked { BOARD_SMALL } else { BOARD };
        let board_label = title.as_ref().map_or_else(
            || text::PLAY_THE_COMPUTER.to_string(),
            |(name, strength)| match strength {
                Some(strength) => format!("{name} · {strength}"),
                None => name.clone(),
            },
        );
        let board_game = opens.clone();
        let board_view = div()
            .id("home-board")
            .test_support()
            .role(Role::Button)
            .keyboard_focus(palette.primary)
            .aria_label(board_label)
            .size(side_length)
            .flex_none()
            .cursor_pointer()
            .rounded(theme::radii::BOX)
            .pressable_ring(palette)
            .on_click(move |_, window, cx| match &board_game {
                Some(id) => kchess_ui_nav::link::follow(Link::PlayedGame(id.clone()), window, cx),
                None => kchess_ui_nav::shell::open(Page::Computer, window, cx),
            })
            .children(board);
        let primary = play_button(unfinished);
        let review = opens.map(|id| {
            Button::new("home-review")
                .outline()
                .label(text::REVIEW)
                .on_click(move |_, window, cx| {
                    kchess_ui_nav::link::follow(Link::PlayedGame(id.clone()), window, cx)
                })
        });
        let has_about = title.is_some();
        let about = about(title, detail, palette);
        let actions = if stacked {
            v_flex()
                .w_full()
                .max_w(px(320.))
                .gap(space::S)
                .child(primary.w_full())
                .children(review.map(|review| review.w_full()))
        } else {
            h_flex()
                .gap(space::S)
                .child(div().flex_1().child(primary.w_full()))
                .children(review)
        };
        let now = widgets::card(palette).p(space::L).flex_none();
        if stacked {
            now.child(
                h_flex()
                    .items_start()
                    .gap(space::L)
                    .child(board_view)
                    .child(
                        v_flex()
                            .flex_1()
                            .min_w_0()
                            .self_stretch()
                            .gap(space::M)
                            .when(!has_about, |side| side.justify_center())
                            .when(has_about, |side| side.child(about).child(div().flex_1()))
                            .child(actions),
                    ),
            )
        } else {
            now.w(side_length + px(34.))
                .gap(space::M)
                .child(board_view)
                .when(has_about, |card| card.child(about))
                .child(div().flex_1())
                .child(actions)
        }
    }

    fn last_game(&self, game: &PlayedGame, palette: &Palette, cx: &App) -> Shown {
        let opening = variant_of(game).or_else(|| {
            self.last_opening
                .as_ref()
                .and_then(|(_, name)| name.clone())
                .filter(|_| kchess_ui_board::game_rows::opening_names_shown(cx))
        });
        (
            Some((kchess_ui_board::game_rows::opponent(game), None)),
            Some(
                v_flex()
                    .gap(space::S_NUDGE)
                    .child(
                        h_flex()
                            .gap(space::S)
                            .child(kchess_ui_board::game_rows::badge(
                                game.outcome(),
                                None,
                                palette,
                            ))
                            .child(short_date(game.started_at)),
                    )
                    .children(opening.map(|opening| {
                        div()
                            .id("home-opening")
                            .test_support()
                            .truncate()
                            .aria_label(opening.clone())
                            .child(opening)
                    }))
                    .into_any_element(),
            ),
            Some(game.id.clone()),
        )
    }

    fn sync_card(&mut self, cx: &mut Context<Self>) {
        let latest = self.with_recent(cx, |games| games.first().cloned());
        if let Some(game) = &latest {
            let key = (game.id.clone(), game.moves.len());
            if self
                .last_opening
                .as_ref()
                .is_none_or(|(seen, _)| *seen != key)
            {
                self.last_opening = Some((key, kchess_ui_board::game_rows::opening_name(game)));
            }
        }
        let session = self.continue_game.as_ref().map(|(_, session)| session);
        let (setup, moves, side) = match (session, &latest) {
            (Some(session), _) => (session.setup.clone(), session.moves.clone(), session.color),
            (None, Some(game)) => (
                game.setup.clone(),
                game.moves.clone(),
                game.player_side().unwrap_or(Color::White),
            ),
            (None, None) => (Setup::standard_at(""), Vec::new(), Color::White),
        };
        let drawn = format!("{setup:?}{moves:?}{side:?}");
        if self.board.as_ref().is_none_or(|(shown, _)| *shown != drawn) {
            let mut state = view::board_state(&setup, &moves, moves.len(), side, None);
            state.preview = true;
            self.board = Some((drawn, cx.new(|_| ChessBoard::new(state))));
        }
    }

    fn with_recent<R>(&self, cx: &App, read: impl FnOnce(&[PlayedGame]) -> R) -> R {
        let revision = cx.global::<PlayedHandle>().0.read(cx).revision();
        let mut kept = self.recent.borrow_mut();
        if kept.0 != Some(revision) {
            *kept = (Some(revision), played_games(cx, RECENT));
        }
        read(&kept.1)
    }

    fn reviewable(&self, cx: &App) -> Option<String> {
        if self.continue_game.is_some() {
            return None;
        }
        self.with_recent(cx, |games| games.first().map(|game| game.id.clone()))
    }

    pub(crate) fn act(&mut self, action: Action, window: &mut Window, cx: &mut Context<Self>) {
        if !self.actions(cx).contains(&action) {
            return;
        }
        match action {
            Action::Review => {
                if let Some(id) = self.reviewable(cx) {
                    kchess_ui_nav::link::follow(Link::PlayedGame(id.clone()), window, cx);
                }
            }
        }
    }

    #[cfg(any(test, feature = "test-support"))]
    pub fn board_fen(&self, cx: &App) -> Option<String> {
        let (_, board) = self.board.as_ref()?;
        Some(board.read(cx).state().fen.clone())
    }

    #[cfg(any(test, feature = "test-support"))]
    pub fn activity(&self) -> Option<Entity<lichess::LichessActivity>> {
        self.activity.as_ref().map(|(_, view)| view.clone())
    }

    pub(crate) fn refresh(&mut self, cx: &mut Context<Self>) {
        crate::accounts::handle(cx).update(cx, |accounts, cx| accounts.refresh(cx));
        if let Some((account, activity)) = &self.activity {
            let account = account.clone();
            activity.update(cx, |activity, cx| activity.load(&account, cx));
        }
        self.refresh_continue(cx);
        self.refresh_today(cx);
    }

    fn refresh_today(&mut self, cx: &mut Context<Self>) {
        let turn = self.today_read.start();
        let core = cx.global::<AppCore>().clone();
        let (library, missed, puzzles) = (
            core.lookup(calls::PracticeLibrary {}),
            core.lookup(calls::RunSchedule {
                kind: kchess_contracts::types::RunKind::Endgame,
            }),
            core.lookup(calls::PuzzleSchedule {}),
        );
        let task = cx.spawn(async move |this, cx| {
            let (library, missed, puzzles) = match (library.await, missed.await, puzzles.await) {
                (Ok(library), Ok(missed), Ok(puzzles)) => (library, missed, puzzles),
                (Err(cause), _, _) | (_, Err(cause), _) | (_, _, Err(cause)) => {
                    crate::log::write(
                        kchess_contracts::Level::Warn,
                        "home",
                        &format!("Reading what practice is due failed: {}", cause.message),
                    );
                    return;
                }
            };
            let now = kchess_games::now_ms() as f64;
            let today = cx
                .background_spawn(async move {
                    let due = Due {
                        studies: &library.studies,
                        schedule: &library.repertoire_schedule,
                        mistakes: &library.mistakes,
                        endgames: missed
                            .iter()
                            .map(|card| (card.variant.as_str(), &card.card))
                            .collect(),
                        puzzles: puzzles
                            .iter()
                            .map(|card| (&card.puzzle, &card.card))
                            .collect(),
                    };
                    Today::at(&due, now)
                })
                .await;
            this.update(cx, |this, cx| {
                if this.today_read.is_current(turn) {
                    this.today = today;
                    cx.notify();
                }
            })
            .ok();
        });
        self.today_read.hold(task);
    }

    fn refresh_continue(&mut self, cx: &mut Context<Self>) {
        self.continue_live.update(cx, |live, cx| live.refresh(cx));
    }

    fn adopt_continue(&mut self, live: Entity<Live<calls::Session>>, cx: &mut Context<Self>) {
        let Some(session) = live.read(cx).value() else {
            return;
        };
        self.continue_game = match session {
            Some(SessionDocument::Computer(session)) => {
                continue_line(session).map(|line| (line, session.clone()))
            }
            _ => None,
        };
        self.sync_card(cx);
        cx.notify();
    }
}

fn arrangement(width: Pixels) -> (bool, usize) {
    let card = BOARD + px(34.);
    let stacked = width < card + COLUMN_GAP + TILE * 2. + GAP;
    let tiles_width = if stacked {
        width
    } else {
        width - card - COLUMN_GAP
    };
    let per_row = if stacked && tiles_width >= TILE * 4. + GAP * 3. {
        4
    } else if tiles_width >= TILE * 2. + GAP {
        2
    } else {
        1
    };
    (stacked, per_row)
}

fn tile(
    id: &'static str,
    glyph: Icon,
    label: Message,
    page: Page,
    palette: &Palette,
) -> impl IntoElement {
    h_flex()
        .id(id)
        .test_support()
        .role(Role::Button)
        .keyboard_focus(palette.primary)
        .aria_label(label)
        .flex_1()
        .flex_basis(TILE)
        .min_w_0()
        .h(TILE_HEIGHT)
        .gap(space::M)
        .px(space::M)
        .rounded(radii::BOX)
        .border_1()
        .bg(palette.elevated)
        .border_color(palette.border)
        .text_color(palette.highlighted)
        .cursor_pointer()
        .pressable_tile(palette)
        .on_click(move |_, window, cx| kchess_ui_nav::shell::open(page, window, cx))
        .child(
            div()
                .flex_none()
                .size(px(32.))
                .rounded(radii::BOX)
                .bg(palette.accented)
                .flex()
                .items_center()
                .justify_center()
                .child(glyph.size(icon_size::MEDIUM).text_color(palette.toned)),
        )
        .child(div().min_w_0().truncate().text_label().child(label))
}

impl Render for HomePage {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let palette = *cx.global::<Palette>();
        let padding = side_padding(window);
        let width = column_width(window, CONTENT_MAX, self.area.size().width - padding * 2.);
        let (stacked, per_row) = arrangement(width);
        let tiles = tiles(per_row, &palette);

        let mut games = self.with_recent(cx, <[PlayedGame]>::to_vec);
        let has_games = !games.is_empty();
        let now = self.now_card(games.first(), stacked, &palette, cx);
        games.truncate(RECENT);
        let recent = if games.is_empty() {
            no_recent_games(&palette)
        } else {
            recent_card(games, &palette)
        };
        let today = (!self.today.is_empty()).then(|| today_card(&self.today, &palette));
        let activity = self.activity.as_ref().map(|(_, view)| view.clone());
        let new_profile = !has_games && activity.is_none();
        let connect = (activity.is_none() && !new_profile).then(|| connect_card(cx, &palette));
        let starts = v_flex()
            .flex_1()
            .min_w_0()
            .gap(space::L)
            .child(tiles)
            .children(today)
            .when(has_games, |starts| starts.child(recent))
            .when(new_profile, |starts| starts.child(start_card(cx, &palette)));
        let section_gap = match (connect.is_some(), stacked) {
            (true, true) => px(16.),
            (true, false) => px(24.),
            (false, _) => px(32.),
        };
        div()
            .id("home-page")
            .track_focus(&self.focus)
            .size_full()
            .overflow_y_scroll()
            .child(
                v_flex()
                    .relative()
                    .w_full()
                    .max_w(CONTENT_MAX + padding * 2.)
                    .mx_auto()
                    .pt(PAGE_TOP)
                    .pb(PAGE_BOTTOM)
                    .px(padding)
                    .gap(section_gap)
                    .child(self.area.probe(cx))
                    .child(if stacked {
                        v_flex().gap(space::L).child(now).child(starts)
                    } else {
                        h_flex()
                            .items_stretch()
                            .gap(space::XXL)
                            .child(now)
                            .child(starts)
                    })
                    .children(connect)
                    .children(activity),
            )
    }
}

fn tiles(per_row: usize, palette: &Palette) -> Div {
    let tiles = [
        tile(
            "home-puzzles",
            icon("puzzle"),
            text::PUZZLES,
            Page::Puzzles,
            palette,
        )
        .into_any_element(),
        tile(
            "home-analysis",
            icon("microscope"),
            text::ANALYSIS_BOARD,
            Page::Analysis,
            palette,
        )
        .into_any_element(),
        tile(
            "home-local",
            icon("swords"),
            text::OVER_THE_BOARD,
            Page::Local,
            palette,
        )
        .into_any_element(),
        tile(
            "home-online",
            icon("globe"),
            text::PLAY_ON_LICHESS,
            Page::Online,
            palette,
        )
        .into_any_element(),
    ];
    let mut tiles = tiles.into_iter().peekable();
    let mut rows = Vec::new();
    while tiles.peek().is_some() {
        rows.push(h_flex().gap(GAP).children(tiles.by_ref().take(per_row)));
    }
    v_flex().gap(GAP).children(rows)
}

type Opens = Box<dyn Fn(&mut Window, &mut App)>;

fn game_label(game: &PlayedGame) -> String {
    let names = text::game_players(&game.white, &game.black);
    match variant_of(game) {
        Some(variant) => text::game_in_variant(names, &variant),
        None => names,
    }
}

fn game_detail(game: &PlayedGame) -> String {
    let count = kchess_ui_board::game_rows::move_count(game.moves.len());
    match variant_of(game) {
        Some(variant) => format!("{variant} · {count}"),
        None => count,
    }
}

fn today_card(today: &Today, palette: &Palette) -> Div {
    let row = |id: ElementId, label: String, count: String, open: Opens| {
        h_flex()
            .id(id)
            .test_support()
            .role(Role::Button)
            .keyboard_focus(palette.primary)
            .aria_label(format!("{label}: {count}"))
            .gap(space::M)
            .px(space::M)
            .py(space::S)
            .rounded(radii::BOX)
            .text_size(font::BODY)
            .cursor_pointer()
            .pressable(palette)
            .on_click(move |_, window, cx| open(window, cx))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .font_weight(FontWeight::MEDIUM)
                    .child(label),
            )
            .child(
                div()
                    .flex_none()
                    .text_color(palette.text_muted)
                    .font_features(widgets::tabular())
                    .child(count),
            )
    };
    let repertoires = today.repertoires.iter().enumerate().map(|(index, due)| {
        let (study, color) = (due.study.clone(), due.color);
        let side = if color == Color::White {
            text::SIDE_WHITE
        } else {
            text::SIDE_BLACK
        };
        row(
            ("home-due-repertoire", index).into(),
            format!("{} · {side}", due.name),
            text::lines_count(text::Count(due.due as u64)),
            Box::new(move |window, cx| {
                kchess_ui_nav::link::follow(
                    Link::ReviewStudy {
                        study: study.clone(),
                        color,
                    },
                    window,
                    cx,
                )
            }),
        )
    });
    let mistakes = (today.mistakes > 0).then(|| {
        row(
            "home-due-mistakes".into(),
            text::YOUR_MISTAKES.to_string(),
            text::positions_count(text::Count(today.mistakes as u64)),
            Box::new(|window, cx| kchess_ui_nav::link::follow(Link::Mistakes, window, cx)),
        )
    });
    let endgames = (today.endgames > 0).then(|| {
        row(
            "home-due-endgames".into(),
            text::MISSED_ENDGAMES.to_string(),
            text::endgames_count(text::Count(today.endgames as u64)),
            Box::new(|window, cx| kchess_ui_nav::link::follow(Link::MissedEndgames, window, cx)),
        )
    });
    let puzzles = (!today.puzzles.is_empty()).then(|| {
        let due = today.puzzles.clone();
        row(
            "home-due-puzzles".into(),
            text::MISSED_PUZZLES.to_string(),
            text::puzzles_count(due.len().into()),
            Box::new(move |window, cx| {
                kchess_ui_nav::link::follow(Link::ReviewPuzzles(due.clone()), window, cx)
            }),
        )
    });
    widgets::card(palette)
        .min_w_0()
        .gap(space::XS)
        .child(
            div()
                .mb(space::XS)
                .child(widgets::heading(text::TODAYS_PRACTICE, palette)),
        )
        .child(
            v_flex()
                .mx(-space::M)
                .children(repertoires)
                .children(mistakes)
                .children(endgames)
                .children(puzzles),
        )
}

fn recent_card(games: Vec<PlayedGame>, palette: &Palette) -> Div {
    widgets::card(palette)
        .flex_1()
        .min_w_0()
        .gap(space::XS)
        .child(
            h_flex()
                .justify_between()
                .mb(space::XS)
                .child(widgets::heading(text::YOUR_GAMES, palette))
                .child(view_all("home-view-all").on_click(|_, window, cx| {
                    kchess_ui_nav::shell::open(Page::History, window, cx)
                })),
        )
        .child(
            v_flex()
                .mx(-space::M)
                .children(games.into_iter().enumerate().map(|(index, game)| {
                    let id = game.id.clone();
                    h_flex()
                        .id(("home-game", index))
                        .test_support()
                        .role(Role::Button)
                        .keyboard_focus(palette.primary)
                        .aria_label(game_label(&game))
                        .gap(space::M)
                        .px(space::M)
                        .py(space::S)
                        .rounded(radii::BOX)
                        .text_size(font::BODY)
                        .cursor_pointer()
                        .pressable(palette)
                        .on_click(move |_, window, cx| {
                            kchess_ui_nav::link::follow(Link::PlayedGame(id.clone()), window, cx)
                        })
                        .child(
                            div()
                                .id(("home-game-outcome", index))
                                .test_support()
                                .flex_none()
                                .child(kchess_ui_board::game_rows::badge(
                                    game.outcome(),
                                    Some(kchess_ui_board::game_rows::BADGE_WIDTH),
                                    palette,
                                )),
                        )
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .truncate()
                                .font_weight(FontWeight::MEDIUM)
                                .child(kchess_ui_board::game_rows::opponent(&game)),
                        )
                        .child(
                            div()
                                .flex_none()
                                .text_align_end()
                                .text_color(palette.text_muted)
                                .child(game_detail(&game)),
                        )
                        .child(
                            div()
                                .w(px(52.))
                                .flex_none()
                                .text_align_end()
                                .text_color(palette.text_muted)
                                .child(short_date(game.started_at)),
                        )
                })),
        )
}

fn no_recent_games(palette: &Palette) -> Div {
    widgets::card(palette)
        .flex_1()
        .min_w_0()
        .gap(space::XS)
        .child(widgets::heading(text::RECENT_GAMES, palette))
        .child(
            v_flex()
                .flex_1()
                .justify_center()
                .py(space::XXL)
                .child(widgets::empty_state(
                    icon("history"),
                    text::NO_GAMES_YET,
                    text::NO_GAMES_YET_DETAIL,
                    palette,
                )),
        )
}

fn start_card(cx: &App, palette: &Palette) -> Div {
    let row = |glyph: &'static str, title: SharedString, line: SharedString, action: AnyElement| {
        h_flex()
            .flex_wrap()
            .items_center()
            .gap(space::M)
            .py(space::S_NUDGE)
            .child(icon(glyph).size(icon_size::NAV).text_color(palette.toned))
            .child(
                v_flex()
                    .flex_1()
                    .min_w(px(180.))
                    .child(div().text_label().child(title))
                    .child(
                        div()
                            .text_size(font::BODY)
                            .text_color(palette.text_muted)
                            .child(line),
                    ),
            )
            .child(action)
    };
    let open = |id: &'static str, label: Message, page: Page| {
        Button::new(id)
            .outline()
            .small()
            .label(label)
            .on_click(move |_, window, cx| kchess_ui_nav::shell::open(page, window, cx))
            .into_any_element()
    };
    widgets::card(palette)
        .flex_1()
        .min_w_0()
        .gap(space::XS)
        .child(
            div()
                .mb(space::XS)
                .child(widgets::heading(text::START_HERE, palette)),
        )
        .child(row(
            "cpu",
            text::PLAY_THE_COMPUTER.text(),
            text::START_COMPUTER_DETAIL.text(),
            open("home-start-computer", text::PLAY, Page::Computer),
        ))
        .child(row(
            "puzzle",
            text::SOLVE_PUZZLES.text(),
            text::solve_puzzles_detail(widgets::format_bytes(PUZZLE_DATABASE_BYTES)).into(),
            open("home-start-puzzles", text::PUZZLES, Page::Puzzles),
        ))
        .child(row(
            "globe",
            text::CONNECT_LICHESS.text(),
            text::CONNECT_LICHESS_DETAIL.text(),
            widgets::connect_lichess("home-connect", cx)
                .outline()
                .small()
                .into_any_element(),
        ))
}

fn connect_card(cx: &App, palette: &Palette) -> Div {
    widgets::card(palette).py(space::L).child(
        h_flex()
            .flex_wrap()
            .items_center()
            .gap(space::L)
            .child(
                div()
                    .flex_none()
                    .size(px(36.))
                    .rounded(radii::BOX)
                    .bg(palette.accented)
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(
                        icon("chart-line")
                            .size(icon_size::NAV)
                            .text_color(palette.toned),
                    ),
            )
            .child(
                v_flex()
                    .flex_1()
                    .min_w(px(200.))
                    .child(widgets::heading(text::LICHESS, palette))
                    .child(
                        div()
                            .text_size(font::BODY)
                            .text_color(palette.text_muted)
                            .child(text::LICHESS_DETAIL),
                    ),
            )
            .child(widgets::connect_lichess("home-connect", cx).outline()),
    )
}

impl kchess_ui_nav::page::PageAction for Action {
    fn info(&self) -> kchess_ui_nav::page::ActionInfo {
        match self {
            Action::Review => kchess_ui_nav::page::ActionInfo::new(
                "home:review",
                text::REVIEW_LAST_GAME,
                "microscope",
                "analyse recent",
            ),
        }
    }
}

impl PageView for HomePage {
    const PAGE: Page = Page::Dashboard;

    type Action = Action;

    fn create(window: &mut Window, cx: &mut Context<Self>) -> Self {
        HomePage::new(window, cx)
    }

    fn shown(this: &Entity<Self>, _again: bool, _window: &mut Window, cx: &mut App) {
        this.update(cx, |home, cx| home.refresh(cx));
    }

    fn actions(&self, cx: &App) -> Vec<Action> {
        if self.reviewable(cx).is_some() {
            vec![Action::Review]
        } else {
            Vec::new()
        }
    }

    fn act(this: &Entity<Self>, action: Action, window: &mut Window, cx: &mut App) {
        this.update(cx, |home, cx| home.act(action, window, cx));
    }
}

pub(crate) fn view_all(id: impl Into<ElementId>) -> gpui_kit::component::button::Button {
    widgets::trailing_icon(widgets::text_button(id), text::SHOW_ALL, "arrow-right")
}

fn play_button(unfinished: bool) -> Button {
    let (id, glyph, label) = if unfinished {
        ("home-continue", "play", text::CONTINUE)
    } else {
        ("home-play", "bot", text::PLAY_THE_COMPUTER)
    };
    Button::new(id)
        .primary()
        .icon(icon(glyph))
        .label(label)
        .on_click(|_, window, cx| kchess_ui_nav::shell::open(Page::Computer, window, cx))
}

#[cfg(test)]
mod tests;
