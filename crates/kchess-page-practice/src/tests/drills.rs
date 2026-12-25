use super::Practice;
use super::open;
use crate::Tab;
use crate::run::Drill as _;
use crate::visualise::Expected;
use kchess_contracts::calls;
use kchess_contracts::types::RunKind;
use kchess_contracts::types::RunSaved;
use kchess_contracts::types::RunSummary;
use kchess_domain::training::board_vision::knight_moves;
use kchess_domain::training::board_vision::square_color;
use serde_json::Value;
use serde_json::json;
use std::time::Duration;

impl Practice {
    fn saved(&self) -> Value {
        let saved = self.script.calls::<calls::SaveRun>();
        saved.last().expect("a run saved")[0].clone()
    }

    fn run_score(&mut self) -> String {
        self.label("run-score").expect("the run's score")
    }

    fn result(&mut self) -> (String, String) {
        self.drawn(|window, _| {
            use gpui_kit::test::TestWindowExt as _;
            let banner = window.find("status-banner");
            (
                banner.label().unwrap_or_default().to_string(),
                banner.description().unwrap_or_default().to_string(),
            )
        })
    }
}

#[gpui_kit::test]
fn square_colours_are_named_by_click_and_key(cx: &mut gpui_kit::TestAppContext) {
    let mut page = open(cx, Tab::Colors, |script| {
        script.answer::<calls::RunSummary>(super::summary(RunKind::SquareColor, "standard", 7.));
    });
    assert!(!page.shows("square-prompt"), "no run yet");
    assert!(!page.shows("answer-light"));
    page.click("square-colors-start");
    let square = page.label("square-prompt").expect("a square");
    let right = square_color(&square);
    page.click(if right == "light" {
        "answer-light"
    } else {
        "answer-dark"
    });
    assert_eq!(page.label("square-score").as_deref(), Some("1 correct"));
    let square = page.label("square-prompt").expect("the next square");
    let wrong = if square_color(&square) == "light" {
        "d"
    } else {
        "l"
    };
    page.press(wrong);
    assert_eq!(page.label("square-score").as_deref(), Some("1 correct"));
    let square = page.label("square-prompt").expect("the next square");
    page.press(&square_color(&square)[..1]);
    assert_eq!(page.label("square-score").as_deref(), Some("2 correct"));

    page.after(Duration::from_secs(1));

    let colors = page.read(|page| page.colors()).expect("the drill");
    page.in_window(move |_, cx| colors.update(cx, |drill, cx| drill.finish(cx)));
    assert!(!page.shows("square-prompt"));
    assert!(page.shows_label("Play again"));
    let saved = page.saved();
    assert_eq!(saved["kind"], "squareColor");
    assert_eq!(saved["score"], 2);
    assert_eq!(saved["detail"]["mistakes"], 1);
    assert_eq!(saved["detail"]["accuracy"], 67);
}

fn coordinate_runs() -> RunSummary {
    serde_json::from_value(json!({
        "kind": "coordinates", "best": { "find": { "score": 12, "playedAt": 0 } },
        "recent": [
            { "id": 3, "kind": "coordinates", "variant": "find", "score": 10, "playedAt": 2,
              "detail": { "side": "white" } },
            { "id": 2, "kind": "coordinates", "variant": "find", "score": 8, "playedAt": 1,
              "detail": { "side": "white" } },
            { "id": 1, "kind": "coordinates", "variant": "find", "score": 6, "playedAt": 0,
              "detail": { "side": "black" } },
        ],
        "total": 3,
    }))
    .expect("the runs")
}

