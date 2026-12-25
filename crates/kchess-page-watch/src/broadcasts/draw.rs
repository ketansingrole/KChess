use super::tour::TourTab;
use super::{CELL_MIN, Clocks, GRID_GAP, grid_evaluations, result_text, setup_of};
use crate::game::tree::format_eval;
use crate::game::view;
use crate::prefs::ViewPreference;
use crate::theme::{Palette, radii};
use crate::widgets::Pressable as _;
use crate::widgets::{self, KeyboardFocus as _, Side, Tone};
use crate::{WatchPage, label, origin_of, player_of};
use gpui_kit::component::button::Button;
use gpui_kit::component::select::Select;
use gpui_kit::component::{Sizable as _, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use kchess_contracts::types::BroadcastGame;
use kchess_domain::training::clock::format_clock;
use kchess_ui::direction::LogicalEdges as _;
use kchess_ui::direction::h_flex;
use kchess_ui::icon;
use kchess_ui::space;
use kchess_ui::text;
use kchess_ui::theme::font;
use kchess_ui::theme::font::TextRole as _;
use kchess_ui_board::analysis::Opening;
use kchess_ui_nav::play_layout::{LAYOUT_GAP, PANEL_MAX, PANEL_MIN, side_padding};
use shakmaty::Color;

impl WatchPage {
    pub(crate) fn broadcasts_toolbar(
        &self,
        cx: &mut Context<Self>,
        palette: &Palette,
    ) -> Option<AnyElement> {
        let tour = self.broadcasts.tour.as_ref()?;
        let rounds = tour.rounds.len();
        Some(
            h_flex()
                .gap(space::S)
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        .text_label()
                        .text_color(palette.highlighted)
                        .child(tour.name.clone()),
                )
                .when(self.broadcasts.current().is_none(), |bar| {
                    let allowed = crate::broadcast_engine::assistance(cx);
                    bar.child(
                        widgets::labelled_switch(
                            "broadcast-grid-evaluations",
                            text::watch::EVALUATION_BARS,
                            crate::prefs::get(cx)
                                .broadcast_grid_evaluations
                                .unwrap_or(true),
                            !self.broadcasts.engine_ready() || !allowed,
                            cx.listener(|this, on: &bool, _, cx| {
                                crate::prefs::set(
                                    cx,
                                    ViewPreference::BroadcastGridEvaluations(Some(*on)),
                                );
                                this.engine_changed(cx);
                            }),
                        )
                        .text_size(font::BODY),
                    )
                })
                .child(
                    div().w(px(190.)).child(
                        Select::new(&self.broadcasts.round_select)
                            .small()
                            .accessibility_label(text::watch::ROUND)
                            .placeholder(if rounds > 0 {
                                text::watch::CHOOSE_A_ROUND
                            } else {
                                text::watch::NO_ROUNDS_YET
                            }),
                    ),
                )
                .child(self.round_alerts(tour, cx))
                .children(self.tour_menu(cx))
                .into_any_element(),
        )
    }

    fn board_cell(
        &mut self,
        index: usize,
        game: &BroadcastGame,
        cell_width: Pixels,
        grid_evaluations: bool,
        palette: &Palette,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let board = self.broadcasts.preview(game, cx);
        let id = game.id.clone();
        let ongoing = game.ongoing;
        let result = game.result;
        let estimate = grid_evaluations.then(|| self.broadcasts.grid_evaluation(game));
        let name = |side: Color| {
            div()
                .text_size(font::SMALL)
                .truncate()
                .child(label(player_of(&game.white, &game.black, side)))
        };
        v_flex()
            .id(("broadcast-cell", index))
            .test_support()
            .role(Role::Button)
            .keyboard_focus(palette.primary)
            .aria_label(format!("{} – {}", label(&game.white), label(&game.black)))
            .gap(space::XS)
            .p(space::S)
            .w(cell_width)
            .flex_none()
            .rounded(radii::BOX)
            .border_1()
            .border_color(palette.border)
            .bg(palette.elevated)
            .cursor_pointer()
            .pressable_card(palette)
            .on_click(cx.listener(move |this, _, _, cx| {
                this.broadcasts.select_game(id.clone(), cx);
                this.engine_changed(cx);
            }))
            .child(name(Color::Black))
            .child(
                h_flex()
                    .w_full()
                    .h(square_board_height(cell_width, estimate.is_some()))
                    .gap(space::S)
                    .when_some(estimate.clone(), |row, (line, _)| {
                        row.child(
                            crate::engine_view::eval_bar(
                                line.as_ref(),
                                Color::White,
                                (!ongoing).then_some(result),
                            )
                            .w(px(8.)),
                        )
                    })
                    .child(div().flex_1().h_full().child(board)),
            )
            .child(name(Color::White))
            .child(
                h_flex()
                    .justify_between()
                    .text_size(font::SMALL)
                    .text_color(palette.text_muted)
                    .child(if ongoing {
                        text::watch::LIVE.to_string()
                    } else {
                        result.to_string()
                    })
                    .when_some(estimate.filter(|_| ongoing), |status, estimate| {
                        status.child(cell_eval(index, estimate))
                    }),
            )
            .into_any_element()
    }

    pub(crate) fn broadcasts_body(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
        palette: &Palette,
    ) -> AnyElement {
        if self.broadcasts.tour.is_none() {
            return self.directory(window, cx, palette);
        }
        if self.broadcasts.current().is_some() {
            return self.broadcast_game(window, cx, palette);
        }
        let tab_bar = self.tour_tab_bar(cx, palette);
        if self.broadcasts.tabs.tab != TourTab::Boards {
            return v_flex()
                .gap(space::M)
                .child(tab_bar)
                .child(self.tour_tab_body(cx, palette))
                .into_any_element();
        }
        let games = self.broadcasts.games.clone();
        let grid_evaluations = grid_evaluations(cx);
        let width = self.layout.width(window) - side_padding(window) * 2.;
        let (count, cell_width) = widgets::columns(width, CELL_MIN, GRID_GAP);
        let cells: Vec<AnyElement> = games
            .iter()
            .enumerate()
            .map(|(index, game)| {
                self.board_cell(index, game, cell_width, grid_evaluations, palette, cx)
            })
            .collect();
        v_flex()
            .gap(space::M)
            .child(tab_bar)
            .when(self.broadcasts.ended && games.is_empty(), |body| {
                body.child(widgets::hint(
                    text::watch::NO_GAMES_IN_THIS_ROUND_YET,
                    palette,
                ))
            })
            .children(widgets::rows(cells, count, GRID_GAP))
            .into_any_element()
    }

    fn broadcast_game(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
        palette: &Palette,
    ) -> AnyElement {
        let broadcasts = &self.broadcasts;
        let Some(game) = broadcasts.current().cloned() else {
            return div().into_any_element();
        };
        let set = crate::settings::frontend(cx).piece_set.clone();
        let orientation = broadcasts.orientation;
        let moves = game.moves.clone();
        let ply = broadcasts.shown_ply();
        let setup = setup_of(&game);
        let fen = if ply < moves.len() {
            view::position_at(&setup, &moves, ply)
                .as_ref()
                .map(kchess_domain::rules::make_fen)
                .unwrap_or_default()
        } else {
            game.fen.clone()
        };
        let clocks = broadcasts.clocks.get(&game.id).copied();
        let line = |color: Color| player_line(&game, color, clocks, &fen, &set, palette);
        let bar_room = crate::engine_view::EVAL_BAR + px(8.);
        let board_size = self
            .layout
            .board_size_in(bar_room, crate::HEADER, window, cx);
        let eval_bar = self.broadcast_eval_bar(cx);
        let board_column = v_flex()
            .w(board_size + bar_room)
            .flex_none()
            .gap(widgets::STACK_GAP)
            .child(div().pad_start(bar_room).child(line(!orientation)))
            .child(
                h_flex()
                    .h(board_size)
                    .items_stretch()
                    .gap(space::S)
                    .map(|row| match eval_bar {
                        Some(bar) => row.child(bar),
                        None => row.pad_start(bar_room),
                    })
                    .child(
                        div()
                            .size(board_size)
                            .child(crate::board::cached(&broadcasts.board)),
                    ),
            )
            .child(div().pad_start(bar_room).child(line(orientation)));
        let board_column = crate::game::surface::wheel(board_column, cx);
        let sans = view::sans(&setup, &moves);
        let select = select_ply(cx.entity().downgrade());
        let flip = flip_board(cx.entity().downgrade());
        let ongoing = game.ongoing;
        let banner = h_flex().gap(space::S).child(div().flex_1().min_w_0().child(
            widgets::StatusBanner::new(
                Tone::Plain,
                if ongoing { icon("radio") } else { icon("flag") },
                result_text(&game).into(),
            ),
        ));
        let panel = widgets::side_panel(palette)
            .h(self.layout.panel_height(board_size))
            .flex_1()
            .min_w(PANEL_MIN)
            .max_w(PANEL_MAX)
            .child(self.broadcast_engine_panel(cx, palette))
            .child(banner)
            .child(div().flex_1().min_h(px(120.)).child(widgets::moves_list(
                "broadcast-moves",
                widgets::MoveSheet {
                    sans: &sans,
                    shown: ply,
                    first: view::first_move(&setup),
                },
                text::watch::NO_MOVES_YET.into(),
                select.clone(),
                crate::notation::figurine(cx),
                palette,
            )))
            .child(widgets::move_controls(
                ply,
                moves.len(),
                select,
                widgets::TurnButton::Flip(flip),
            ))
            .child(game_actions(&game, ply, orientation, palette, cx));
        if self.layout.is_stacked() {
            return v_flex()
                .items_center()
                .gap(LAYOUT_GAP)
                .child(board_column)
                .child(div().w(board_size).max_w_full().child(panel))
                .into_any_element();
        }
        h_flex()
            .items_start()
            .justify_center()
            .gap(LAYOUT_GAP)
            .child(board_column)
            .child(panel)
            .into_any_element()
    }
}

