use super::{Practice, open};
use crate::Tab;
use kchess_contracts::calls;
use kchess_contracts::types::{
    DatabaseInfo, DatabaseSource, GameDbStatus, ProfileArea, RunKind, YourEndgames,
};
use kchess_domain::training::lessons::ENDGAME_GROUPS;
use kchess_ui_app::scripted::Script;
use serde_json::json;

const WON: &str = "4k3/8/4K3/4P3/8/8/8/8 w - - 0 1";

fn yours(tables: bool) -> YourEndgames {
    serde_json::from_value(json!({
        "tables": tables, "games": 1,
        "endgames": [{
            "game": "41", "fen": WON, "side": "white", "goal": "win", "san": "Kd5",
            "became": "draw", "material": "KP vs K", "number": 1, "opponent": "Bob",
        }],
    }))
    .expect("your endgames")
}

fn own_games() -> GameDbStatus {
    GameDbStatus {
        databases: vec![DatabaseInfo {
            id: "own".into(),
            name: "My games".into(),
            source: DatabaseSource::Own,
            games: 1,
            bytes: 1024,
            updated_at: 0,
            index_depth: 0,
            attribution: None,
            player: None,
            lichess_rating: None,
        }],
        busy: false,
    }
}

fn open_with_own_games(
    cx: &mut gpui_kit::TestAppContext,
    tables: bool,
    script: impl FnOnce(&Script),
) -> Practice {
    let mut page = open(cx, Tab::Endgames, |core| {
        core.answer::<calls::GameDbStatus>(own_games())
            .answer::<calls::GameDbYourEndgames>(yours(tables));
        script(core);
    });
    let core = page.script.clone();
    page.in_window(move |_, cx| core.changed_elsewhere(cx, vec![ProfileArea::GameDb]));
    page.settle();
    page
}

#[gpui_kit::test]
fn an_endgame_course_opens_steps_through_and_closes(cx: &mut gpui_kit::TestAppContext) {
    let mut page = open(cx, Tab::Endgames, |_| {});
    let course = crate::courses::in_groups(&ENDGAME_GROUPS)[0];
    assert_eq!(
        page.label(format!("card-{}", course.id)).as_deref(),
        Some(course.title.as_str())
    );
    page.click(format!("card-{}", course.id));
    assert!(page.shows("lesson-panel"));
    assert!(!page.shows("endgame-courses"));
    assert!(!page.shows("lesson-previous"), "at the first step");
    page.click("lesson-next");
    assert!(page.shows("lesson-previous"));
    page.click("lesson-previous");
    assert!(!page.shows("lesson-previous"), "at the first step again");
    page.click("lesson-back");
    assert!(page.shows("endgame-courses"));
}

#[gpui_kit::test]
fn the_endgame_drills_open_and_close(cx: &mut gpui_kit::TestAppContext) {
    let mut page = open(cx, Tab::Endgames, |script| {
        crate::engine_move::testing::script_first_legal_moves(script);
    });
    assert!(!page.shows("card-yours"), "no games of your own");
    assert!(!page.shows("card-due"), "nothing missed");
    page.click("card-drills");
    assert!(page.shows("endgame-drill-panel"));
    let first = &crate::endgames::drills()[0];
    assert!(page.shows_label(&first.title));
    assert!(!page.enabled("drill-takeback"), "nothing played");
    page.click("drills-back");
    assert!(page.shows("endgame-courses"));
}

#[gpui_kit::test]
fn endgames_from_your_games_are_drilled_with_the_tablebases(cx: &mut gpui_kit::TestAppContext) {
    let mut page = open_with_own_games(cx, true, |_| {});
    page.click("card-yours");
    let drills = page
        .read_with(|page, cx| page.endgame_drills(cx))
        .expect("the drills");
    let fen = page.read_with(|_, cx| drills.read(cx).drill().fen.clone());
    assert_eq!(fen, WON);
    page.click("drills-back");
    assert!(page.shows("card-yours"));
}

#[gpui_kit::test]
fn endgames_from_your_games_ask_for_the_tablebases(cx: &mut gpui_kit::TestAppContext) {
    let mut page = open_with_own_games(cx, false, |_| {});
    page.click("card-yours");
    assert!(page.shows("your-endgames"));
    assert!(!page.shows("endgame-drill-panel"));
    page.click("your-endgames-back");
    assert!(page.shows("endgame-courses"));
    page.click("card-yours");
    page.click("your-endgames-tablebases");
    assert_eq!(page.opened(), ["Settings", "Settings:Storage"]);
}

