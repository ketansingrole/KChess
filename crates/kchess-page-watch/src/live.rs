use kchess_contracts::calls;
use kchess_contracts::check::Username;
use kchess_contracts::types::{Crosstable, Named, TvPastGame, WatchFrame, WatchPhase, WatchSource};
use kchess_domain::perf::Speed;
use kchess_domain::training::clock::format_clock;
use kchess_domain::variant::Variant;
use kchess_ui::direction::LogicalEdges as _;
use kchess_ui::space;
use kchess_ui::text;
use kchess_ui::theme::font;
use kchess_ui_app::log::ResultExt as _;
use std::collections::BTreeMap;
use std::collections::HashMap;
use std::time::Instant;

use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::{Disableable as _, Sizable as _, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use kchess_ui::direction::h_flex;
use shakmaty::Color;

use kchess_games::watch::WatchedGame;

use super::{WatchPage, label, live_badge, origin_of, player_of};
use crate::board::{BoardState, ChessBoard};
use crate::core::AppCore;
use crate::game::played::GameOrigin;
use crate::game::view;
use crate::theme::{Palette, radii};
use crate::widgets::Pressable as _;
use crate::widgets::{self, KeyboardFocus as _, Side};
use kchess_ui::icon;
use kchess_ui_board::analysis::Opening;
use kchess_ui_nav::play_layout::{LAYOUT_GAP, PANEL_MAX, PANEL_MIN, panel_style};

fn plays_variant(frame: &WatchFrame) -> bool {
    frame.variant.known().is_some()
}

fn speed_icon(speed: Speed) -> gpui_kit::component::Icon {
    match speed {
        Speed::UltraBullet => icon("rocket"),
        Speed::Bullet => icon("zap"),
        Speed::Blitz => icon("flame"),
        Speed::Rapid => icon("rabbit"),
        Speed::Classical => icon("turtle"),
        Speed::Correspondence => icon("mail"),
    }
}

pub(crate) fn result_line(frame: &WatchFrame) -> String {
    if !frame.finished {
        return text::watch::LIVE.into();
    }
    let how = frame
        .status
        .as_ref()
        .map(|status| text::said(&kchess_domain::records::games::status_label(status)))
        .unwrap_or_default();
    match frame.winner {
        Some(winner) => {
            let side = if winner == Color::White {
                text::SIDE_WHITE
            } else {
                text::SIDE_BLACK
            };
            if how.is_empty() {
                text::watch::side_won(side)
            } else {
                text::watch::side_won_how(side, how)
            }
        }
        None if how.is_empty() => text::watch::FINISHED.into(),
        None => how.clone(),
    }
}

pub(crate) fn info_line(
    frame: &WatchFrame,
    channels: &[kchess_contracts::types::TvChannel],
) -> String {
    let variant = if frame.source == WatchSource::Tv {
        frame
            .channel
            .as_deref()
            .filter(|channel| {
                !matches!(*channel, "best" | "bot" | "computer")
                    && Speed::from_key(channel).is_none()
            })
            .and_then(|channel| {
                channels
                    .iter()
                    .find(|c| c.key == channel)
                    .map(|c| text::said(&c.label))
            })
    } else {
        (frame.variant != Variant::Standard)
            .then(|| text::variant_key_named(frame.variant.as_str()).to_string())
    };
    let mut parts = Vec::new();
    if let Some(clock) = frame.clock {
        parts.push(crate::widgets::time_control(
            clock.initial / 60.,
            clock.increment,
        ));
    }
    if let Some(rated) = frame.rated {
        parts.push(
            if rated {
                text::watch::RATED
            } else {
                text::watch::CASUAL
            }
            .into(),
        );
    }
    if let Some(speed) = frame
        .speed
        .as_ref()
        .filter(|speed| !speed.as_str().is_empty())
    {
        parts.push(text::speed_text(speed.label()).to_string());
    }
    parts.extend(variant);
    parts.join(" · ")
}

fn has_lichess_profile(name: &str) -> bool {
    name != "?" && name != "Anonymous" && !name.starts_with("Stockfish level")
}

fn points(value: f64) -> String {
    let whole = value.floor();
    if value.fract() != 0. {
        if whole == 0. {
            "½".into()
        } else {
            format!("{whole}½")
        }
    } else {
        format!("{whole}")
    }
}

fn past_score(entry: &TvPastGame, side: Color) -> &'static str {
    let status = entry.status.as_ref().map(Named::known);
    match (entry.winner, status) {
        (Some(winner), _) if winner == side => "1",
        (Some(_), _) => "0",
        (None, None) => "",
        (None, Some(Some(status))) if status.in_progress() || status.aborted() => "",
        (None, Some(_)) => "½",
    }
}

