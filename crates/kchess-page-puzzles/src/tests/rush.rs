use std::time::Duration;

use kchess_contracts::calls;
use kchess_contracts::types::{Keyed, RunKind, RunSaved, RunSummary};

use super::{Page, args, database, mate_in_one, open};
use crate::Tab;
use kchess_ui_nav::page::PageTab as _;

fn started(cx: &mut gpui_kit::TestAppContext) -> Page {
    let mut page = open(cx, Tab::Rush, |script| {
        script
            .answer::<calls::PuzzleDbStatus>(database(true))
            .answer::<calls::LocalLadder>(
                (0..12)
                    .map(|index| mate_in_one(&format!("p{index}")))
                    .collect(),
            )
            .answer::<calls::SaveRun>(RunSaved {
                summary: RunSummary {
                    kind: RunKind::Storm,
                    best: Keyed::default(),
                    recent: Vec::new(),
                    total: 1,
                },
                is_best: true,
            });
    });
    page.click("rush-start");
    assert!(page.shows("rush-panel"));
    page
}

#[gpui_kit::test]
fn a_run_goes_on_to_the_next_puzzle_and_is_saved_once(cx: &mut gpui_kit::TestAppContext) {
    let mut page = started(cx);
    page.click_square("h5", true);
    page.click_square("f7", true);
    page.wait(Duration::from_millis(400));
    page.click("rush-end");
    page.wait(Duration::from_secs(2));
    let runs = args::<calls::SaveRun>(&page);
    assert_eq!(runs.len(), 1, "{runs:?}");
    assert_eq!(runs[0]["score"], 1.0);
    assert_eq!(runs[0]["detail"]["moves"], 1.0);
    assert_eq!(runs[0]["detail"]["highest"], 1500.0);
    assert!(page.shows("rush-again"));
}

#[gpui_kit::test]
fn leaving_while_a_run_loads_cancels_it(cx: &mut gpui_kit::TestAppContext) {
    let mut page = open(cx, Tab::Rush, |script| {
        script
            .answer::<calls::PuzzleDbStatus>(database(true))
            .answer::<calls::LocalLadder>(
                (0..12)
                    .map(|index| mate_in_one(&format!("p{index}")))
                    .collect(),
            );
    });
    let ladder = page.script.hold::<calls::LocalLadder>();
    page.click("rush-start");
    page.in_window(|_, cx| Tab::Train.store(cx));
    page.settle();
    ladder.release();
    page.settle();
    page.in_window(|_, cx| Tab::Rush.store(cx));
    page.settle();
    assert!(!page.shows("rush-panel"));
    assert!(page.enabled("rush-start"));
}
