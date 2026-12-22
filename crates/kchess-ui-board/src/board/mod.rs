mod input;
mod keyboard;
pub mod looks;
mod paint;
mod pocket;
mod premove;
pub(crate) mod previews;
pub(crate) mod size;
mod state;
mod view;

pub use input::Drawn;
use paint::{Frame, check_rings, paint_frame};
pub use previews::Previews;
pub use state::*;

pub use pocket::{PieceGhost, pocket};
pub use size::resizable;

use std::cell::Cell;
use std::collections::HashMap;
use std::rc::Rc;

use gpui_kit::base::TestSupportExt as _;
use gpui_kit::component::ActiveTheme as _;
use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use kchess_contracts::types::{CoordinateMode, PromotionMode};
use shakmaty::variant::VariantPosition;
use shakmaty::{Board, ByColor, ByRole, Color, File, Piece, Position as _, Rank, Role, Square};

use crate::settings::SettingsHandle;
use crate::theme::radii;

const OUTSIDE_GUTTER: Pixels = px(16.);
const DRAG_THRESHOLD: Pixels = px(3.);

struct Drag {
    from: Square,
    piece: Piece,
    position: Point<Pixels>,
    start: Point<Pixels>,
    moved: bool,
    again: bool,
    left: bool,
}

struct Animation {
    moves: Vec<(Piece, Square, Square)>,
    fadings: Vec<(Piece, Square)>,
    start: std::time::Instant,
    duration: std::time::Duration,
}

impl Animation {
    fn ended(&self, now: std::time::Instant) -> bool {
        now.saturating_duration_since(self.start) >= self.duration
    }

    fn progress(&self, now: std::time::Instant) -> f32 {
        let elapsed = now.saturating_duration_since(self.start);
        let t = (elapsed.as_secs_f32() / self.duration.as_secs_f32()).min(1.);
        if t < 0.5 {
            4. * t * t * t
        } else {
            (t - 1.) * (2. * t - 2.) * (2. * t - 2.) + 1.
        }
    }
}

fn slides_now(duration_ms: f64, reduce_motion: bool, running: bool, flipped: bool) -> bool {
    duration_ms > 0. && !reduce_motion && !running && !flipped
}

fn slides(old: &Board, new: &Board) -> Vec<(Piece, Square, Square)> {
    let left: Vec<(Square, Piece)> = old
        .occupied()
        .into_iter()
        .filter_map(|square| {
            let piece = old.piece_at(square)?;
            (new.piece_at(square) != Some(piece)).then_some((square, piece))
        })
        .collect();
    let mut arrived: Vec<(Square, Piece)> = new
        .occupied()
        .into_iter()
        .filter_map(|square| {
            let piece = new.piece_at(square)?;
            (old.piece_at(square) != Some(piece)).then_some((square, piece))
        })
        .collect();
    let mut moves = Vec::new();
    for (from, piece) in left {
        let nearest = arrived
            .iter()
            .enumerate()
            .filter(|(_, (_, p))| *p == piece)
            .min_by_key(|(_, (to, _))| from.distance(*to))
            .map(|(index, _)| index);
        if let Some(index) = nearest {
            let (to, _) = arrived.remove(index);
            moves.push((piece, from, to));
        }
    }
    if moves.len() > 4 { Vec::new() } else { moves }
}

fn fadings(old: &Board, new: &Board, moves: &[(Piece, Square, Square)]) -> Vec<(Piece, Square)> {
    old.occupied()
        .into_iter()
        .filter_map(|square| {
            let piece = old.piece_at(square)?;
            (new.piece_at(square) != Some(piece)
                && !moves.iter().any(|(_, from, _)| *from == square))
            .then_some((piece, square))
        })
        .collect()
}

fn apply_move(pieces: &mut Board, from: Square, to: Square, promotion: Option<Role>) {
    let Some(piece) = pieces.piece_at(from) else {
        return;
    };
    if piece.role == Role::King && from.rank() == to.rank() {
        let home = if piece.color == Color::White {
            Rank::First
        } else {
            Rank::Eighth
        };
        let rook_square = if from.file() == File::E && pieces.piece_at(to).is_none() {
            match to.file() {
                File::G => Some(Square::from_coords(File::H, home)),
                File::C => Some(Square::from_coords(File::A, home)),
                _ => None,
            }
        } else {
            Some(to)
        };
        let rook = Piece {
            color: piece.color,
            role: Role::Rook,
        };
        if from.rank() == home
            && let Some(rook_square) = rook_square
            && pieces.piece_at(rook_square) == Some(rook)
        {
            pieces.discard_piece_at(from);
            pieces.discard_piece_at(rook_square);
            let (king_file, rook_file) = if from.file() < rook_square.file() {
                (File::G, File::F)
            } else {
                (File::C, File::D)
            };
            pieces.set_piece_at(Square::from_coords(king_file, home), piece);
            pieces.set_piece_at(Square::from_coords(rook_file, home), rook);
            return;
        }
    }
    if piece.role == Role::Pawn && from.file() != to.file() && pieces.piece_at(to).is_none() {
        pieces.discard_piece_at(Square::from_coords(to.file(), from.rank()));
    }
    pieces.discard_piece_at(from);
    let landed = promotion.map_or(piece, |role| Piece {
        color: piece.color,
        role,
    });
    pieces.set_piece_at(to, landed);
}

