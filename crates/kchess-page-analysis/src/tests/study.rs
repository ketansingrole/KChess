use std::sync::{Arc, Mutex};

use kchess_contracts::CoreError;
use kchess_contracts::calls;
use kchess_contracts::types::{
    Library, Study, StudyChapter, StudyCommandFields, StudyCommandResult,
};
use kchess_ui_board::analysis::Open;

use super::{Board, GAME, open_board};

#[derive(Clone, Default)]
struct Shelf {
    studies: Arc<Mutex<Vec<Study>>>,
    made: Arc<Mutex<u32>>,
}

fn chapter(id: &str, name: &str, pgn: &str) -> StudyChapter {
    StudyChapter {
        id: id.into(),
        name: name.into(),
        pgn: pgn.into(),
    }
}

fn openings() -> Study {
    Study {
        id: "openings".into(),
        name: "Openings".into(),
        pgn: String::new(),
        chapters: vec![
            chapter("italian", "Italian", "1. e4 e5 2. Nf3 Nc6 3. Bc4 *"),
            chapter("sicilian", "Sicilian", "1. e4 c5 *"),
        ],
        updated_at: 0.into(),
        cloud: None,
    }
}

impl Shelf {
    fn holding(studies: Vec<Study>) -> Shelf {
        let shelf = Shelf::default();
        *shelf.studies.lock().expect("the studies") = studies;
        shelf
    }

    fn fresh_id(&self, kind: &str) -> String {
        let mut made = self.made.lock().expect("the count");
        *made += 1;
        format!("{kind}{made}")
    }

    fn study(&self, id: &str) -> Study {
        let studies = self.studies.lock().expect("the studies");
        studies
            .iter()
            .find(|study| study.id == id)
            .cloned()
            .expect("the study")
    }

    fn change(
        &self,
        id: &str,
        change: impl FnOnce(&mut Study) -> Option<String>,
    ) -> Result<StudyCommandResult, CoreError> {
        let mut studies = self.studies.lock().expect("the studies");
        let study = studies
            .iter_mut()
            .find(|study| study.id == id)
            .ok_or_else(|| CoreError::new(kchess_contracts::said::Said::data("No such study")))?;
        let named = change(study);
        Ok(StudyCommandResult {
            id: named,
            conflict: None,
            removed: None,
            studies: studies.clone(),
            order: None,
        })
    }

    fn answer(&self, command: StudyCommandFields) -> Result<StudyCommandResult, CoreError> {
        match command {
            StudyCommandFields::Save {
                name,
                pgn,
                id: None,
                ..
            } => {
                let id = self.fresh_id("study");
                let made = Study {
                    id: id.clone(),
                    name,
                    pgn: String::new(),
                    chapters: vec![chapter(&self.fresh_id("chapter"), "Chapter 1", &pgn)],
                    updated_at: 0.into(),
                    cloud: None,
                };
                self.studies.lock().expect("the studies").push(made);
                self.change(&id, |study| Some(study.id.clone()))
            }
            StudyCommandFields::Save {
                pgn,
                id: Some(id),
                chapter_id,
                ..
            } => self.change(&id, |study| {
                let at = chapter_id.as_deref().unwrap_or_default();
                let saved = study.chapters.iter_mut().find(|chapter| chapter.id == at)?;
                saved.pgn = pgn;
                Some(study.id.clone())
            }),
            StudyCommandFields::Rename { id, name } => self.change(&id, |study| {
                study.name = name;
                None
            }),
            StudyCommandFields::Remove { id } => {
                let removed = self.study(&id);
                self.studies
                    .lock()
                    .expect("the studies")
                    .retain(|study| study.id != id);
                Ok(StudyCommandResult {
                    id: None,
                    conflict: None,
                    removed: Some(removed),
                    studies: self.studies.lock().expect("the studies").clone(),
                    order: None,
                })
            }
            StudyCommandFields::Restore { study } => {
                let id = study.id.clone();
                self.studies.lock().expect("the studies").push(study);
                self.change(&id, |study| Some(study.id.clone()))
            }
            other => self.answer_chapter(other),
        }
    }