fn past_result(entry: &TvPastGame) -> &'static str {
    let status = entry.status.as_ref().map(Named::known);
    match (entry.winner, status) {
        (Some(Color::White), _) => "1–0",
        (Some(_), _) => "0–1",
        (None, None) => text::watch::RESULT_PENDING.as_str(),
        (None, Some(Some(status))) if status.in_progress() => text::watch::RESULT_PENDING.as_str(),
        (None, Some(Some(status))) if status.aborted() => text::watch::ABORTED.as_str(),
        (None, Some(_)) => "½–½",
    }
}

#[derive(Debug, PartialEq)]
struct CrossRow {
    title: Option<String>,
    name: String,
    current: Option<f64>,
    all_time: f64,
}

#[derive(Debug, PartialEq)]
struct CrossRows {
    rows: [CrossRow; 2],
    games: i64,
    current_games: Option<i64>,
}

pub(crate) struct Live {
    pub game: WatchedGame,
    board: Entity<ChessBoard>,
    head_to_head: Option<(String, Crosstable)>,
    pairing: String,
    past: HashMap<String, Entity<ChessBoard>>,
}

fn placement(fen: &str) -> String {
    let board = fen.split_whitespace().next().unwrap_or_default();
    let board = board.split('[').next().unwrap_or_default();
    board
        .split('/')
        .take(8)
        .collect::<Vec<_>>()
        .join("/")
        .replace('~', "")
}

impl Live {
    pub(crate) fn new(cx: &mut App) -> Live {
        Live {
            game: WatchedGame::new(Instant::now()),
            board: cx.new(|_| {
                ChessBoard::new(BoardState::shown(
                    "8/8/8/8/8/8/8/8 w",
                    kchess_domain::variant::Variant::Standard,
                    Color::White,
                    None,
                ))
            }),
            head_to_head: None,
            pairing: String::new(),
            past: HashMap::new(),
        }
    }

    pub(crate) fn set_frame(&mut self, frame: WatchFrame, cx: &mut Context<WatchPage>) {
        let pairing = format!("{}|{}", frame.white.name, frame.black.name);
        self.game.show(frame, Instant::now());
        if pairing != self.pairing {
            self.pairing = pairing.clone();
            self.head_to_head = None;
            self.load_head_to_head(pairing, cx);
        }
        self.redraw(cx);
    }

    fn load_head_to_head(&mut self, pairing: String, cx: &mut Context<WatchPage>) {
        let (white, black) = pairing.split_once('|').unwrap_or_default();
        if !has_lichess_profile(white) || !has_lichess_profile(black) {
            return;
        }
        let call = cx.global::<AppCore>().request(calls::build(|| {
            Ok(calls::Crosstable {
                a: Username::new(white.to_string())?,
                b: Username::new(black.to_string())?,
            })
        }));
        cx.spawn(async move |this, cx| {
            if let Some(table) = call.await.warn_on_err()
                && table.nb_games > 0
            {
                this.update(cx, |page, cx| {
                    if page.live.pairing == pairing {
                        page.live.head_to_head = Some((pairing, table));
                        cx.notify();
                    }
                })
                .ok();
            }
        })
        .detach();
    }

