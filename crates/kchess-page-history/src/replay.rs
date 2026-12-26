use gpui_kit::component::v_flex;
use gpui_kit::*;
use kchess_domain::variant::Setup;
use kchess_ui::direction::h_flex;
use kchess_ui::space;
use kchess_ui::text;
use shakmaty::{Color, Position as _};

use crate::widgets;
use kchess_ui::icon;
use kchess_ui::theme::Palette;
use kchess_ui_app::settings;
use kchess_ui_board::board::{self, ChessBoard};
use kchess_ui_board::game::surface::{self, Steps};
use kchess_ui_board::game::view;
use kchess_ui_board::{FlipBoard, notation};
use kchess_ui_nav::play_layout::{PANEL_MAX, PANEL_MIN, PlayLayout};

pub(crate) struct GameReplay {
    setup: Setup,
    moves: Vec<String>,
    sans: Vec<String>,
    ply: usize,
    orientation: Color,
    flipped: bool,
    player: SharedString,
    opponent: SharedString,
    board: Entity<ChessBoard>,
    layout: PlayLayout,
    focus: FocusHandle,
    wheel: view::Wheel,
}

impl Focusable for GameReplay {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl GameReplay {
    pub(crate) fn new(
        setup: Setup,
        moves: Vec<String>,
        orientation: Color,
        player: impl Into<SharedString>,
        opponent: impl Into<SharedString>,
        cx: &mut Context<Self>,
    ) -> GameReplay {
        let sans = view::sans(&setup, &moves);
        let ply = moves.len();
        let board =
            cx.new(|_| ChessBoard::new(view::board_state(&setup, &moves, ply, orientation, None)));
        GameReplay {
            setup,
            moves,
            sans,
            ply,
            orientation,
            flipped: false,
            player: player.into(),
            opponent: opponent.into(),
            board,
            layout: PlayLayout::new(cx),
            focus: cx.focus_handle(),
            wheel: Default::default(),
        }
    }

    fn shown_orientation(&self) -> Color {
        if self.flipped {
            !self.orientation
        } else {
            self.orientation
        }
    }

    pub(crate) fn ply(&self) -> usize {
        self.ply
    }

    fn show(&mut self, ply: usize, cx: &mut Context<Self>) {
        self.ply = ply.min(self.moves.len());
        self.redraw(cx);
    }

    fn flip(&mut self, cx: &mut Context<Self>) {
        self.flipped = !self.flipped;
        self.redraw(cx);
    }

    fn redraw(&mut self, cx: &mut Context<Self>) {
        let state = view::board_state(
            &self.setup,
            &self.moves,
            self.ply,
            self.shown_orientation(),
            None,
        );
        self.board
            .update(cx, |board, cx| board.set_state(state, cx));
        cx.notify();
    }
}

impl Steps for GameReplay {
    fn steps(&self, _: &App) -> Option<(usize, usize)> {
        Some((self.ply, self.moves.len()))
    }

    fn step_to(&mut self, ply: usize, _: &mut Window, cx: &mut Context<Self>) {
        self.show(ply, cx);
    }

    fn wheel(&mut self) -> &mut view::Wheel {
        &mut self.wheel
    }
}

impl GameReplay {
    fn moves_list(
        &self,
        select: impl Fn(usize, &mut Window, &mut App) + Clone + 'static,
        palette: &Palette,
        cx: &App,
    ) -> widgets::MovesList {
        widgets::moves_list(
            "replay-moves",
            widgets::MoveSheet {
                sans: &self.sans,
                shown: self.ply,
                first: view::first_move(&self.setup),
            },
            text::history::NO_MOVES_TO_REVIEW.into(),
            select,
            notation::figurine(cx),
            palette,
        )
        .game(&self.setup, &self.moves, self.orientation)
    }
}

impl Render for GameReplay {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let palette = *cx.global::<Palette>();
        let set = settings::frontend(cx).piece_set.clone();
        let position = view::position_at(&self.setup, &self.moves, self.ply);
        let fen = position
            .as_ref()
            .map(kchess_domain::rules::make_fen)
            .unwrap_or_default();
        let turn = view::turn(position.as_ref());
        let over = position
            .as_ref()
            .is_some_and(|position| position.is_game_over());
        let orientation = self.shown_orientation();
        let name_of_side = |color: Color| {
            if color == self.orientation {
                self.player.clone()
            } else {
                self.opponent.clone()
            }
        };
        let mut pockets = [
            board::pocket(&self.board, Color::White, cx),
            board::pocket(&self.board, Color::Black, cx),
        ];
        let mut line =
            |color: Color| {
                widgets::player_line(
                    h_flex()
                        .gap(space::S)
                        .child(widgets::avatar(
                            icon("user"),
                            color,
                            turn == color && !over,
                            &palette,
                        ))
                        .child(widgets::spoken_as(
                            ("player-name", usize::from(color == Color::Black)),
                            name_of_side(color),
                        ))
                        .children(pockets[usize::from(color == Color::Black)].take().or_else(
                            || widgets::material(&fen, color == Color::White, &set, &palette),
                        )),
                    None,
                    None,
                )
            };
        let board_size = self.layout.board_size(window, cx);
        let board_column = v_flex()
            .w(board_size)
            .flex_none()
            .gap(widgets::STACK_GAP)
            .child(line(!orientation))
            .child(board::resizable(&self.board))
            .child(line(orientation));
        let board_column = surface::wheel(board_column, cx);

        let page = cx.entity().downgrade();
        let select = move |ply: usize, _: &mut Window, cx: &mut App| {
            page.update(cx, |page, cx| page.show(ply, cx)).ok();
        };
        let flip_page = cx.entity().downgrade();
        let flip: widgets::ClickHandler = Box::new(move |_, _, cx| {
            flip_page.update(cx, |page, cx| page.flip(cx)).ok();
        });
        let count = self.moves.len().div_ceil(2);
        let panel = widgets::side_panel(&palette)
            .h(self.layout.panel_height(board_size))
            .flex_1()
            .min_w(PANEL_MIN)
            .max_w(PANEL_MAX)
            .child(widgets::section_title(
                text::history::MOVES.as_str(),
                (!self.moves.is_empty())
                    .then(|| text::history::moves_count(text::Count::of(count as f64))),
                &palette,
            ))
            .child(div().flex_1().min_h(px(120.)).child(self.moves_list(
                select.clone(),
                &palette,
                cx,
            )))
            .child(widgets::move_controls(
                self.ply,
                self.moves.len(),
                select,
                widgets::TurnButton::Flip(flip),
            ));
        surface::keys(div().size_full(), &self.focus, cx)
            .on_action(cx.listener(|this, _: &FlipBoard, _, cx| this.flip(cx)))
            .child(
                self.layout
                    .render("replay", board_column, panel, window, cx),
            )
    }
}