#[gpui_kit::test]
fn a_missed_endgame_is_offered_when_it_falls_due(cx: &mut gpui_kit::TestAppContext) {
    let missed = crate::endgames::drills()[1].clone();
    let card = |variant: &str, due: f64| {
        serde_json::from_value::<kchess_contracts::types::RunCard>(json!({
            "kind": RunKind::Endgame, "variant": variant,
            "card": { "memory": { "stability": 1., "difficulty": 6. }, "reviewed": 0., "due": due, "reps": 1, "lapses": 1 },
        }))
        .expect("a card")
    };
    let cards = vec![
        card(&missed.id, 0.),
        card(&crate::endgames::drills()[2].id, f64::MAX),
    ];
    let mut page = open(cx, Tab::Endgames, move |script| {
        script.answer::<calls::RunSchedule>(cards);
    });
    page.click("card-due");
    let drills = page
        .read_with(|page, cx| page.endgame_drills(cx))
        .expect("the drills");
    let id = page.read_with(|_, cx| drills.read(cx).drill().id.clone());
    assert_eq!(id, missed.id);
    let later = &crate::endgames::drills()[2].title;
    assert!(!page.shows_label(later), "that one is not due yet");
}

#[gpui_kit::test]
fn a_lesson_course_opens_from_its_card(cx: &mut gpui_kit::TestAppContext) {
    let mut page = open(cx, Tab::Lessons, |script| {
        script.on::<calls::RunSummary>(|call| {
            let first = &crate::courses::courses()[0].chapters[0].id;
            Ok(super::summary(call.kind, first, 1.))
        });
    });
    let course = &crate::courses::courses()[0];
    page.click(format!("card-{}", course.id));
    assert!(page.shows("lesson-panel"));
    page.click("lesson-back");
    assert!(page.shows(format!("card-{}", course.id)));
}

fn due_cards(ids: &[&str]) -> Vec<kchess_contracts::types::RunCard> {
    ids.iter()
        .map(|id| {
            serde_json::from_value(json!({
                "kind": RunKind::Endgame, "variant": id,
                "card": { "memory": { "stability": 1., "difficulty": 6. }, "reviewed": 0., "due": 0., "reps": 1, "lapses": 1 },
            }))
            .expect("a card")
        })
        .collect()
}

#[gpui_kit::test]
fn missed_endgames_answered_late_join_the_open_drills(cx: &mut gpui_kit::TestAppContext) {
    let [first, second] = [1, 2].map(|index| crate::endgames::drills()[index].clone());
    let own = format!("own:{WON}");
    let mut held = None;
    let mut page = open_with_own_games(cx, true, |script| {
        script.answer::<calls::RunSchedule>(due_cards(&[&first.id, &own]));
        held = Some(script.hold::<calls::GameDbYourEndgames>());
    });
    page.on_page(|page, _, cx| page.missed_endgames(cx));
    assert!(page.shows_label(&first.title));
    assert!(!page.shows_label("KP vs K"));
    drop(held);
    page.settle();
    assert!(page.shows_label("KP vs K"));

    page.click("drills-back");
    page.script
        .answer::<calls::RunSchedule>(due_cards(&[&first.id, &own, &second.id]));
    page.on_page(|page, _, cx| page.missed_endgames(cx));
    assert!(page.shows_label(&second.title), "due since the last read");
}

#[gpui_kit::test]
fn the_replies_in_a_lesson_are_spoken_as_the_opponents(cx: &mut gpui_kit::TestAppContext) {
    use kchess_ui_board::speech::Spoken;
    let mut page = open(cx, Tab::Lessons, |_| {});
    page.in_window(|_, cx| {
        crate::settings::change(cx, |settings| {
            settings.frontend.speak_moves = kchess_contracts::types::SpeakMoves::Opponent;
        });
        cx.set_global(Spoken::default());
    });
    page.click("card-tactics-1");
    page.click("lesson-next");
    page.click_square("d5", true);
    page.click_square("e7", true);
    page.after(std::time::Duration::from_secs(2));
    let spoken = page.read_with(|_, cx| cx.global::<Spoken>().0.clone());
    assert_eq!(spoken, ["king F 8"]);
}