    pub(crate) fn redraw(&mut self, cx: &mut App) {
        let Some(frame) = self.game.frame() else {
            return;
        };
        let orientation = self.game.orientation();
        let fen = frame.fen.as_str();
        let crazyhouse = frame.variant == Variant::Crazyhouse;
        let moves = self.game.moves();
        let replayed = self
            .game
            .setup()
            .map(|setup| (setup, moves.len()))
            .filter(|_| self.game.browsing() || crazyhouse)
            .map(|(setup, live)| {
                let ply = if self.game.browsing() {
                    self.game.shown_ply()
                } else {
                    live
                };
                view::board_state(&setup, moves, ply, orientation, None)
            })
            .filter(|state| self.game.browsing() || placement(&state.fen) == placement(fen));
        let state = replayed.unwrap_or_else(|| {
            let mut state = BoardState::shown(
                fen,
                frame.variant.played().unwrap_or_default(),
                orientation,
                frame.last_move.as_deref(),
            );
            if crazyhouse {
                state.pockets = None;
            }
            state
        });
        self.board
            .update(cx, |board, cx| board.set_state(state, cx));
    }

    pub(crate) fn steps(&self) -> Option<(usize, usize)> {
        self.game.frame()?;
        self.game.setup()?;
        Some((self.game.shown_ply(), self.game.end()))
    }

    pub(crate) fn go_to(&mut self, ply: usize, cx: &mut App) {
        self.game.select(ply);
        self.redraw(cx);
    }

    pub(super) fn clock(&self, color: Color) -> Option<(String, bool)> {
        let (left, running) = self.game.clock(color, Instant::now())?;
        Some((format_clock(left.as_secs_f64() * 1000.), running))
    }

    fn crosstable(&self) -> Option<CrossRows> {
        let (Some((_, table)), Some(frame)) = (&self.head_to_head, self.game.frame()) else {
            return None;
        };
        let bottom = self.game.orientation();
        let matchup = table.matchup.as_ref().filter(|today| today.nb_games > 0);
        let row = |side: Color| {
            let player = player_of(&frame.white, &frame.black, side);
            let key = player.name.to_lowercase();
            let of = |users: &BTreeMap<String, f64>| users.get(&key).copied().unwrap_or_default();
            CrossRow {
                title: player.title.clone(),
                name: player.name.clone(),
                current: matchup.map(|matchup| of(&matchup.users)),
                all_time: of(&table.users),
            }
        };
        Some(CrossRows {
            rows: [row(!bottom), row(bottom)],
            games: table.nb_games,
            current_games: matchup.map(|matchup| matchup.nb_games),
        })
    }

    pub(crate) fn past_games(&mut self, cx: &mut App, palette: &Palette) -> Option<AnyElement> {
        let previous = self.game.frame()?.previous.clone()?;
        self.past
            .retain(|id, _| previous.iter().any(|entry| entry.game_id == *id));
        if previous.is_empty() {
            return None;
        }
        let cells: Vec<AnyElement> = previous
            .iter()
            .enumerate()
            .map(|(index, entry)| {
                let id = entry.game_id.clone();
                let orientation = entry.orientation;
                let board = self
                    .past
                    .entry(id.clone())
                    .or_insert_with(|| {
                        let state = BoardState::preview(
                            &entry.fen,
                            kchess_domain::variant::Variant::Standard,
                            orientation,
                            entry.last_move.as_deref().filter(|uci| !uci.contains('@')),
                        );
                        cx.new(|_| ChessBoard::new(state))
                    })
                    .clone();
                let line = |side: Color, slot: usize| {
                    h_flex()
                        .justify_between()
                        .gap(space::S)
                        .text_size(font::SMALL)
                        .child(
                            kchess_ui_data::player_search::player_link(
                                ("watch-past-player", index * 2 + slot),
                                player_of(&entry.white, &entry.black, side).name.clone(),
                                palette.primary,
                            )
                            .child(""),
                        )
                        .child(
                            div()
                                .font_weight(FontWeight::MEDIUM)
                                .child(past_score(entry, side)),
                        )
                };
                let open = entry.clone();
                super::games::game_card(
                    ("watch-past-board", index).into(),
                    board,
                    px(190.),
                    line(!orientation, 0).into_any_element(),
                    line(orientation, 1).into_any_element(),
                    div()
                        .text_size(font::SMALL)
                        .text_color(palette.text_muted)
                        .child(past_result(entry))
                        .into_any_element(),
                    text::watch::OPEN_GAME_ON_THE_ANALYSIS_BOARD.into(),
                    move |_, window, cx| {
                        kchess_ui_board::analysis::open(
                            kchess_ui_board::analysis::Open::Exported {
                                id: open.game_id.clone(),
                                white: open.white.name.clone(),
                                black: open.black.name.clone(),
                                orientation: open.orientation,
                            },
                            window,
                            cx,
                        )
                    },
                    palette,
                )
                .into_any_element()
            })
            .collect();
        Some(
            v_flex()
                .gap(space::M)
                .child(widgets::heading(
                    text::watch::PREVIOUSLY_ON_THIS_CHANNEL,
                    palette,
                ))
                .child(h_flex().flex_wrap().gap(space::M).children(cells))
                .into_any_element(),
        )
    }
}

