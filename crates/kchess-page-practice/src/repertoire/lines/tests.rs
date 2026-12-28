use super::{line_id, study_roots};
use crate::game::tree::TreeNode;
use crate::prefs::ViewPreference;
use crate::repertoire::Repertoire;
use crate::studies::StudyHandle;
use gpui_kit::{AppContext as _, Entity};
use kchess_contracts::calls;
use kchess_contracts::types::{
    Keyed, Library, ProfileArea, RepertoireChapter, RepertoireSchedule, RepertoireStudy, Study,
    StudyCommandResult,
};
use kchess_domain::training::repertoire_lines::leaves;
use kchess_domain::training::repetition::{self, Card, DAY_MS, Summary, record};
use kchess_ui_app::scripted::Script;
use kchess_ui_board::testing::Started;
use serde_json::json;
use shakmaty::Color;
use std::time::Duration;

const STUDY: &str = "s1:white";

struct Trainer {
    app: Started,
    script: Script,
    page: Entity<Repertoire>,
}

fn study(id: &str, updated_at: u32, chapters: &[(&str, &str)]) -> Study {
    let chapters: Vec<_> = chapters
        .iter()
        .map(|(id, pgn)| json!({ "id": id, "name": id, "pgn": pgn }))
        .collect();
    serde_json::from_value(json!({
        "id": id, "name": id, "pgn": "", "updatedAt": updated_at, "chapters": chapters,
    }))
    .expect("a study")
}

fn answered(lines: &[(&str, &str, bool, f64)]) -> RepertoireSchedule {
    let mut schedule = RepertoireSchedule::default();
    for (key, line, correct, days_ago) in lines {
        let at = kchess_games::now_ms() as f64 - days_ago * DAY_MS;
        record(&mut schedule, key, line, *correct, at).expect("a card");
    }
    schedule
}

fn walked_and_searched(roots: &[TreeNode], table: Option<&Keyed<Card>>, now: f64) -> Summary {
    let mut summary = Summary::default();
    for line in roots
        .iter()
        .flat_map(|root| leaves(root).into_iter().map(|path| line_id(root, &path)))
    {
        match table.and_then(|table| table.get(&line)) {
            None => summary.new += 1,
            Some(card) if card.due <= now => summary.due += 1,
            Some(card) => {
                let next = summary.next_due.map_or(card.due, |due| due.min(card.due));
                summary.next_due = Some(next);
            }
        }
    }
    summary
}

impl Trainer {
    fn open(cx: &mut gpui_kit::TestAppContext, studies: Vec<Study>) -> Trainer {
        let (mut app, script) = Started::scripted(cx);
        script
            .answer::<calls::PracticeLibrary>(Library::default())
            .answer::<calls::RecordRepertoireMiss>(Default::default())
            .answer::<calls::ReviewRepertoireLine>(Default::default());
        let library = Library {
            studies,
            ..Library::default()
        };
        let page = app.with_window(|window, cx| {
            crate::studies::init(&library, cx);
            crate::prefs::set(
                cx,
                ViewPreference::RepertoireStudy(Some(RepertoireStudy::Study("s1".into()))),
            );
            cx.new(|cx| Repertoire::new(window, cx))
        });
        app.cx().run_until_parked();
        Trainer { app, script, page }
    }

    fn set(&mut self, preference: ViewPreference) {
        self.app
            .with_window(|_, cx| crate::prefs::set(cx, preference));
        self.app.cx().run_until_parked();
    }

    fn studies_changed_elsewhere(&mut self, studies: Vec<Study>) {
        self.script.answer::<calls::Studies>(studies);
        self.changed_elsewhere(ProfileArea::Studies);
    }

    fn schedule_changed_elsewhere(&mut self, schedule: RepertoireSchedule) {
        self.script.answer::<calls::PracticeLibrary>(Library {
            repertoire_schedule: schedule,
            ..Library::default()
        });
        self.changed_elsewhere(ProfileArea::Repertoire);
    }