#[gpui_kit::test]
fn coordinates_are_found_on_the_board(cx: &mut gpui_kit::TestAppContext) {
    let mut page = open(cx, Tab::Coordinates, |script| {
        script.answer::<calls::RunSummary>(coordinate_runs());
    });
    assert!(!page.shows("coordinates-target"));
    page.click("coordinates-start");

    page.click(("coordinates-mode", 1usize));
    assert!(page.shows("coordinates-target"), "still finding squares");
    let target = page.label("coordinates-target").expect("a square to find");
    page.click_square(&target, true);
    assert_eq!(page.run_score(), "1");
    let target = page.label("coordinates-target").expect("the next square");
    let wrong = if target == "a1" { "h8" } else { "a1" };
    page.click_square(wrong, true);
    assert_eq!(page.run_score(), "1");
    assert_eq!(
        page.label("coordinates-target").as_deref(),
        Some(target.as_str()),
        "still to find"
    );
    page.after(Duration::from_secs(1));

    page.click("coordinates-end");
    let (title, detail) = page.result();
    assert_eq!(title, "1 correct · 50% accuracy");
    assert_eq!(detail, "New personal best");
    let saved = page.saved();
    assert_eq!(saved["variant"], "find");
    assert_eq!(saved["score"], 1);
    assert_eq!(saved["detail"]["mistakes"], 1);
    assert_eq!(saved["detail"]["side"], "white");
    assert!(page.shows_label("Play again"));
}

#[gpui_kit::test]
fn a_result_keeps_the_best_of_the_run_it_ended(cx: &mut gpui_kit::TestAppContext) {
    for (tab, kind, variant, [start, end, length]) in [
        (
            Tab::Coordinates,
            RunKind::Coordinates,
            "find",
            ["coordinates-start", "coordinates-end", "coordinates-length"],
        ),
        (
            Tab::Knight,
            RunKind::KnightPath,
            "medium",
            ["knight-start", "knight-end", "knight-length"],
        ),
    ] {
        let best = super::summary(kind, variant, 20.);
        let mut page = open(cx, tab, |script| {
            script
                .answer::<calls::RunSummary>(best.clone())
                .answer::<calls::SaveRun>(RunSaved {
                    summary: best,
                    is_best: false,
                });
        });
        page.click(start);
        page.click(end);
        let (_, detail) = page.result();
        assert_eq!(detail, "Best so far: 20");
        page.click((length, 2usize));
        assert_eq!(page.result().1, detail);
    }
}

impl Practice {
    fn coordinates_target(&mut self) -> String {
        let drill = self.read(|page| page.coordinates()).expect("the drill");
        self.read_with(|_, cx| drill.read(cx).target_for_test().to_string())
    }
}

#[gpui_kit::test]
fn coordinates_are_named_by_buttons_keys_and_typing(cx: &mut gpui_kit::TestAppContext) {
    let mut page = open(cx, Tab::Coordinates, |_| {});
    page.click(("coordinates-mode", 1usize));
    page.click("coordinates-start");
    assert!(
        !page.shows("coordinates-target"),
        "circled on the board instead"
    );
    let target = page.coordinates_target();
    assert!(
        !page.enabled(format!("answer-{}", &target[1..])),
        "a rank waits for its file"
    );
    page.click(format!("answer-{}", &target[..1]));
    page.click(format!("answer-{}", &target[1..]));
    assert_eq!(page.run_score(), "1");

    let target = page.coordinates_target();
    page.press(&target[..1]);
    page.press(&target[1..]);
    assert_eq!(page.run_score(), "2");

    let target = page.coordinates_target();
    page.click_label("Type the square");
    page.type_text(&target);
    assert_eq!(page.run_score(), "3");
    let target = page.coordinates_target();
    let wrong = if target == "a1" { "h8" } else { "a1" };
    page.type_text(wrong);
    assert_eq!(page.run_score(), "3");

    page.click("coordinates-end");
    let saved = page.saved();
    assert_eq!(saved["variant"], "name");
    assert_eq!(saved["score"], 3);
    assert_eq!(saved["detail"]["mistakes"], 1);
}