impl WatchPage {
    fn live_banner(&self, frame: &WatchFrame, palette: &Palette, cx: &Context<Self>) -> Div {
        let finished = frame.finished;
        let browsing = self.live.game.browsing();
        let info = info_line(frame, &self.channels);
        let banner_icon = if finished {
            icon("flag")
        } else {
            frame
                .speed
                .as_ref()
                .and_then(|speed| speed.known())
                .map(speed_icon)
                .unwrap_or_else(|| {
                    super::channel_icon(frame.channel.as_deref().unwrap_or_default())
                })
        };
        let (title, detail) = if finished {
            (result_line(frame), (!info.is_empty()).then_some(info))
        } else if info.is_empty() {
            (text::watch::LIVE_GAME.into(), None)
        } else {
            (info, None)
        };
        let action: Option<AnyElement> = if browsing {
            Some(
                Button::new("watch-back-live")
                    .small()
                    .ghost()
                    .icon(icon("radio"))
                    .label(text::watch::BACK_TO_LIVE)
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.live.game.back_to_live();
                        this.live.redraw(cx);
                        cx.notify();
                    }))
                    .into_any_element(),
            )
        } else if !finished {
            Some(live_badge(palette).into_any_element())
        } else {
            None
        };
        h_flex()
            .gap(space::S)
            .min_h(px(28.))
            .child(
                banner_icon
                    .size(px(16.))
                    .flex_none()
                    .text_color(palette.text_muted),
            )
            .child(
                v_flex()
                    .flex_1()
                    .min_w_0()
                    .child(
                        div()
                            .id("watch-title")
                            .test_support()
                            .truncate()
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(palette.highlighted)
                            .child(title),
                    )
                    .children(detail.map(|detail| {
                        div()
                            .truncate()
                            .text_size(font::SMALL)
                            .text_color(palette.text_muted)
                            .child(detail)
                    })),
            )
            .children(action)
    }

    fn moves_retry(
        &self,
        frame: &WatchFrame,
        palette: &Palette,
        cx: &Context<Self>,
    ) -> Option<AnyElement> {
        frame
            .moves_error
            .as_ref()
            .map(text::said)
            .filter(|_| frame.moves.is_none() && plays_variant(frame))
            .zip(self.target.clone())
            .map(|(error, target)| {
                widgets::retry_line(
                    "watch-moves-retry",
                    error,
                    palette.error,
                    cx.listener(move |this, _: &ClickEvent, _, cx| {
                        this.watch(target.clone(), cx);
                    }),
                )
                .id("watch-moves-error")
                .test_support()
                .px(space::S)
                .into_any_element()
            })
    }

    pub(super) fn render_live_panel(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let Some(frame) = self.live.game.frame().cloned() else {
            return div().into_any_element();
        };
        let palette = &{ *cx.global::<Palette>() };
        let board_size = self
            .layout
            .board_size_with_list(px(240.), super::HEADER, window, cx);
        let banner = self.live_banner(&frame, palette, cx);
        let head_to_head = self
            .live
            .crosstable()
            .map(|table| head_to_head(&table, palette));
        let setup = self.live.game.setup();
        let moves = self.live.game.moves();
        let sans = setup
            .as_ref()
            .map(|setup| view::sans(setup, moves))
            .unwrap_or_default();
        let empty = moves_placeholder(&frame);
        let moves_retry = self.moves_retry(&frame, palette, cx);
        let select = select_live_ply(cx.entity().downgrade());
        let flip = flip_live(cx.entity().downgrade());
        widgets::side_panel(palette)
            .h(self.layout.panel_height(board_size))
            .flex_1()
            .min_w(PANEL_MIN)
            .max_w(PANEL_MAX)
            .child(banner)
            .children(head_to_head)
            .child(
                div()
                    .flex_1()
                    .min_h(px(120.))
                    .child(moves_retry.unwrap_or_else(|| {
                        widgets::moves_list(
                            "watch-moves",
                            widgets::MoveSheet {
                                sans: &sans,
                                shown: self.live.game.shown_ply(),
                                first: setup.as_ref().map(view::first_move).unwrap_or_default(),
                            },
                            empty,
                            select.clone(),
                            crate::notation::figurine(cx),
                            palette,
                        )
                        .into_any_element()
                    })),
            )
            .children(behind_hint(self.live.game.behind(), palette))
            .children(self.chat_section(palette))
            .child(widgets::move_controls(
                self.live.game.shown_ply(),
                self.live.game.end(),
                select,
                widgets::TurnButton::Flip(flip),
            ))
            .when(frame.source == WatchSource::Game, |panel| {
                panel.child(widgets::hint(
                    text::watch::MOVES_SHOWN_WITH_LICHESSS_ANTI_CHEAT,
                    palette,
                ))
            })
            .child(live_actions(&frame, palette, cx))
            .into_any_element()
    }

    pub(super) fn render_live_list(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let palette = *cx.global::<Palette>();
        let list = match self.tab {
            super::Tab::Friends => self.friends_list(cx, &palette),
            super::Tab::Streamers => self.streamers_list(cx, &palette),
            super::Tab::Simuls => self.simuls_list(cx, &palette),
            _ => self.channel_list(cx, &palette),
        };
        if self.live.game.frame().is_none() || self.layout.is_stacked() {
            return list.into_any_element();
        }
        let board_size = self
            .layout
            .board_size_with_list(px(240.), super::HEADER, window, cx);
        list.h(self.layout.panel_height_px(board_size))
            .into_any_element()
    }

    pub(super) fn render_live_face(&mut self, color: Color, cx: &mut Context<Self>) -> AnyElement {
        let palette = *cx.global::<Palette>();
        let shown = self.live.clock(color);
        match shown {
            Some((text, running)) => {
                widgets::clock(color, text.into(), running, &palette).into_any_element()
            }
            None => div().into_any_element(),
        }
    }

    fn live_empty(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
        palette: &Palette,
    ) -> AnyElement {
        let list = self.render_live_list(window, cx);
        h_flex()
            .items_start()
            .gap(LAYOUT_GAP)
            .child(list)
            .child(widgets::card(palette).flex_1().child(widgets::empty_state(
                icon("tv"),
                placeholder(self.target.is_some(), self.live.game.phase()),
                text::watch::A_GAME_SHOWN_HERE_FOLLOWS_THE,
                palette,
            )))
            .into_any_element()
    }

    pub(super) fn live_layout(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
        palette: &Palette,
    ) -> AnyElement {
        let Some(frame) = self.live.game.frame().cloned() else {
            return self.live_empty(window, cx, palette);
        };
        let set = crate::settings::frontend(cx).piece_set.clone();
        let orientation = self.live.game.orientation();
        let fen = frame.fen.clone();
        let crazyhouse = frame.variant == Variant::Crazyhouse;
        let turn = kchess_domain::rules::fen_turn(&frame.fen);
        let finished = frame.finished;
        let mut pockets = [
            crate::board::pocket(&self.live.board, Color::White, cx),
            crate::board::pocket(&self.live.board, Color::Black, cx),
        ];
        let mut line = |color: Color, index: usize| {
            let player = player_of(&frame.white, &frame.black, color);
            let name = player.name.clone();
            let shown = label(player);
            let identity = h_flex()
                .gap(space::S)
                .child(widgets::avatar(
                    icon("user"),
                    if color == Color::White {
                        Side::White
                    } else {
                        Side::Black
                    },
                    turn == color && !finished,
                    palette,
                ))
                .child(player_name(index, &name, shown, palette))
                .children(
                    pockets[usize::from(color == Color::Black)]
                        .take()
                        .or_else(|| {
                            (!crazyhouse)
                                .then(|| {
                                    widgets::material(&fen, color == Color::White, &set, palette)
                                })
                                .flatten()
                        }),
                );
            let ix = usize::from(color == Color::Black);
            let clock = self
                .live
                .clock(color)
                .map(|_| self.live_faces[ix].clone().into_any_element());
            widgets::player_line(identity, None, clock)
        };
        let board_size = self
            .layout
            .board_size_with_list(px(240.), super::HEADER, window, cx);
        let board_column = v_flex()
            .w(board_size)
            .flex_none()
            .gap(widgets::STACK_GAP)
            .child(line(!orientation, 0))
            .child(crate::board::resizable(&self.live.board))
            .child(line(orientation, 1));
        let board_column = crate::game::surface::wheel(board_column, cx);

        let panel = if self.layout.is_stacked() {
            self.render_live_panel(window, cx)
        } else {
            self.live_panel
                .clone()
                .cached(panel_style(
                    self.layout.panel_height_px(board_size),
                    PANEL_MAX,
                ))
                .into_any_element()
        };
        if self.layout.is_stacked() {
            let list = self.render_live_list(window, cx);
            let column = |child: AnyElement| div().w(board_size).max_w_full().child(child);
            return v_flex()
                .items_center()
                .gap(LAYOUT_GAP)
                .child(board_column)
                .child(column(panel))
                .child(column(list))
                .into_any_element();
        }
        let list = self.live_list.clone().cached(StyleRefinement {
            flex_shrink: Some(0.),
            size: SizeRefinement {
                width: Some(px(240.).into()),
                height: Some(self.layout.panel_height_px(board_size).into()),
            },
            ..StyleRefinement::default()
        });
        h_flex()
            .items_start()
            .justify_center()
            .gap(LAYOUT_GAP)
            .child(list)
            .child(board_column)
            .child(panel)
            .into_any_element()
    }

    pub(crate) fn actions(&self) -> Vec<Action> {
        if self.tab == super::Tab::Broadcasts {
            return if self.broadcasts.current().is_some() {
                vec![Action::Flip, Action::AllBoards, Action::Analyse]
            } else {
                Vec::new()
            };
        }
        let Some(frame) = self.live.game.frame() else {
            return Vec::new();
        };
        let mut actions = vec![Action::Flip];
        if plays_variant(frame) {
            actions.push(Action::Analyse);
        }
        actions.push(Action::Stop);
        actions
    }

    pub(crate) fn act(&mut self, action: Action, window: &mut Window, cx: &mut Context<Self>) {
        if !self.actions().contains(&action) {
            return;
        }
        let broadcast = self.tab == super::Tab::Broadcasts;
        match action {
            Action::Flip if broadcast => {
                self.broadcasts.orientation = !self.broadcasts.orientation;
                self.broadcasts.redraw(cx);
                cx.notify();
            }
            Action::Flip => {
                self.live.game.flip();
                self.live.redraw(cx);
                cx.notify();
            }
            Action::AllBoards => self.all_boards(cx),
            Action::Analyse if broadcast => self.analyse_broadcast(window, cx),
            Action::Analyse => self.analyse(window, cx),
            Action::Stop => self.stop(cx),
        }
    }

    fn analyse(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(frame) = self.live.game.frame().cloned() else {
            return;
        };
        let orientation = self.live.game.orientation();
        let origin = GameOrigin {
            game_id: Some(frame.game_id.clone()),
            ..origin_of(&frame.white, &frame.black)
        };
        if let Some(setup) = self
            .live
            .game
            .setup()
            .filter(|_| self.live.game.behind() == 0)
        {
            let pgn = kchess_domain::pgn::setup_pgn(
                setup.variant,
                &setup.fen,
                self.live.game.moves(),
                &[
                    (text::SIDE_WHITE.as_str(), &frame.white.name),
                    (text::SIDE_BLACK.as_str(), &frame.black.name),
                ],
            );
            if let Ok(pgn) = pgn {
                let ply = self.live.game.shown_ply();
                window.defer(cx, move |window, cx| {
                    kchess_ui_board::analysis::open(
                        kchess_ui_board::analysis::Open::Pgn {
                            pgn,
                            opening: Opening {
                                ply,
                                orientation: Some(orientation),
                                origin: Some(origin.clone()),
                                review: false,
                            },
                            unreadable: false,
                        },
                        window,
                        cx,
                    );
                });
                return;
            }
        }
        window.defer(cx, move |window, cx| {
            kchess_ui_board::analysis::open(
                kchess_ui_board::analysis::Open::Exported {
                    id: frame.game_id.clone(),
                    white: frame.white.name,
                    black: frame.black.name,
                    orientation,
                },
                window,
                cx,
            );
        });
    }
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Action {
    Flip,
    AllBoards,
    Analyse,
    Stop,
}