    fn changed_elsewhere(&mut self, area: ProfileArea) {
        let script = self.script.clone();
        self.app
            .with_window(move |_, cx| script.changed_elsewhere(cx, vec![area]));
        self.app.cx().run_until_parked();
    }

    fn saved_here(&mut self, studies: Vec<Study>) {
        self.app.with_window(|_, cx| {
            let library = cx.global::<StudyHandle>().0.clone();
            let result = StudyCommandResult {
                id: None,
                conflict: None,
                removed: None,
                studies,
                order: None,
            };
            library.update(cx, |library, cx| library.apply(&result, cx));
        });
        self.app.cx().run_until_parked();
    }

    fn play(&mut self, uci: &str) {
        self.app
            .with_window(|_, cx| self.page.update(cx, |page, cx| page.play(uci, cx)));
        self.app
            .cx()
            .executor()
            .advance_clock(Duration::from_millis(500));
        self.app.cx().run_until_parked();
    }

    fn matches_a_fresh_walk(&mut self, after: &str) -> Summary {
        self.app.with_window(|_, cx| {
            let page = self.page.read(cx);
            let shown = page.summary(cx);
            let roots = match page.chapter(cx) {
                Some(chapter) => study_roots(std::slice::from_ref(chapter)),
                None => page
                    .study(cx)
                    .map(|study| study_roots(&study.chapters))
                    .unwrap_or_default(),
            };
            let table = page.schedule.get(&page.miss_key(cx));
            let now = kchess_games::now_ms() as f64;
            assert_eq!(shown, walked_and_searched(&roots, table, now), "{after}");
            for later in [1., 2., 30., 400.] {
                let at = now + later * DAY_MS;
                let kept = page.roots.lines().iter().map(|(_, _, id)| id.as_str());
                assert_eq!(
                    repetition::summary(kept, table, at),
                    walked_and_searched(&roots, table, at),
                    "{after}, {later} days on"
                );
            }
            shown
        })
    }
}

fn counts(summary: &Summary) -> (usize, usize) {
    (summary.due, summary.new)
}

const MAIN: (&str, &str) = ("c1", "1. e4 (1. d4 d5) e5 2. Nf3");
const OTHER: (&str, &str) = ("c2", "1. c4 e5");
const SET_UP: (&str, &str) = (
    "c3",
    "[SetUp \"1\"]\n[FEN \"4k3/8/8/8/8/8/4P3/4K3 w - - 0 1\"]\n\n1. e4 Kd7",
);