fn square_board_height(cell_width: Pixels, eval_bar_shown: bool) -> Pixels {
    let cell_padding = space::S * 2.;
    let eval_bar_room = if eval_bar_shown {
        px(8.) + space::S
    } else {
        px(0.)
    };
    cell_width - cell_padding - eval_bar_room
}

pub(super) fn analyse_board(
    pgn: String,
    ply: usize,
    orientation: Color,
    origin: crate::game::played::GameOrigin,
    window: &mut Window,
    cx: &mut App,
) {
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
}

fn cell_eval(
    index: usize,
    (line, unavailable): (Option<kchess_contracts::types::EngineLine>, bool),
) -> impl IntoElement + use<> {
    let (text, tip) = match (&line, unavailable) {
        (_, true) => (
            "—".to_string(),
            text::watch::EVALUATION_UNAVAILABLE.to_string(),
        ),
        (Some(line), _) => (
            format_eval(Some(line)),
            text::watch::stockfish_depth(&line.depth),
        ),
        (None, _) => (
            format_eval(None),
            text::watch::WAITING_FOR_EVALUATION.to_string(),
        ),
    };
    div()
        .id(("broadcast-cell-eval", index))
        .test_support()
        .tooltip(move |window, cx| {
            gpui_kit::component::tooltip::Tooltip::new(tip.clone()).build(window, cx)
        })
        .child(text)
}