fn moves_placeholder(frame: &WatchFrame) -> SharedString {
    if frame.source != WatchSource::Tv {
        text::watch::LICHESS_DOES_NOT_SEND_THIS_GAMES.text()
    } else if let Some(error) = &frame.moves_error {
        text::said(error).into()
    } else {
        text::watch::LOADING_MOVES.text()
    }
}

fn behind_hint(behind: u32, palette: &Palette) -> Option<AnyElement> {
    let text = match behind {
        0 => return None,
        1 => text::watch::THE_LAST_MOVE_SHOWS_AFTER_THE.text(),
        n => text::watch::the_last_moves_show_after_the(n).into(),
    };
    Some(
        widgets::hint(text, palette)
            .id("watch-moves-behind")
            .test_support()
            .px(space::S)
            .into_any_element(),
    )
}

fn placeholder(target: bool, phase: Option<WatchPhase>) -> &'static str {
    match (target, phase) {
        (false, _) => text::watch::PICK_SOMETHING_TO_WATCH.as_str(),
        (true, Some(WatchPhase::Error)) => text::watch::NOT_CONNECTED.as_str(),
        (true, _) => text::watch::CONNECTING.as_str(),
    }
}

fn head_to_head(table: &CrossRows, palette: &Palette) -> impl IntoElement + use<> {
    let games = |count: i64| text::games_count(text::Count::of(count as f64));
    let current_tip: Option<SharedString> = table
        .current_games
        .map(|count| text::watch::this_match(games(count)).into());
    let all_tip: SharedString = text::watch::all_time(games(table.games)).into();
    let [top, bottom] = &table.rows;
    let rows =
        [(top, bottom), (bottom, top)]
            .into_iter()
            .enumerate()
            .map(|(index, (row, other))| {
                h2h_row(index, (row, other), (&current_tip, &all_tip), palette)
            });
    v_flex()
        .id("watch-h2h")
        .test_support()
        .rounded(radii::BOX)
        .overflow_hidden()
        .border_1()
        .border_color(palette.border)
        .bg(palette.bg)
        .text_size(font::BODY)
        .font_features(widgets::tabular())
        .children(rows.collect::<Vec<_>>())
}