pub struct ChessBoard {
    state: BoardState,
    given: BoardState,
    dragged: bool,
    hover: Option<Square>,
    pieces: Board,
    drawn: Vec<Drawn>,
    drawing: Option<input::Drawing>,
    queued: Vec<(Square, Square)>,
    queue_mode: bool,
    animation: Option<Animation>,
    _animating: Option<Task<()>>,
    selected: Option<Square>,
    selected_drop: Option<Role>,
    drag: Option<Drag>,
    promotion: Option<(Square, Square)>,
    promotion_pre: bool,
    landed: Option<(Square, Square)>,
    pre_promotion: Vec<(Square, Square, Role)>,
    ctrl: bool,
    promotion_choice: usize,
    bounds: Rc<Cell<Bounds<Pixels>>>,
    focus: Option<FocusHandle>,
    cursor: Option<Square>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Press {
    Drop(Role),
    Play(Square),
    Queued,
    Pick { piece: Piece, again: bool },
    Clear,
}

impl EventEmitter<BoardEvent> for ChessBoard {}

impl ChessBoard {
    #[cfg(any(test, feature = "test-support"))]
    pub fn drawn_shapes(&self) -> &[Drawn] {
        &self.drawn
    }

    pub fn new(state: BoardState) -> ChessBoard {
        ChessBoard {
            pieces: board_of(&state.fen),
            drawn: Vec::new(),
            drawing: None,
            queued: Vec::new(),
            queue_mode: false,
            animation: None,
            _animating: None,
            given: state.clone(),
            dragged: true,
            hover: None,
            state,
            selected: None,
            selected_drop: None,
            drag: None,
            promotion: None,
            promotion_pre: false,
            pre_promotion: Vec::new(),
            landed: None,
            ctrl: false,
            promotion_choice: 0,
            bounds: Rc::new(Cell::new(Bounds::default())),
            focus: None,
            cursor: None,
        }
    }

    #[cfg(any(test, feature = "test-support"))]
    pub fn state(&self) -> &BoardState {
        &self.state
    }

    pub fn set_state(&mut self, state: BoardState, cx: &mut Context<Self>) {
        if state == self.given {
            return;
        }
        let kept = self.landed.filter(|_| {
            state.fen == self.given.fen
                && state.movable == self.given.movable
                && state.premove == self.given.premove
        });
        self.given = state.clone();
        if let Some(drawn) = &state.drawn {
            self.drawn.clone_from(drawn);
        }
        if let Some((from, to)) = kept {
            self.state = state;
            self.moved(from, to);
            cx.notify();
            return;
        }
        self.landed = None;
        let next = board_of(&state.fen);
        if next != self.pieces {
            if !state.preview {
                self.animate(&next, state.orientation, cx);
            }
            self.pieces = next;
            self.promotion = None;
        }
        if let Some(square) = self.selected
            && !self.pieces.piece_at(square).is_some_and(|piece| {
                Some(piece.color) == state.movable
                    || (state.movable.is_none() && Some(piece.color) == state.premove)
            })
        {
            self.selected = None;
        }
        if self.promotion.is_some_and(|(from, to)| {
            if self.promotion_pre {
                !self.queued.contains(&(from, to))
            } else {
                !state.dests.contains_key(&from)
            }
        }) {
            self.promotion = None;
        }
        if self
            .selected_drop
            .is_some_and(|role| !state.drops.contains_key(&role))
        {
            self.selected_drop = None;
        }
        self.state = state;
        self.play_queued(cx);
        cx.notify();
    }

    pub fn undo_move(&mut self, cx: &mut Context<Self>) {
        self.state = self.given.clone();
        self.pieces = board_of(&self.state.fen);
        self.promotion = None;
        self.landed = None;
        self.animation = None;
        cx.notify();
    }

    fn animate(&mut self, next: &Board, orientation: Color, cx: &mut Context<Self>) {
        let choice = crate::settings::frontend(cx).piece_animation;
        let choice = serde_json::to_value(choice)
            .ok()
            .and_then(|value| value.as_str().map(str::to_string))
            .unwrap_or_else(|| "normal".into());
        let duration = looks::animation_ms(&choice);
        let moves = slides(&self.pieces, next);
        let now = cx.background_executor().now();
        let running = self
            .animation
            .as_ref()
            .is_some_and(|animation| !animation.ended(now));
        let flipped = orientation != self.state.orientation;
        if !slides_now(duration, cx.reduce_motion(), running, flipped) || moves.is_empty() {
            self.animation = None;
            return;
        }
        let duration = std::time::Duration::from_secs_f64(duration / 1000.);
        self.animation = Some(Animation {
            fadings: fadings(&self.pieces, next, &moves),
            moves,
            start: now,
            duration,
        });
        self._animating = Some(kchess_ui_app::timer::after(duration, cx, |this, cx| {
            let now = cx.background_executor().now();
            if this
                .animation
                .as_ref()
                .is_none_or(|animation| animation.ended(now))
            {
                this.animation = None;
            }
            cx.notify();
        }));
    }

