use super::*;
use kchess_ui::space;
use kchess_ui::text;
use kchess_ui::theme::chess;

#[derive(Clone, Debug, PartialEq)]
pub struct Badge {
    pub square: Square,
    pub glyph: &'static str,
    pub color: Hsla,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EditTool {
    Pointer,
    Place(Piece),
    Trash,
}

pub struct SparePiece(pub Piece);

#[derive(Clone, Debug, PartialEq)]
pub struct Circle {
    pub square: Square,
    pub color: Hsla,
}

impl Circle {
    pub fn brush(brush: &str, square: Square) -> Circle {
        Circle {
            square,
            color: chess::brush(brush),
        }
    }

    pub fn yellow(square: Square) -> Circle {
        Circle::brush("yellow", square)
    }

    pub fn green(square: Square) -> Circle {
        Circle::brush("green", square)
    }

    pub fn red(square: Square) -> Circle {
        Circle::brush("red", square)
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Arrow {
    pub from: Square,
    pub to: Square,
    pub color: Hsla,
    pub opacity: f32,
    pub width: f32,
    pub spoken: Option<&'static str>,
}

impl Arrow {
    pub fn brush(brush: &str, from: Square, to: Square) -> Arrow {
        Arrow {
            from,
            to,
            color: chess::brush(brush),
            opacity: 1.,
            width: 10.,
            spoken: None,
        }
    }

    pub fn solution(from: Square, to: Square) -> Arrow {
        Arrow {
            spoken: Some(text::board::SOLUTION.as_str()),
            ..Arrow::brush("green", from, to)
        }
    }

    pub fn hint(from: Square, to: Square) -> Arrow {
        Arrow {
            spoken: Some(text::board::HINT.as_str()),
            ..Arrow::brush("blue", from, to)
        }
    }

    pub fn engine(from: Square, to: Square, rank: usize) -> Arrow {
        let (color, opacity) = if rank == 0 {
            (chess::engine_arrow(true), 0.4)
        } else {
            (chess::engine_arrow(false), 0.35)
        };
        Arrow {
            from,
            to,
            color,
            opacity,
            width: if rank == 0 {
                12.
            } else {
                (9. - rank as f32 * 2.).max(4.)
            },
            spoken: None,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct BoardState {
    pub fen: String,
    pub orientation: Color,
    pub yours: Option<Color>,
    pub movable: Option<Color>,
    pub dests: HashMap<Square, Vec<Square>>,
    pub last_move: Option<(Square, Square)>,
    pub check: Option<Square>,
    pub blindfold: bool,
    pub preview: bool,
    pub arrows: Vec<Arrow>,
    pub hint: Option<Square>,
    pub circles: Vec<Circle>,
    pub coordinates: Option<CoordinateMode>,
    pub square_names: bool,
    pub edit: Option<EditTool>,
    pub badge: Option<Badge>,
    pub premove: Option<Color>,
    pub premove_rules: super::premove::PremoveRules,
    pub pockets: Option<ByColor<ByRole<u8>>>,
    pub drops: HashMap<Role, Vec<Square>>,
    pub corners: Corners<Pixels>,
    pub drawn: Option<Vec<super::Drawn>>,
}

impl BoardState {
    pub(crate) fn yours(&self) -> Color {
        self.yours.unwrap_or(self.orientation)
    }

    pub fn start() -> BoardState {
        BoardState::of(
            &VariantPosition::Chess(shakmaty::Chess::default()),
            Color::White,
            None,
            None,
        )
    }

    pub fn of(
        position: &VariantPosition,
        orientation: Color,
        movable: Option<Color>,
        last_move: Option<(Square, Square)>,
    ) -> BoardState {
        let can_move = movable == Some(position.turn());
        let dests = if can_move {
            kchess_domain::position::dests(position, kchess_domain::position::DestMode::Board)
                .into_iter()
                .collect()
        } else {
            HashMap::new()
        };
        let check = position
            .is_check()
            .then(|| position.board().king_of(position.turn()))
            .flatten();
        let badge = check
            .filter(|_| position.is_checkmate())
            .map(|square| Badge {
                square,
                glyph: "#",
                color: chess::checkmate(),
            });
        let drops = if can_move {
            kchess_domain::position::drop_dests(position)
                .into_iter()
                .collect()
        } else {
            HashMap::new()
        };
        BoardState {
            fen: kchess_domain::rules::make_fen(position),
            orientation,
            yours: None,
            movable: can_move.then_some(position.turn()),
            dests,
            last_move,
            check,
            blindfold: false,
            preview: false,
            arrows: Vec::new(),
            hint: None,
            circles: Vec::new(),
            coordinates: None,
            square_names: false,
            edit: None,
            badge,
            premove: None,
            premove_rules: super::premove::PremoveRules::of(position),
            pockets: position.pockets().copied(),
            drops,
            corners: Corners::all(radii::BOARD),
            drawn: None,
        }
    }
}

impl BoardState {
    pub fn shown(
        fen: &str,
        variant: kchess_domain::variant::Variant,
        orientation: Color,
        last: Option<&str>,
    ) -> BoardState {
        let fields = fen.split_whitespace().count();
        let full = if fields >= 4 {
            fen.to_string()
        } else {
            format!(
                "{} - - 0 1",
                fen.split_whitespace().take(2).collect::<Vec<_>>().join(" ")
            )
        };
        let last = last.and_then(last_squares);
        match kchess_domain::rules::setup_start(variant, &full).or_else(|| {
            kchess_domain::rules::setup_start(kchess_domain::variant::Variant::Standard, &full)
        }) {
            Some(position) => BoardState::of(&position, orientation, None, last),
            None => {
                let mut state = BoardState::of(
                    &VariantPosition::Chess(shakmaty::Chess::default()),
                    orientation,
                    None,
                    last,
                );
                state.fen = fen.to_string();
                state.check = None;
                state
            }
        }
    }
}

impl BoardState {
    pub fn preview(
        fen: &str,
        variant: kchess_domain::variant::Variant,
        orientation: Color,
        last: Option<&str>,
    ) -> BoardState {
        let mut state = BoardState::shown(fen, variant, orientation, last);
        state.preview = true;
        state
    }
}

pub fn last_squares(uci: &str) -> Option<(Square, Square)> {
    if uci.get(1..2) == Some("@") {
        let to = uci.get(2..4)?.parse().ok()?;
        return Some((to, to));
    }
    let from = uci.get(0..2)?.parse().ok()?;
    let to = uci.get(2..4)?.parse().ok()?;
    Some((from, to))
}

pub(crate) const PREVIEW_TIP: Pixels = px(200.);

pub fn preview_tip(
    fen: String,
    uci: String,
    variant: kchess_domain::variant::Variant,
    orientation: Color,
) -> impl Fn(&mut Window, &mut App) -> AnyView + 'static {
    move |window, cx| {
        let board = cx
            .new(|_| ChessBoard::new(BoardState::preview(&fen, variant, orientation, Some(&uci))));
        gpui_kit::component::tooltip::Tooltip::element(move |_, _| {
            div().w(PREVIEW_TIP).py(space::S_NUDGE).child(board.clone())
        })
        .build(window, cx)
    }
}

pub enum BoardEvent {
    Move(String),
    Select(Square),
    Edited(String),
    Drew(Vec<super::Drawn>),
}