fn h2h_row(
    index: usize,
    (row, other): (&CrossRow, &CrossRow),
    (current_tip, all_tip): (&Option<SharedString>, &SharedString),
    palette: &Palette,
) -> impl IntoElement + use<> {
    let lead = |mine: f64, theirs: f64| {
        if mine > theirs {
            palette.win
        } else if mine < theirs {
            palette.loss
        } else {
            palette.text
        }
    };
    h_flex()
        .id(("watch-h2h-row", index))
        .test_support()
        .aria_label({
            let player = match row.title.as_deref() {
                Some(title) => format!("{title} {}", row.name),
                None => row.name.clone(),
            };
            match row.current {
                Some(current) => {
                    text::watch::head_to_head_match(&player, points(current), points(row.all_time))
                }
                None => text::watch::head_to_head(&player, points(row.all_time)),
            }
        })
        .h(px(28.))
        .gap(space::S_NUDGE)
        .child(
            h_flex()
                .flex_1()
                .min_w_0()
                .gap(space::XS)
                .px(space::M_NUDGE)
                .children(row.title.clone().map(|title| {
                    div()
                        .flex_none()
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(palette.warning)
                        .child(title)
                }))
                .child(div().min_w_0().truncate().child(row.name.clone())),
        )
        .children(row.current.zip(other.current).map(|(mine, theirs)| {
            div()
                .id(("watch-h2h-current", index))
                .w(px(40.))
                .h_full()
                .flex()
                .items_center()
                .justify_center()
                .bg(crate::theme::tint(
                    palette.info,
                    kchess_ui::theme::Tint::Light,
                ))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(lead(mine, theirs))
                .when_some(current_tip.clone(), |cell, tip| {
                    cell.tooltip(move |window, cx| {
                        gpui_kit::component::tooltip::Tooltip::new(tip.clone()).build(window, cx)
                    })
                })
                .child(points(mine))
        }))
        .child({
            let tip = all_tip.clone();
            div()
                .id(("watch-h2h-all", index))
                .w(px(48.))
                .pad_end(space::M_NUDGE)
                .text_align_end()
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(lead(row.all_time, other.all_time))
                .tooltip(move |window, cx| {
                    gpui_kit::component::tooltip::Tooltip::new(tip.clone()).build(window, cx)
                })
                .child(points(row.all_time))
        })
}