    fn answer_chapter(&self, command: StudyCommandFields) -> Result<StudyCommandResult, CoreError> {
        match command {
            StudyCommandFields::AddChapter { id, name } => {
                let new = self.fresh_id("chapter");
                self.change(&id, |study| {
                    study.chapters.push(chapter(&new, &name, "*"));
                    Some(new.clone())
                })
            }
            StudyCommandFields::RenameChapter {
                id,
                chapter_id,
                name,
            } => self.change(&id, |study| {
                let renamed = study.chapters.iter_mut().find(|c| c.id == chapter_id)?;
                renamed.name = name;
                None
            }),
            StudyCommandFields::DuplicateChapter { id, chapter_id } => {
                let new = self.fresh_id("chapter");
                self.change(&id, |study| {
                    let at = study.chapters.iter().position(|c| c.id == chapter_id)?;
                    let mut copy = study.chapters[at].clone();
                    copy.id = new.clone();
                    copy.name = format!("{} (copy)", copy.name);
                    study.chapters.insert(at + 1, copy);
                    Some(new.clone())
                })
            }
            StudyCommandFields::MoveChapter {
                id,
                chapter_id,
                index,
            } => self.change(&id, |study| {
                let at = study.chapters.iter().position(|c| c.id == chapter_id)?;
                let moved = study.chapters.remove(at);
                study.chapters.insert(index as usize, moved);
                Some(chapter_id.clone())
            }),
            StudyCommandFields::RemoveChapter { id, chapter_id } => self.change(&id, |study| {
                let at = study.chapters.iter().position(|c| c.id == chapter_id)?;
                study.chapters.remove(at);
                let next = study.chapters.get(at).or(study.chapters.last())?;
                Some(next.id.clone())
            }),
            StudyCommandFields::RestoreChapter { id, chapter, index } => {
                self.change(&id, |study| {
                    let restored = chapter.id.clone();
                    study.chapters.insert(index as usize, chapter);
                    Some(restored)
                })
            }
            other => Err(CoreError::new(kchess_contracts::said::Said::data(format!(
                "{} is not kept here",
                other.op()
            )))),
        }
    }
}

fn shelved(cx: &mut gpui_kit::TestAppContext, studies: Vec<Study>) -> (Board, Shelf) {
    let shelf = Shelf::holding(studies.clone());
    let core = shelf.clone();
    let library = Library {
        studies,
        ..Library::default()
    };
    let board = open_board(cx, library, move |script| {
        script.on::<calls::StudyCommand>(move |call| core.answer(call.command.into_inner()));
    });
    (board, shelf)
}

fn open_study(board: &mut Board, id: &str) {
    let id = id.to_string();
    board.in_window(move |window, cx| kchess_ui_board::analysis::open(Open::Study(id), window, cx));
    board.after_animations();
}

#[gpui_kit::test]
fn the_board_is_saved_as_a_study_and_kept_saved(cx: &mut gpui_kit::TestAppContext) {
    let (mut board, shelf) = shelved(cx, Vec::new());
    board.load(&format!("[White \"Ann\"]\n[Black \"Bob\"]\n\n{GAME}"));
    board.click("save-as-study");
    assert!(board.dialog_open());
    board.click("name-confirm");
    board.after_animations();
    assert!(!board.dialog_open());
    let saved = shelf.studies.lock().expect("the studies").clone();
    assert_eq!(saved.len(), 1);
    assert_eq!(saved[0].name, "Ann – Bob", "named after its players");
    assert_eq!(board.read(|page| page.study_id().to_string()), saved[0].id);
    assert!(!board.shows("save-as-study"), "it is a study now");
    assert!(board.shows_label("Study name"));

    board.click("analysis-end");
    board.drag_square("f1", "b5", true);
    board.wait(std::time::Duration::from_secs(5));
    let kept = shelf.study(&saved[0].id).chapters[0].pgn.clone();
    assert!(kept.contains("Bb5"), "{kept}");
}

#[gpui_kit::test]
fn unsaved_moves_are_saved_as_a_study_before_they_are_replaced(cx: &mut gpui_kit::TestAppContext) {
    let (mut board, shelf) = shelved(cx, Vec::new());
    board.drag_square("d2", "d4", true);
    board.in_window(|window, cx| {
        let open = Open::Pgn {
            pgn: "1. c4 *".into(),
            opening: Default::default(),
            unreadable: true,
        };
        kchess_ui_board::analysis::open(open, window, cx)
    });
    board.after_animations();
    assert!(board.dialog_open(), "asked first");
    board.click("replace-analysis-save");
    board.after_animations();
    let saved = shelf.studies.lock().expect("the studies").clone();
    assert_eq!(saved.len(), 1, "the moves were kept as a study");
    assert!(saved[0].chapters[0].pgn.contains("d4"), "{:?}", saved[0]);
    assert!(board.pgn().contains("1. c4"), "{}", board.pgn());
}

