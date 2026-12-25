use kchess_contracts::calls;
use kchess_contracts::types::{PuzzleSet, PuzzleSetRound};

use super::{Page, args, database, mate_in_one, open};
use crate::Tab;

fn one_round_done() -> PuzzleSet {
    PuzzleSet {
        id: "one".into(),
        theme: "mateIn1".into(),
        min_rating: Some(1400),
        max_rating: Some(1799),
        puzzles: 2,
        created_at: 1,
        rounds: vec![PuzzleSetRound {
            answered: 2,
            solved: 1,
            ms: 600_000,
            last_at: 2,
        }],
    }
}

fn started(cx: &mut gpui_kit::TestAppContext) -> Page {
    let mut page = open(cx, Tab::Sets, |script| {
        script
            .answer::<calls::PuzzleDbStatus>(database(true))
            .answer::<calls::PuzzleSets>(vec![one_round_done()])
            .answer::<calls::PuzzleSetPuzzles>(vec![mate_in_one("p0"), mate_in_one("p1")])
            .on::<calls::PuzzleSetAnswer>(|call| {
                let mut set = one_round_done();
                set.rounds.push(PuzzleSetRound {
                    answered: call.answer.place + 1,
                    solved: call.answer.place + 1,
                    ms: 2_000,
                    last_at: 3,
                });
                Ok(set)
            });
    });
    page.in_window(|_, cx| {
        kchess_ui_app::settings::change(cx, |settings| settings.frontend.puzzle_auto_next = true)
    });
    page.click(("set-play", 0usize));
    assert_eq!(page.label("sets-place").as_deref(), Some("0 of 2"));
    page
}

fn mate(page: &mut Page) {
    page.click_square("h5", true);
    page.click_square("f7", true);
    page.settle();
}

#[gpui_kit::test]
fn a_round_goes_through_the_set_and_is_compared_with_the_last(cx: &mut gpui_kit::TestAppContext) {
    let mut page = started(cx);
    mate(&mut page);
    page.wait(crate::AUTO_NEXT_DELAY);
    assert_eq!(page.label("sets-place").as_deref(), Some("1 of 2"));
    mate(&mut page);
    page.wait(crate::AUTO_NEXT_DELAY);
    let answers = args::<calls::PuzzleSetAnswer>(&page);
    let places: Vec<_> = answers
        .iter()
        .map(|answer| {
            (
                answer["round"].clone(),
                answer["place"].clone(),
                answer["solved"].clone(),
            )
        })
        .collect();
    assert_eq!(
        places,
        [
            (2.into(), 0.into(), true.into()),
            (2.into(), 1.into(), true.into())
        ]
    );
    assert!(page.shows("sets-again"));
    assert!(page.shows_label("Start round 3"));
    assert!(args::<calls::RecordPuzzleAttempt>(&page).is_empty());
}

#[gpui_kit::test]
fn an_answer_that_was_not_saved_waits_and_is_sent_again(cx: &mut gpui_kit::TestAppContext) {
    let mut page = started(cx);
    page.script
        .fail::<calls::PuzzleSetAnswer>("the disk is full");
    mate(&mut page);
    page.wait(crate::AUTO_NEXT_DELAY);
    assert!(page.shows("sets-save-again"));
    assert_eq!(page.label("sets-place").as_deref(), Some("0 of 2"));
    let mut set = one_round_done();
    set.rounds.push(PuzzleSetRound {
        answered: 1,
        solved: 1,
        ms: 1_000,
        last_at: 3,
    });
    page.script.answer::<calls::PuzzleSetAnswer>(set);
    page.click("sets-save-again");
    page.settle();
    assert!(!page.shows("sets-save-again"));
    page.click("puzzle-next");
    assert_eq!(page.label("sets-place").as_deref(), Some("1 of 2"));
}

#[gpui_kit::test]
fn a_set_is_made_from_what_was_chosen(cx: &mut gpui_kit::TestAppContext) {
    let mut page = open(cx, Tab::Sets, |script| {
        script
            .answer::<calls::PuzzleDbStatus>(database(true))
            .answer::<calls::PuzzleSets>(Vec::new())
            .answer::<calls::PuzzleSetMake>(PuzzleSet {
                rounds: Vec::new(),
                ..one_round_done()
            })
            .answer::<calls::PuzzleSetPuzzles>(vec![mate_in_one("p0"), mate_in_one("p1")]);
    });
    page.click(("set-rating", 3usize));
    page.click(("set-size", 200usize));
    page.click("set-make");
    page.settle();
    let made = &page.script.calls::<calls::PuzzleSetMake>()[0][1];
    assert_eq!(made["minRating"], 1400);
    assert_eq!(made["maxRating"], 1799);
    assert_eq!(made["count"], 200);
    assert!(page.shows("sets-panel"));
}

#[gpui_kit::test]
fn a_set_that_did_not_open_is_opened_by_trying_again(cx: &mut gpui_kit::TestAppContext) {
    let mut page = open(cx, Tab::Sets, |script| {
        script
            .answer::<calls::PuzzleDbStatus>(database(true))
            .answer::<calls::PuzzleSets>(vec![one_round_done()])
            .fail::<calls::PuzzleSetPuzzles>("the disk is busy");
    });
    page.click(("set-play", 0usize));
    page.script
        .answer::<calls::PuzzleSetPuzzles>(vec![mate_in_one("p0"), mate_in_one("p1")]);
    page.click("sets-retry");
    assert_eq!(page.label("sets-place").as_deref(), Some("0 of 2"));
}