fn select_live_ply(
    page: WeakEntity<WatchPage>,
) -> impl Fn(usize, &mut Window, &mut App) + Clone + 'static {
    move |ply: usize, _: &mut Window, cx: &mut App| {
        page.update(cx, |page, cx| {
            page.live.game.select(ply);
            page.live.redraw(cx);
            cx.notify();
        })
        .ok();
    }
}

fn flip_live(flip_page: WeakEntity<WatchPage>) -> widgets::ClickHandler {
    Box::new(move |_, _, cx| {
        flip_page
            .update(cx, |page, cx| {
                page.live.game.flip();
                page.live.redraw(cx);
                cx.notify();
            })
            .ok();
    })
}

fn live_actions(frame: &WatchFrame, palette: &Palette, cx: &Context<WatchPage>) -> Div {
    widgets::panel_actions(
        false,
        [
            Button::new("watch-analyse")
                .outline()
                .w_full()
                .icon(icon("microscope"))
                .label(text::watch::ANALYSE)
                .disabled(!plays_variant(frame))
                .on_click(cx.listener(|this, _, window, cx| this.analyse(window, cx)))
                .into_any_element()
                .into(),
            Button::new("watch-stop")
                .outline()
                .w_full()
                .icon(icon("square"))
                .label(text::watch::STOP)
                .on_click(cx.listener(|this, _, _, cx| this.stop(cx)))
                .into_any_element()
                .into(),
        ],
    )
    .pt(space::M)
    .border_t_1()
    .border_color(palette.border)
}

fn player_name(index: usize, name: &str, shown: String, palette: &Palette) -> AnyElement {
    if has_lichess_profile(name) {
        let link = name.to_string();
        div()
            .id(("watch-player", index))
            .test_support()
            .role(Role::Link)
            .keyboard_focus(palette.primary)
            .aria_label(name.to_string())
            .cursor_pointer()
            .pressable_link()
            .on_click(move |_, window, cx| {
                kchess_ui_data::player_search::open_player(&link, window, cx)
            })
            .child(shown)
            .into_any_element()
    } else {
        widgets::spoken_as(("watch-player-name", index), shown).into_any_element()
    }
}