fn player_line(
    game: &BroadcastGame,
    color: Color,
    clocks: Option<Clocks>,
    fen: &str,
    set: &str,
    palette: &Palette,
) -> impl IntoElement + use<> {
    let player = player_of(&game.white, &game.black, color);
    let running = clocks.is_some_and(|clocks| clocks.ticking == Some(color));
    let clock = clocks
        .and_then(|clocks| clocks.remaining(color))
        .map(format_clock);
    widgets::player_line(
        h_flex()
            .gap(space::S)
            .child(widgets::avatar(
                icon("user"),
                if color == Color::White {
                    Side::White
                } else {
                    Side::Black
                },
                running,
                palette,
            ))
            .child(widgets::spoken_as(
                ("player-name", usize::from(color == Color::Black)),
                label(player),
            ))
            .children(widgets::material(fen, color == Color::White, set, palette)),
        None,
        clock.map(|text| widgets::clock(color, text.into(), running, palette).into_any_element()),
    )
}

fn game_actions(
    game: &BroadcastGame,
    ply: usize,
    orientation: Color,
    palette: &Palette,
    cx: &Context<WatchPage>,
) -> Div {
    let pgn = game.pgn.clone();
    let origin = origin_of(&game.white, &game.black);
    h_flex()
        .gap(space::S)
        .pt(space::M)
        .border_t_1()
        .border_color(palette.border)
        .child(
            Button::new("broadcast-all")
                .outline()
                .icon(icon("layout-grid"))
                .label(text::watch::ALL_BOARDS)
                .on_click(cx.listener(|this, _, _, cx| this.all_boards(cx))),
        )
        .child(
            Button::new("broadcast-analyse")
                .outline()
                .icon(icon("microscope"))
                .label(text::watch::ANALYSE)
                .on_click(move |_, window, cx| {
                    analyse_board(pgn.clone(), ply, orientation, origin.clone(), window, cx)
                }),
        )
}

fn select_ply(
    page: WeakEntity<WatchPage>,
) -> impl Fn(usize, &mut Window, &mut App) + Clone + 'static {
    move |ply: usize, _: &mut Window, cx: &mut App| {
        page.update(cx, |page, cx| {
            let count = page.broadcasts.current().map_or(0, |game| game.moves.len());
            page.broadcasts.return_to_game();
            page.broadcasts.ply = (ply < count).then_some(ply);
            page.engine_changed(cx);
        })
        .ok();
    }
}

fn flip_board(flip_page: WeakEntity<WatchPage>) -> widgets::ClickHandler {
    Box::new(move |_, _, cx| {
        flip_page
            .update(cx, |page, cx| {
                page.broadcasts.orientation = !page.broadcasts.orientation;
                page.broadcasts.redraw(cx);
                cx.notify();
            })
            .ok();
    })
}
