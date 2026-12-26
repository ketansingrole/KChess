use std::cell::{Cell, RefCell};
use std::rc::Rc;

use gpui_kit::{App, Window};

use crate::analysis::{Analysis, AnalysisBoard, Open, Saving, Shown};

#[derive(Default)]
struct Kept {
    opened: RefCell<Vec<Open>>,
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

    pub fn opened(&self) -> std::cell::Ref<'_, Vec<Open>> {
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
        self.0.opened.borrow_mut().push(open);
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