#[gpui_kit::test]
fn a_save_another_window_overtook_keeps_an_unsaved_copy(cx: &mut gpui_kit::TestAppContext) {
    let (mut board, shelf) = shelved(cx, vec![openings()]);
    open_study(&mut board, "openings");
    board.script.on::<calls::StudyCommand>(|_| {
        Err(CoreError::new(kchess_contracts::said::Said::data(
            "The disk is full",
        )))
    });
    board.click("analysis-end");
    board.drag_square("g8", "f6", true);
    board.wait(std::time::Duration::from_secs(5));
    assert_eq!(board.read(|page| page.study_id().to_string()), "openings");
    let error = board.read(|page| page.study_error());
    assert!(error.is_some_and(|error| error.to_string().contains("The disk is full")));

    board.script.on::<calls::StudyCommand>(|_| {
        Err(
            CoreError::new(kchess_contracts::said::Said::data("Changed elsewhere"))
                .with_kind(kchess_contracts::ErrorKind::Conflict),
        )
    });
    board.drag_square("e1", "g1", true);
    board.wait(std::time::Duration::from_secs(5));
    assert_eq!(
        board.read(|page| page.study_id().to_string()),
        "",
        "an unsaved copy"
    );
    assert_eq!(
        board.read(|page| page.study_error()).as_deref(),
        Some(crate::STALE_COPY.as_str())
    );
    assert!(board.pgn().contains("O-O"), "the board keeps its moves");
    assert!(!shelf.study("openings").chapters[0].pgn.contains("Nf6"));
    assert!(board.shows("save-as-study"));
}

fn open_another_game(board: &mut Board) {
    board.in_window(|window, cx| {
        let open = Open::Pgn {
            pgn: "1. c4 *".into(),
            opening: Default::default(),
            unreadable: true,
        };
        kchess_ui_board::analysis::open(open, window, cx)
    });
    board.after_animations();
}

#[gpui_kit::test]
fn opening_a_game_while_a_study_edit_is_refused_keeps_the_edit(cx: &mut gpui_kit::TestAppContext) {
    let (mut board, shelf) = shelved(cx, vec![openings()]);
    open_study(&mut board, "openings");
    board.script.on::<calls::StudyCommand>(|_| {
        Err(
            CoreError::new(kchess_contracts::said::Said::data("Changed elsewhere"))
                .with_kind(kchess_contracts::ErrorKind::Conflict),
        )
    });
    board.click("analysis-end");
    board.drag_square("g8", "f6", true);
    open_another_game(&mut board);

    assert!(board.pgn().contains("Nf6"), "{}", board.pgn());
    assert!(!board.pgn().contains("1. c4"), "{}", board.pgn());
    assert_eq!(
        board.read(|page| page.study_id().to_string()),
        "",
        "an unsaved copy"
    );
    assert_eq!(
        board.read(|page| page.study_error()).as_deref(),
        Some(crate::STALE_COPY.as_str())
    );
    assert!(board.dialog_open(), "asked before the copy is replaced");
    assert!(!shelf.study("openings").chapters[0].pgn.contains("Nf6"));
}

#[gpui_kit::test]
fn opening_a_game_saves_the_study_edit_first(cx: &mut gpui_kit::TestAppContext) {
    let (mut board, shelf) = shelved(cx, vec![openings()]);
    open_study(&mut board, "openings");
    board.click("analysis-end");
    board.drag_square("g8", "f6", true);
    open_another_game(&mut board);

    assert!(!board.dialog_open(), "nothing left to ask about");
    assert!(board.pgn().contains("1. c4"), "{}", board.pgn());
    assert_eq!(board.read(|page| page.study_id().to_string()), "");
    let kept = shelf.study("openings").chapters[0].pgn.clone();
    assert!(kept.contains("Nf6"), "{kept}");
}