    fn play_queued(&mut self, cx: &mut Context<Self>) {
        let Some(&(from, to)) = self.queued.first() else {
            return;
        };
        let mine = self.pieces.piece_at(from).map(|piece| piece.color);
        if self.state.movable.is_some() && self.state.movable == mine {
            self.queued.remove(0);
            if self.reaches(from, to) {
                self.play_move(from, to, true, true, cx);
            } else {
                self.clear_queue();
            }
        } else if self.state.premove.is_none() || self.state.premove != mine {
            self.clear_queue();
        }
    }

    fn clear_queue(&mut self) -> bool {
        let had = !self.queued.is_empty();
        self.queued.clear();
        self.pre_promotion.clear();
        had
    }

    fn queue(&mut self, from: Square, to: Square) {
        if !self.queue_mode {
            self.clear_queue();
        }
        self.queued.push((from, to));
    }

    fn promotes(board: &Board, from: Square, to: Square) -> bool {
        board.piece_at(from).is_some_and(|piece| {
            piece.role == Role::Pawn && matches!(to.rank(), Rank::First | Rank::Eighth)
        })
    }

    fn planned(&self) -> Board {
        let mut board = self.pieces.clone();
        if self.queue_mode {
            for &(from, to) in &self.queued {
                let role = Self::promotes(&board, from, to).then(|| {
                    self.pre_promotion
                        .iter()
                        .find(|&&(f, t, _)| (f, t) == (from, to))
                        .map_or(Role::Queen, |&(_, _, role)| role)
                });
                apply_move(&mut board, from, to, role);
            }
        }
        board
    }

    fn square_size(&self) -> Pixels {
        self.bounds.get().size.width / 8.
    }

    fn cell(&self, square: Square) -> (u32, u32) {
        let (file, rank) = (u32::from(square.file()), u32::from(square.rank()));
        match self.state.orientation {
            Color::White => (file, 7 - rank),
            Color::Black => (7 - file, rank),
        }
    }

    fn square_at(&self, point: Point<Pixels>) -> Option<Square> {
        let bounds = self.bounds.get();
        let side = self.square_size();
        if side <= px(0.) || !bounds.contains(&point) {
            return None;
        }
        let column = ((point.x - bounds.origin.x) / side).floor() as u32;
        let row = ((point.y - bounds.origin.y) / side).floor() as u32;
        if column > 7 || row > 7 {
            return None;
        }
        let (file, rank) = match self.state.orientation {
            Color::White => (column, 7 - row),
            Color::Black => (7 - column, row),
        };
        Some(Square::from_coords(File::new(file), Rank::new(rank)))
    }

    fn premove_targets(&self, from: Square) -> Vec<Square> {
        let last = if self.queue_mode {
            self.queued.last().copied().or(self.state.last_move)
        } else {
            self.state.last_move
        };
        premove::targets(&self.planned(), from, last, self.state.premove_rules)
    }

    fn premoves_to(&self, from: Square, to: Square) -> bool {
        self.state.movable.is_none()
            && self
                .planned()
                .piece_at(from)
                .is_some_and(|piece| Some(piece.color) == self.state.premove)
            && self.premove_targets(from).contains(&to)
    }

    fn reaches(&self, from: Square, to: Square) -> bool {
        self.state
            .dests
            .get(&from)
            .is_some_and(|targets| targets.contains(&to))
    }

    fn drops_to(&self, role: Role, square: Square) -> bool {
        self.state
            .drops
            .get(&role)
            .is_some_and(|squares| squares.contains(&square))
    }
}

fn board_of(fen: &str) -> Board {
    let field = fen.split(' ').next().unwrap_or_default();
    let field = field.split('[').next().unwrap_or_default();
    let placement = field
        .split('/')
        .take(8)
        .collect::<Vec<_>>()
        .join("/")
        .replace('~', "");
    Board::from_ascii_board_fen(placement.as_bytes()).unwrap_or_else(|_| Board::empty())
}

pub fn cached(board: &Entity<ChessBoard>) -> AnyElement {
    let mut style = StyleRefinement::default();
    style.size.width = Some(relative(1.).into());
    style.aspect_ratio = Some(1.);
    board.clone().cached(style).into_any_element()
}

pub use kchess_ui::keys::page_has_keys;

pub fn outside_gutter(cx: &App) -> Pixels {
    let settings = &cx.global::<SettingsHandle>().0.read(cx).settings;
    if settings.frontend.coordinates == CoordinateMode::Outside {
        OUTSIDE_GUTTER
    } else {
        px(0.)
    }
}
