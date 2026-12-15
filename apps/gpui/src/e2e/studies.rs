use gpui_kit::test::TestQueryExt as _;

use super::Harness;

fn wait_for_value(app: &mut Harness, label: &str, expected: &str) {
    app.wait_for(&format!("{label:?} to hold {expected:?}"), |window, _| {
        window
            .try_find_by_label(label)
            .is_some_and(|input| input.value() == Some(expected))
    });
}

const TWO_CHAPTERS: &str = "[Event \"King pawn\"]\n\n1. e4 e5 *\n\n[Event \"Queen pawn\"]\n\n1. d4 {Offline notes} d5 (1... Nf6) *";

fn import_study(app: &mut Harness, name: &str, pgn: &str) {
    app.open("Studies");
    let empty = app.shows("empty-import");
    app.click(if empty { "empty-import" } else { "import-pgn" });
    app.fill_in_dialog("PGN", pgn);
    app.fill_in_dialog("Study name", name);
    app.click("import-run");
    app.find("open-imported");
}

#[gpui_kit::test]
fn closing_a_study_whose_save_was_refused_keeps_the_board(cx: &mut gpui_kit::TestAppContext) {
    use crate::pages::analysis::AnalysisPage;
    let mut app = Harness::start(cx);
    import_study(&mut app, "Pawn openings", TWO_CHAPTERS);
    app.click("open-imported");
    wait_for_value(&mut app, "Study chapter", "1. Chapter 1");
    app.find("tree-e2e4 e7e5");
    let (study, chapter) = app.cx.update(|cx| {
        let page = crate::shell::view::<AnalysisPage>(cx).expect("the analysis board");
        let page = page.read(cx);
        (page.study_id().to_string(), page.chapter_id().to_string())
    });
    let written = std::rc::Rc::new(std::cell::Cell::new(false));
    app.cx.update(|cx| {
        let save = cx
            .global::<crate::core::AppCore>()
            .request(kchess_contracts::calls::build(|| {
                Ok(kchess_contracts::calls::StudyCommand {
                    command: kchess_contracts::types::StudyCommand::new(
                        kchess_contracts::types::StudyCommandFields::Save {
                            name: "Pawn openings".into(),
                            pgn: "1. c4 *".into(),
                            id: Some(study.clone()),
                            chapter_id: Some(chapter.clone()),
                        },
                    )?,
                    incremental: None,
                    based_on: None,
                })
            }));
        let written = written.clone();
        cx.spawn(async move |_| {
            save.await.expect("the other window's save");
            written.set(true);
        })
        .detach();
    });
    app.wait_for("the other window's save", |_, _| written.get());
    app.with_window(|_, cx| {
        let page = crate::shell::view::<AnalysisPage>(cx).expect("the analysis board");
        assert!(page.update(cx, |page, cx| page.play_for_test("g1f3", cx)));
        page.update(cx, |page, cx| page.autosave_for_test(cx));
    });
    app.wait_for("the save to be refused", |_, cx| {
        crate::shell::view::<AnalysisPage>(cx)
            .is_some_and(|page| page.read(cx).study_id().is_empty())
    });
    let closed = std::rc::Rc::new(std::cell::Cell::new(None));
    app.with_window(|_, cx| {
        let page = crate::shell::view::<AnalysisPage>(cx).expect("the analysis board");
        page.update(cx, |page, cx| {
            let close = page.close_study(cx);
            let closed = closed.clone();
            cx.spawn(async move |_, _| closed.set(Some(close.await)))
                .detach();
        });
    });
    app.wait_for("the close to answer", |_, _| closed.get().is_some());
    assert_eq!(closed.get(), Some(false), "the unsaved copy was closed");
    app.find("tree-g1f3");
    app.with_window(|_, cx| {
        let page = crate::shell::view::<AnalysisPage>(cx).expect("the unsaved board");
        assert!(page.update(cx, |page, cx| page.play_for_test("b8c6", cx)));
    });
    app.find("tree-g1f3 b8c6");
}

#[gpui_kit::test]
fn a_move_made_while_a_study_closes_is_saved(cx: &mut gpui_kit::TestAppContext) {
    use crate::pages::analysis::AnalysisPage;
    let mut app = Harness::start(cx);
    import_study(&mut app, "Pawn openings", TWO_CHAPTERS);
    app.click("open-imported");
    app.find("tree-e2e4");
    let closed = std::rc::Rc::new(std::cell::Cell::new(None));
    app.with_window(|_, cx| {
        let page = crate::shell::view::<AnalysisPage>(cx).expect("the analysis board");
        page.update(cx, |page, cx| {
            let close = page.close_study(cx);
            let closed = closed.clone();
            cx.spawn(async move |_, _| closed.set(Some(close.await)))
                .detach();
            assert!(page.play_for_test("g1f3", cx));
        });
    });
    app.wait_for("the study to close", |_, _| closed.get().is_some());
    assert_eq!(closed.get(), Some(true), "the close went through");
    let pgn = app.cx.update(|cx| {
        cx.global::<crate::studies::StudyHandle>()
            .0
            .read(cx)
            .items()[0]
            .pgn
            .clone()
    });
    assert!(pgn.contains("Nf3"), "the move was lost: {pgn}");
}