#[gpui_kit::test]
fn an_edit_taken_back_after_a_save_whose_answer_was_lost_is_taken_back_in_the_study(
    cx: &mut gpui_kit::TestAppContext,
) {
    let (mut board, shelf) = shelved(cx, vec![openings()]);
    open_study(&mut board, "openings");
    let core = shelf.clone();
    board.script.on::<calls::StudyCommand>(move |call| {
        core.answer(call.command.into_inner())?;
        Err(
            CoreError::new(kchess_contracts::said::Said::data("The answer was lost"))
                .with_kind(kchess_contracts::ErrorKind::Offline),
        )
    });
    board.click("analysis-end");
    board.drag_square("g8", "f6", true);
    board.wait(std::time::Duration::from_secs(5));
    let stored = || shelf.study("openings").chapters[0].pgn.clone();
    assert!(stored().contains("Nf6"), "{}", stored());

    let core = shelf.clone();
    board
        .script
        .on::<calls::StudyCommand>(move |call| core.answer(call.command.into_inner()));
    let page = board.page.clone();
    board.in_window(move |window, cx| page.update(cx, |page, cx| page.undo(window, cx)));
    board.wait(std::time::Duration::from_secs(5));
    assert!(!board.pgn().contains("Nf6"), "{}", board.pgn());
    assert!(!stored().contains("Nf6"), "{}", stored());
}

fn sent(board: &Board) -> Vec<String> {
    board
        .script
        .calls::<calls::StudyCommand>()
        .iter()
        .map(|call| call[0]["op"].as_str().unwrap_or("?").to_string())
        .collect()
}

#[gpui_kit::test]
fn a_study_opens_and_its_chapters_are_stepped_through(cx: &mut gpui_kit::TestAppContext) {
    let (mut board, _) = shelved(cx, vec![openings()]);
    open_study(&mut board, "openings");
    assert_eq!(board.read(|page| page.study_id().to_string()), "openings");
    assert_eq!(board.read(|page| page.chapter_id().to_string()), "italian");
    assert!(board.pgn().contains("Bc4"));
    let actions = board.read_with(|page, cx| {
        use kchess_ui_nav::page::PageView as _;
        page.actions(cx)
    });
    use crate::page::Action;
    use crate::study_bar::StudyAction;
    assert!(actions.contains(&Action::Study(StudyAction::NextChapter, false)));
    let page = board.page.clone();
    board.in_window(move |window, cx| {
        use kchess_ui_nav::page::PageView as _;
        crate::AnalysisPage::act(
            &page,
            Action::Study(StudyAction::NextChapter, false),
            window,
            cx,
        )
    });
    assert_eq!(board.read(|page| page.chapter_id().to_string()), "sicilian");
    assert!(board.pgn().contains("c5"));
    board.click_label("Study chapter");
    board.press("up");
    board.press("enter");
    assert_eq!(board.read(|page| page.chapter_id().to_string()), "italian");
}

#[gpui_kit::test]
fn the_chapter_menu_adds_renames_duplicates_and_moves(cx: &mut gpui_kit::TestAppContext) {
    let (mut board, shelf) = shelved(cx, vec![openings()]);
    open_study(&mut board, "openings");
    board.click("chapter-actions");
    board.click_label("Add chapter");
    board.type_text("French");
    board.click("name-confirm");
    board.after_animations();
    let study = shelf.study("openings");
    assert_eq!(study.chapters.len(), 3);
    assert_eq!(study.chapters[2].name, "French");
    assert_eq!(
        board.read(|page| page.chapter_id().to_string()),
        study.chapters[2].id,
        "the new chapter is shown"
    );

    board.click("chapter-actions");
    board.click_label("Rename chapter");
    board.press("secondary-a");
    board.type_text("French Defence");
    board.click("name-confirm");
    board.after_animations();
    assert_eq!(shelf.study("openings").chapters[2].name, "French Defence");

    board.click("chapter-actions");
    board.click_label("Move up");
    board.after_animations();
    let names: Vec<String> = shelf
        .study("openings")
        .chapters
        .iter()
        .map(|chapter| chapter.name.clone())
        .collect();
    assert_eq!(names, ["Italian", "French Defence", "Sicilian"]);

    board.click("chapter-actions");
    board.click_label("Duplicate chapter");
    board.after_animations();
    let study = shelf.study("openings");
    assert_eq!(study.chapters[2].name, "French Defence (copy)");
    assert_eq!(
        board.read(|page| page.chapter_id().to_string()),
        study.chapters[2].id
    );
    assert_eq!(
        sent(&board),
        [
            "addChapter",
            "renameChapter",
            "moveChapter",
            "duplicateChapter"
        ]
    );
}