#[gpui_kit::test]
fn limited_or_untimed_practice_saves_no_score(cx: &mut gpui_kit::TestAppContext) {
    let mut page = open(cx, Tab::Coordinates, |_| {});
    page.click("coordinates-limited");

    for file in ["b", "c", "d", "e", "f", "g", "h"] {
        page.click(format!("kchess:coordinates-files-{file}"));
    }
    for rank in ["2", "3", "4", "5", "6", "7", "8"] {
        page.click(format!("kchess:coordinates-ranks-{rank}"));
    }
    let prefs = page.read_with(|_, cx| crate::prefs::get(cx).clone());
    assert_eq!(prefs.coordinates_limited, Some(true));
    assert_eq!(
        prefs.coordinates_files.as_deref(),
        Some(&["a".to_string()][..])
    );
    page.click("coordinates-show");
    page.click("coordinates-pieces");
    page.click("coordinates-on-squares");
    let prefs = page.read_with(|_, cx| crate::prefs::get(cx).clone());
    assert_eq!(
        (
            prefs.coordinates_show,
            prefs.coordinates_pieces,
            prefs.coordinates_on_squares
        ),
        (Some(true), Some(true), Some(true))
    );

    page.click("coordinates-start");
    assert_eq!(page.label("coordinates-target").as_deref(), Some("a1"));
    page.click("coordinates-end");
    assert_eq!(page.result().1, "Not saved: some files & ranks only");
    assert_eq!(page.script.count::<calls::SaveRun>(), 0);

    page.click("coordinates-limited");
    page.click(("coordinates-length", 4usize));
    assert_eq!(
        page.read_with(|_, cx| crate::prefs::get(cx).coordinates_length),
        Some(0)
    );
    page.click(("coordinates-side", 1usize));
    page.click("coordinates-start");
    page.click("coordinates-end");
    assert!(page.result().1.starts_with("in "), "the time it took");
    assert_eq!(page.script.count::<calls::SaveRun>(), 0);
}

impl Practice {
    fn knight_squares(&mut self) -> (String, String) {
        let drill = self.read(|page| page.knight()).expect("the drill");
        self.read_with(|_, cx| {
            let drill = drill.read(cx);
            (
                drill.knight_for_test().to_string(),
                drill.goal_for_test().to_string(),
            )
        })
    }
}

fn shortest_path(from: &str, to: &str) -> Vec<String> {
    let mut paths = vec![vec![from.to_string()]];
    loop {
        if let Some(path) = paths
            .iter()
            .find(|path| path.last().map(String::as_str) == Some(to))
        {
            return path[1..].to_vec();
        }
        paths = paths
            .iter()
            .flat_map(|path| {
                let last = path.last().expect("a square").clone();
                knight_moves(&last).into_iter().map(move |next| {
                    let mut longer = path.clone();
                    longer.push(next);
                    longer
                })
            })
            .collect();
    }
}

#[gpui_kit::test]
fn a_knight_reaches_its_goal_by_the_shortest_path(cx: &mut gpui_kit::TestAppContext) {
    let mut page = open(cx, Tab::Knight, |_| {});
    page.click("knight-start");
    let (knight, goal) = page.knight_squares();
    let path = shortest_path(&knight, &goal);
    let target = page.label("knight-target").expect("the goal");
    assert!(
        target.starts_with(&format!("Reach {goal} in {}", path.len())),
        "{target}"
    );

    let refused = if knight_moves(&knight).iter().any(|square| square == "a1") || knight == "a1" {
        "h8"
    } else {
        "a1"
    };
    page.click_label("Type the square");
    page.type_text(refused);
    assert_eq!(page.knight_squares().0, knight);

    let (first, rest) = path.split_first().expect("a jump");
    page.drag_square(&knight, first, true);
    for square in rest {
        page.type_text(square);
    }
    assert_eq!(
        page.label("knight-notice").as_deref(),
        Some("Shortest path")
    );
    assert_eq!(page.run_score(), "1");
    page.after(Duration::from_millis(500));
    let (next, goal) = page.knight_squares();
    assert_ne!(next, goal, "the next round");
    let best = shortest_path(&next, &goal).len();

    page.click("knight-skip");
    assert_eq!(
        page.label("knight-notice"),
        Some(format!("Skipped — the shortest path was {best} jumps"))
    );

    let (knight, goal) = page.knight_squares();
    assert_ne!(knight, goal, "the round after");
    let target = page.label("knight-target").expect("the goal");
    let jumps = shortest_path(&knight, &goal).len();
    assert!(
        target.starts_with(&format!("Reach {goal} in {jumps}")),
        "{target}"
    );
    page.click("knight-end");
    let (title, _) = page.result();
    assert_eq!(title, "1 shortest paths · 1 reached");
    let saved = page.saved();
    assert_eq!(saved["variant"], "medium");
    assert_eq!(saved["score"], 1);
    assert_eq!(saved["detail"]["skipped"], 1);
    assert!(page.shows_label("Play again"));
}

