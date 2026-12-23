use kchess_ui::text;
use kchess_ui::theme::chess;
use std::future::Future;
use std::pin::Pin;
use std::rc::Rc;

use gpui_kit::{App, Global, Hsla, Task, Window};
use kchess_contracts::types::{Drill, LichessGame, MistakeGame, Puzzle, PuzzleWrongMove};
use kchess_domain::variant::Setup;
use shakmaty::Color;

use crate::game::played::{GameOrigin, PlayedGame};
use crate::theme::judgment_color;
use kchess_domain::links::GameLink;

pub fn classification_look(classification: &str, dark: bool) -> (&'static str, &'static str, Hsla) {
    match classification {
        "brilliant" => (text::board::BRILLIANT.as_str(), "!!", chess::brilliant()),
        "best" => (text::board::BEST.as_str(), "★", chess::best()),
        "excellent" => (text::board::EXCELLENT.as_str(), "✓", chess::excellent()),
        "good" => (text::board::GOOD.as_str(), "•", chess::good()),
        "inaccuracy" => (
            text::board::INACCURACY.as_str(),
            "?!",
            judgment_color("inaccuracy", dark),
        ),
        "mistake" => (
            text::board::MISTAKE.as_str(),
            "?",
            judgment_color("mistake", dark),
        ),
        _ => (
            text::board::BLUNDER.as_str(),
            "??",
            judgment_color("blunder", dark),
        ),
    }
}

pub fn glyph_look(glyph: &str, dark: bool) -> Option<(&'static str, Hsla)> {
    let review = |classification: &str| {
        let (_, glyph, color) = classification_look(classification, dark);
        (glyph, color)
    };
    Some(match glyph {
        "!!" => review("brilliant"),
        "!" => ("!", chess::good_move()),
        "!?" => ("!?", chess::interesting_move()),
        "?!" => review("inaccuracy"),
        "?" => review("mistake"),
        "??" => review("blunder"),
        _ => return None,
    })
}

#[derive(Clone, Default)]
pub struct Opening {
    pub ply: usize,
    pub orientation: Option<Color>,
    pub origin: Option<GameOrigin>,
    pub review: bool,
}

pub enum Open {
    Pgn {
        pgn: String,
        opening: Opening,
        unreadable: bool,
    },
    Position(Option<String>),
    Import(String),
    Played {
        game: PlayedGame,
        review: bool,
    },
    Setup {
        setup: Setup,
        orientation: Color,
    },
    Line(Vec<String>),
    Study(String),
    NewStudy(String),
    StudyLine {
        study: String,
        chapter: String,
        moves: Vec<String>,
    },
    StudyChanged(String),
    LichessChapter {
        study: String,
        chapter: String,
    },
    Linked(GameLink),
    Exported {
        id: String,
        white: String,
        black: String,
        orientation: Color,
    },
    Puzzle {
        puzzle: Puzzle,
        wrong_moves: Vec<PuzzleWrongMove>,
    },
    Practise {
        game: MistakeGame,
        items: Vec<Drill>,
    },
}

pub struct Shown {
    pub study_id: String,
    pub pgn: String,
    pub event: String,
}

pub type Saving = Pin<Box<dyn Future<Output = Result<(), kchess_contracts::said::Said>>>>;

pub trait AnalysisBoard {
    fn open(&self, open: Open, window: &mut Window, cx: &mut App);
    fn shown(&self, window: &mut Window, cx: &mut App) -> Option<Shown>;
    fn save_study(&self, window: &mut Window, cx: &mut App) -> Option<Saving>;
}

#[derive(Clone)]
pub struct Analysis(pub Rc<dyn AnalysisBoard>);

impl Global for Analysis {}

fn board(cx: &App) -> Option<Rc<dyn AnalysisBoard>> {
    cx.try_global::<Analysis>()
        .map(|Analysis(board)| board.clone())
}

#[derive(Default)]
struct Opens(kchess_ui_app::loading::Epoch);

impl Global for Opens {}

pub fn start_open(cx: &mut App) -> kchess_ui_app::loading::Turn {
    cx.default_global::<Opens>().0.start()
}

pub fn is_latest_open(turn: kchess_ui_app::loading::Turn, cx: &App) -> bool {
    cx.try_global::<Opens>()
        .is_some_and(|opens| opens.0.is_current(turn))
}

pub fn hold_open(task: Task<()>, cx: &mut App) {
    cx.default_global::<Opens>().0.hold(task);
}

pub fn supersede_opens(cx: &mut App) {
    cx.default_global::<Opens>().0.invalidate();
}

pub fn open(open: Open, window: &mut Window, cx: &mut App) {
    if let Some(board) = board(cx) {
        board.open(open, window, cx);
    }
}

pub fn open_database_game(
    database: String,
    game: u64,
    white: String,
    black: String,
    window: &mut Window,
    cx: &mut App,
) {
    open_database_game_at(0, database, game, (white, black), window, cx);
}

pub fn open_database_game_at(
    ply: usize,
    database: String,
    game: u64,
    (white, black): (String, String),
    window: &mut Window,
    cx: &mut App,
) {
    use kchess_contracts::calls;
    use kchess_contracts::check::{DatabaseId, GameDbGameId};

    use crate::game::played::DatabaseGame;

    let turn = start_open(cx);
    let request = cx
        .global::<kchess_ui_app::core::AppCore>()
        .lookup(calls::build(|| {
            Ok(calls::GameDbGame {
                database: DatabaseId::new(database.clone())?,
                game: GameDbGameId::new(game)?,
            })
        }));
    let origin = GameOrigin {
        white: Some(white),
        black: Some(black),
        database: Some(DatabaseGame {
            database: database.clone(),
            game,
        }),
        ..GameOrigin::default()
    };
    let task = window.spawn(cx, async move |cx| {
        let pgn = request.await;
        cx.update(|window, cx| match pgn {
            _ if !is_latest_open(turn, cx) => {}
            Ok(pgn) => open(
                Open::Pgn {
                    pgn,
                    opening: Opening {
                        ply,
                        origin: Some(origin),
                        ..Opening::default()
                    },
                    unreadable: false,
                },
                window,
                cx,
            ),
            Err(cause) => kchess_ui_app::notifications::error(
                Some(text::board::COULD_NOT_OPEN_THE_GAME.as_str()),
                kchess_ui_app::loading::failure("database", &cause),
                window,
                cx,
            ),
        })
        .ok();
    });
    hold_open(task, cx);
}

pub fn open_lichess_game(game: LichessGame, window: &mut Window, cx: &mut App) {
    let (white, black) = match game.color {
        Color::White => (game.account, game.opponent),
        Color::Black => (game.opponent, game.account),
    };
    open(
        Open::Exported {
            id: game.id,
            white,
            black,
            orientation: game.color,
        },
        window,
        cx,
    );
}

pub fn shown(window: &mut Window, cx: &mut App) -> Option<Shown> {
    board(cx)?.shown(window, cx)
}

pub fn save_study(window: &mut Window, cx: &mut App) -> Option<Saving> {
    board(cx)?.save_study(window, cx)
}