#[gpui_kit::test]
fn the_lines_kept_follow_every_change_of_the_studies(cx: &mut gpui_kit::TestAppContext) {
    let mut trainer = Trainer::open(cx, vec![study("s1", 1, &[MAIN])]);
    trainer.schedule_changed_elsewhere(answered(&[
        (STUDY, "e2e4 e7e5 g1f3", true, 5.),
        (STUDY, "c2c4 e7e5", true, 0.),
        ("s2:white", "c2c4 e7e5", true, 9.),
        ("s1:black", "d2d4 d7d5", true, 9.),
    ]));
    let opened = trainer.matches_a_fresh_walk("opened");
    assert_eq!(counts(&opened), (1, 1));

    trainer.saved_here(vec![study("s1", 2, &[MAIN, OTHER])]);
    let added = trainer.matches_a_fresh_walk("a chapter added");
    assert_eq!(counts(&added), (1, 1));
    assert!(added.next_due.is_some(), "the added line has a card");

    trainer.studies_changed_elsewhere(vec![
        study("s1", 3, &[MAIN, OTHER, SET_UP]),
        study("s2", 1, &[OTHER]),
    ]);
    let imported = trainer.matches_a_fresh_walk("imported in another window");
    assert_eq!(counts(&imported), (1, 2));

    let mut renamed = study("s1", 4, &[MAIN, OTHER, SET_UP]);
    renamed.name = "Renamed".into();
    trainer.studies_changed_elsewhere(vec![renamed, study("s2", 1, &[OTHER])]);
    assert_eq!(trainer.matches_a_fresh_walk("renamed"), imported);

    let edited = ("c1", "1. e4 (1. d4 d5) e5 2. Nf3 Nc6");
    trainer.saved_here(vec![
        study("s1", 5, &[edited, OTHER, SET_UP]),
        study("s2", 1, &[OTHER]),
    ]);
    let longer = trainer.matches_a_fresh_walk("a line made longer");
    assert_eq!(counts(&longer), (0, 3), "a longer line is another line");

    trainer.saved_here(vec![
        study("s1", 6, &[MAIN, OTHER, SET_UP]),
        study("s2", 1, &[OTHER]),
    ]);
    assert_eq!(trainer.matches_a_fresh_walk("edited back"), imported);

    trainer.set(ViewPreference::RepertoireChapter(Some(
        RepertoireChapter::from("c2".to_string()),
    )));
    let chapter = trainer.matches_a_fresh_walk("one chapter");
    assert_eq!(counts(&chapter), (0, 0));
    trainer.set(ViewPreference::RepertoireChapter(Some(
        RepertoireChapter::All,
    )));
    assert_eq!(trainer.matches_a_fresh_walk("all chapters"), imported);

    trainer.set(ViewPreference::RepertoireColor(Some(Color::Black.into())));
    let black = trainer.matches_a_fresh_walk("the other colour");
    assert_eq!(counts(&black), (1, 3));
    trainer.set(ViewPreference::RepertoireColor(Some(Color::White.into())));
    assert_eq!(trainer.matches_a_fresh_walk("White again"), imported);

    trainer.set(ViewPreference::RepertoireStudy(Some(
        RepertoireStudy::Study("s2".into()),
    )));
    let other = trainer.matches_a_fresh_walk("another study");
    assert_eq!(counts(&other), (1, 0));
    trainer.set(ViewPreference::RepertoireStudy(Some(
        RepertoireStudy::Study("s1".into()),
    )));
    assert_eq!(trainer.matches_a_fresh_walk("the first study"), imported);

    trainer.studies_changed_elsewhere(vec![study("s2", 1, &[OTHER])]);
    let deleted = trainer.matches_a_fresh_walk("deleted");
    assert_eq!(deleted, Summary::default());
}

#[gpui_kit::test]
fn the_lines_kept_follow_every_change_of_the_cards(cx: &mut gpui_kit::TestAppContext) {
    let mut trainer = Trainer::open(cx, vec![study("s1", 1, &[("c1", "1. e4 e5 2. Nf3")])]);
    assert_eq!(counts(&trainer.matches_a_fresh_walk("opened")), (0, 1));

    let elsewhere = answered(&[(STUDY, "e2e4 e7e5 g1f3", true, 5.)]);
    trainer.schedule_changed_elsewhere(elsewhere);
    let due = trainer.matches_a_fresh_walk("reviewed on another computer");
    assert_eq!(counts(&due), (1, 0));

    let hold = trainer.script.hold::<calls::ReviewRepertoireLine>();
    trainer.play("e2e4");
    trainer.play("g1f3");
    let finished = trainer.matches_a_fresh_walk("a line finished");
    assert_eq!(counts(&finished), (0, 0));
    assert!(finished.next_due.is_some());
    hold.release();
    trainer.app.cx().run_until_parked();
    let forgotten = trainer.matches_a_fresh_walk("the profile's own answer");
    assert_eq!(counts(&forgotten), (0, 1), "the script keeps no cards");

    let missed = answered(&[(STUDY, "e2e4 e7e5 g1f3", false, 0.)]);
    trainer.schedule_changed_elsewhere(missed);
    let missed = trainer.matches_a_fresh_walk("missed on another computer");
    assert_eq!(counts(&missed), (1, 0));
}