impl Practice {
    fn visualise_expected(&mut self) -> Expected {
        let drill = self.read(|page| page.visualise()).expect("the drill");
        self.read_with(|_, cx| drill.read(cx).expected_for_test())
            .expect("a round")
    }

    fn visualise_answer(&mut self, right: bool) {
        match self.visualise_expected() {
            Expected::Choice {
                right: index,
                count,
            } if right => {
                assert!(count >= 2, "{count} choices");
                self.press(&(index + 1).to_string());
            }
            Expected::Choice {
                right: index,
                count,
            } => {
                self.click(("visualise-choice", (index + 1) % count));
            }
            Expected::Square(square) => {
                let wrong = if square == "a1" { "h8" } else { "a1" };
                self.click_square(if right { &square } else { wrong }, true);
            }
        }
    }
}

#[gpui_kit::test]
fn visualise_rounds_are_answered_and_scored(cx: &mut gpui_kit::TestAppContext) {
    let mut page = open(cx, Tab::Visualise, |_| {});
    page.click("visualise-start");
    assert!(page.label("visualise-moves").is_some());
    assert!(page.label("visualise-question").is_some());
    page.visualise_answer(true);
    assert_eq!(page.result().0, "Correct");
    assert_eq!(page.run_score(), "1");
    page.click("visualise-next");
    let drill = page.read(|page| page.visualise()).expect("the drill");
    let round = page.read_with(|_, cx| drill.read(cx).asked_for_test());

    page.visualise_answer(false);
    let (title, detail) = page.result();
    assert_eq!(title, "Wrong");
    assert!(!detail.is_empty(), "the answer named");

    page.after(Duration::from_secs(10));
    assert_eq!(
        page.read_with(|_, cx| drill.read(cx).asked_for_test()),
        round + 1
    );

    page.click("visualise-end");
    let (title, detail) = page.result();
    assert_eq!(title, "1 correct · 50% accuracy");
    assert_eq!(detail, "New personal best");
    let saved = page.saved();
    assert_eq!(saved["variant"], "level-1");
    assert_eq!(saved["score"], 1);
}

#[gpui_kit::test]
fn a_spoken_square_answers_in_name_the_square(cx: &mut gpui_kit::TestAppContext) {
    let mut page = open(cx, Tab::Coordinates, |_| {});
    page.click(("coordinates-mode", 1usize));
    assert!(page.shows(("coordinates-voice", 0usize)));
    page.click("coordinates-start");
    let target = page.coordinates_target();
    let spoken = format!("{} {}", &target[..1], &target[1..]);
    let drill = page.read(|page| page.coordinates()).expect("the drill");
    page.in_window(move |_, cx| drill.update(cx, |drill, cx| drill.hear_for_test(&spoken, cx)));
    assert_eq!(page.run_score(), "1");
    page.click("coordinates-end");
    page.click(("coordinates-mode", 0usize));
    assert!(!page.shows(("coordinates-voice", 0usize)));
}