#[gpui_kit::test]
fn a_deleted_chapter_comes_back_with_undo(cx: &mut gpui_kit::TestAppContext) {
    let (mut board, shelf) = shelved(cx, vec![openings()]);
    open_study(&mut board, "openings");
    board.click("chapter-actions");
    board.click_label("Delete chapter");
    board.after_animations();
    assert_eq!(shelf.study("openings").chapters.len(), 1);
    assert_eq!(board.read(|page| page.chapter_id().to_string()), "sicilian");
    board.click("undo-delete-chapter");
    let study = shelf.study("openings");
    assert_eq!(study.chapters[0].id, "italian", "back in its place");
    assert_eq!(board.read(|page| page.chapter_id().to_string()), "italian");

    board.script.fail::<calls::StudyCommand>("The disk is full");
    board.click("chapter-actions");
    board.click_label("Duplicate chapter");
    board.after_animations();
    assert_eq!(
        shelf.study("openings").chapters.len(),
        2,
        "nothing duplicated"
    );
    let error = board.read_with(|page, cx| page.study_bar().read(cx).chapter_error.clone());
    assert!(error.is_some_and(|error| error.to_string().contains("The disk is full")));
}

#[gpui_kit::test]
fn the_study_is_renamed_in_the_bar(cx: &mut gpui_kit::TestAppContext) {
    let (mut board, shelf) = shelved(cx, vec![openings()]);
    open_study(&mut board, "openings");
    board.click_label("Study name");
    board.press("secondary-a");
    board.type_text("My openings");
    board.press("enter");
    assert_eq!(shelf.study("openings").name, "My openings");
    board.click_label("Study name");
    board.press("secondary-a");
    board.press("backspace");
    board.press("enter");
    assert_eq!(shelf.study("openings").name, "My openings");
    let shown =
        board.read_with(|page, cx| page.study_bar().read(cx).name.read(cx).value().to_string());
    assert_eq!(shown, "My openings", "the name put back");
}

#[gpui_kit::test]
fn the_study_menu_copies_closes_and_deletes(cx: &mut gpui_kit::TestAppContext) {
    let (mut board, shelf) = shelved(cx, vec![openings()]);
    open_study(&mut board, "openings");
    board.click("study-actions");
    board.click_label("Save a copy");
    board.after_animations();
    let copy = shelf
        .studies
        .lock()
        .expect("the studies")
        .iter()
        .find(|study| study.name == "Openings (copy)")
        .map(|study| study.id.clone())
        .expect("the copy");
    assert_eq!(board.read(|page| page.study_id().to_string()), copy);

    board.click("study-actions");
    board.click_label("Delete study");
    board.after_animations();
    assert!(
        shelf
            .studies
            .lock()
            .expect("the studies")
            .iter()
            .all(|s| s.id != copy)
    );
    assert_eq!(board.read(|page| page.study_id().to_string()), "");
    assert!(board.pgn().contains("Bc4"), "the board keeps its moves");
    board.click("undo-delete-study");
    assert_eq!(
        board.read(|page| page.study_id().to_string()),
        copy,
        "linked again"
    );

    board.click("study-actions");
    board.click_label("Close study");
    board.after_animations();
    assert_eq!(board.read(|page| page.study_id().to_string()), "");
    assert_eq!(board.san(), "");
    assert!(!board.pgn().contains("e4"));
}

#[gpui_kit::test]
fn the_game_details_are_edited_in_place(cx: &mut gpui_kit::TestAppContext) {
    let (mut board, _) = shelved(cx, Vec::new());
    board.load(GAME);
    board.click("study-actions");
    board.click_label("Game details…");
    assert!(board.dialog_open());
    board.click_label("White");
    board.type_text("Carlsen");
    board.click_label("Event");
    board.type_text("Tata Steel");
    assert_eq!(board.read(|page| page.header("White")), "Carlsen");
    assert_eq!(board.read(|page| page.header("Event")), "Tata Steel");
    assert!(
        board.pgn().contains("[White \"Carlsen\"]"),
        "{}",
        board.pgn()
    );
}
