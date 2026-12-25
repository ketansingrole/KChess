use std::cell::{Cell, RefCell};
use std::rc::Rc;

use gpui_kit::{App, Window};
use kchess_domain::variant::{Setup, Variant};
use shakmaty::Color;

use crate::analysis::{Analysis, AnalysisBoard, Open, Saving, Shown};

#[derive(Debug, PartialEq)]
pub enum Opened {
    Pgn {
        pgn: String,
        ply: usize,
        orientation: Option<Color>,
        review: bool,
        lichess_id: Option<String>,
        unreadable: bool,
    },
    Position(Option<String>),
    Import(String),
    Played {
        variant: Variant,
        moves: Vec<String>,
        ply: Option<usize>,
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
    Exported {
        id: String,
        white: String,
        black: String,
        orientation: Color,
    },
    Puzzle {
        id: String,
        wrong_moves: usize,
    },
    Practise {
        game: String,
        items: usize,
    },
}

impl Opened {
    pub fn pgn(pgn: impl Into<String>) -> Opened {
        Opened::Pgn {
            pgn: pgn.into(),
            ply: 0,
            orientation: None,
            review: false,
            lichess_id: None,
            unreadable: false,
        }
    }
}

impl From<Open> for Opened {
    fn from(open: Open) -> Opened {
        match open {
            Open::Pgn {
                pgn,
                opening,
                unreadable,
            } => Opened::Pgn {
                pgn,
                ply: opening.ply,
                orientation: opening.orientation,
                review: opening.review,
                lichess_id: opening.origin.and_then(|origin| origin.game_id),
                unreadable,
            },
            Open::Position(fen) => Opened::Position(fen),
            Open::Import(text) => Opened::Import(text),
            Open::Played { game, review } => Opened::Played {
                variant: game.setup.variant,
                moves: game.moves,
                ply: game.ply,
                review,
            },
            Open::Setup { setup, orientation } => Opened::Setup { setup, orientation },
            Open::Line(moves) => Opened::Line(moves),
            Open::Study(id) => Opened::Study(id),
            Open::NewStudy(name) => Opened::NewStudy(name),
            Open::StudyLine {
                study,
                chapter,
                moves,
            } => Opened::StudyLine {
                study,
                chapter,
                moves,
            },
            Open::StudyChanged(id) => Opened::StudyChanged(id),
            Open::Exported {
                id,
                white,
                black,
                orientation,
            } => Opened::Exported {
                id,
                white,
                black,
                orientation,
            },
            Open::Puzzle {
                puzzle,
                wrong_moves,
            } => Opened::Puzzle {
                id: puzzle.id,
                wrong_moves: wrong_moves.len(),
            },
            Open::Practise { game, items } => Opened::Practise {
                game: game.key,
                items: items.len(),
            },
        }
    }
}

#[derive(Default)]
struct Kept {
    opened: RefCell<Vec<Opened>>,
    shown: RefCell<Option<Shown>>,
    saving: RefCell<Option<Result<(), kchess_contracts::said::Said>>>,
    saves: Cell<usize>,
}

#[derive(Clone, Default)]
pub struct RecordingBoard(Rc<Kept>);

impl RecordingBoard {
    pub fn install(cx: &mut App) -> RecordingBoard {
        let board = RecordingBoard::default();
        cx.set_global(Analysis(Rc::new(board.clone())));
        board
    }

    pub fn opened(&self) -> std::cell::Ref<'_, Vec<Opened>> {
        self.0.opened.borrow()
    }

    pub fn show(&self, shown: Option<Shown>) {
        *self.0.shown.borrow_mut() = shown;
    }

    pub fn save_with(&self, answer: Option<Result<(), kchess_contracts::said::Said>>) {
        *self.0.saving.borrow_mut() = answer;
    }

    pub fn saves(&self) -> usize {
        self.0.saves.get()
    }
}

impl AnalysisBoard for RecordingBoard {
    fn open(&self, open: Open, _: &mut Window, _: &mut App) {
        self.0.opened.borrow_mut().push(open.into());
    }

    fn shown(&self, _: &mut Window, _: &mut App) -> Option<Shown> {
        self.0.shown.borrow().as_ref().map(|shown| Shown {
            study_id: shown.study_id.clone(),
            pgn: shown.pgn.clone(),
            event: shown.event.clone(),
        })
    }

    fn save_study(&self, _: &mut Window, _: &mut App) -> Option<Saving> {
        let answer = self.0.saving.borrow().clone()?;
        let kept = self.0.clone();
        Some(Box::pin(async move {
            kept.saves.set(kept.saves.get() + 1);
            answer
        }))
    }
}
