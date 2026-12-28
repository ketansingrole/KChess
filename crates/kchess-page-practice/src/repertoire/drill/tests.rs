use super::super::lines::leads_to;
use super::super::{
    FIRST_REPLY, LOOKUP_BUDGET, NEXT_LINE, REPLY, Repertoire, RepertoireAction, choose_opening,
};
use crate::game::tree::child_path;
use crate::prefs::ViewPreference;
use gpui_kit::{AppContext as _, Context, Entity};
use kchess_contracts::calls;
use kchess_contracts::types::{
    Library, OpeningChoice, PositionLookup, RepertoireSchedule, RepertoireStudy, Study,
};
use kchess_domain::training::repertoire_lines::leaves;
use kchess_domain::training::repetition::{self, DAY_MS};
use kchess_ui_app::scripted::{Hold, Script};
use kchess_ui_board::testing::Started;
use serde_json::json;
use shakmaty::{CastlingMode, Color, Position as _};
use std::time::Duration;

const SICILIAN: [&str; 6] = ["e2e4", "c7c5", "g1f3", "d7d6", "d2d4", "c5d4"];
const FRENCH: [&str; 3] = ["e2e4", "e7e6", "d2d4"];

struct Drill {
    app: Started,
    script: Script,
    page: Entity<Repertoire>,
}

#[derive(Debug, PartialEq)]
struct Prepared {
    tree: String,
    note: String,
    target: Option<String>,
    due: usize,
    next_due: Option<f64>,
}

#[derive(Debug, PartialEq)]
struct Seen {
    at: Option<(usize, String)>,
    board: String,
    hints: usize,
    missed: bool,
    tally: (u32, u32, u32),
}

fn moves_at(fen: &str) -> Vec<String> {
    kchess_domain::rules::standard_from_fen(fen)
        .expect("a position")
        .legal_moves()
        .iter()
        .map(|chosen| chosen.to_uci(CastlingMode::Standard).to_string())
        .collect()
}

fn popular(call: &calls::PositionLookup) -> PositionLookup {
    let moves: Vec<_> = moves_at(call.fen.as_str())
        .into_iter()
        .take(4)
        .map(|uci| json!({ "uci": uci, "san": uci, "white": 300, "draws": 100, "black": 300 }))
        .collect();
    serde_json::from_value(json!({
        "kind": call.kind, "fen": call.fen, "fetchedAt": 0, "moves": moves,
        "cached": false, "stale": false,
    }))
    .expect("a lookup")
}

fn opening(name: &str, moves: &[&str]) -> OpeningChoice {
    OpeningChoice {
        name: name.into(),
        moves: moves.iter().map(ToString::to_string).collect(),
    }
}

fn overdue(lines: &[&str]) -> RepertoireSchedule {
    let mut schedule = RepertoireSchedule::default();
    for (days, line) in lines.iter().enumerate() {
        let at = kchess_games::now_ms() as f64 - (30. - days as f64) * DAY_MS;
        for key in ["opening:Sicilian:white", "opening:Sicilian:black"] {
            repetition::record(&mut schedule, key, line, true, at).expect("a card");
        }
    }
    schedule
}

impl Drill {
    fn open(cx: &mut gpui_kit::TestAppContext, schedule: RepertoireSchedule) -> Drill {
        let (mut app, script) = Started::scripted(cx);
        script
            .answer::<calls::PracticeLibrary>(Library {
                repertoire_schedule: schedule.clone(),
                ..Library::default()
            })
            .answer::<calls::RecordRepertoireMiss>(Default::default())
            .answer::<calls::ReviewRepertoireLine>(schedule);
        let page = app.with_window(|window, cx| {
            crate::studies::init(&Library::default(), cx);
            let study = RepertoireStudy::Study("none".into());
            crate::prefs::set(cx, ViewPreference::RepertoireStudy(Some(study)));
            crate::prefs::set(
                cx,
                ViewPreference::RepertoireColor(Some(Color::White.into())),
            );
            cx.new(|cx| Repertoire::new(window, cx))
        });
        let mut drill = Drill { app, script, page };
        drill.explorer_fails_at(None);
        drill.settle();
        drill
    }

    fn explorer_fails_at(&mut self, failing: Option<usize>) {
        let mut asked = 0;
        self.script.on::<calls::PositionLookup>(move |call| {
            asked += 1;
            if failing == Some(asked) {
                return Err(kchess_contracts::CoreError::new(
                    kchess_contracts::said::Said::data(String::from("Lichess is busy")),
                ));
            }
            Ok(popular(&call))
        });
    }

    fn settle(&mut self) {
        self.app.cx().run_until_parked();
    }

    fn wait(&mut self, time: Duration) {
        self.app.cx().executor().advance_clock(time);
        self.settle();
    }

    fn on_page<R>(
        &mut self,
        work: impl FnOnce(&mut Repertoire, &mut Context<Repertoire>) -> R,
    ) -> R {
        let page = self.page.clone();
        self.app
            .with_window(move |_, cx| page.update(cx, |page, cx| work(page, cx)))
    }

    fn act(&mut self, action: RepertoireAction) {
        let page = self.page.clone();
        self.app.with_window(move |window, cx| {
            page.update(cx, |page, cx| page.act(action, window, cx))
        });
        self.settle();
    }

    fn actions(&mut self) -> Vec<RepertoireAction> {
        self.on_page(|page, cx| page.actions(cx))
    }

    fn set(&mut self, preference: ViewPreference) {
        self.on_page(|_, cx| crate::prefs::set(cx, preference));
        self.settle();
    }

    fn color(&mut self, color: Color) {
        self.set(ViewPreference::RepertoireColor(Some(color.into())));
    }

    fn drill(&mut self, choice: OpeningChoice) {
        self.on_page(|_, cx| choose_opening(choice, cx));
        self.settle();
    }

    fn sicilian(&mut self) {
        self.drill(opening("Sicilian", &SICILIAN));
    }

    fn release_all(&mut self, hold: &Hold) {
        for _ in 0..LOOKUP_BUDGET {
            if hold.waiting() == 0 {
                break;
            }
            hold.release_one(hold.held() - 1);
            self.settle();
        }
        assert_eq!(hold.waiting(), 0);
        assert!(!self.on_page(|page, _| page.preparing));
    }

    fn yours(&mut self) -> Option<String> {
        self.on_page(|page, cx| {
            if !page.your_turn(cx) {
                return None;
            }
            let (_, path) = page.at.clone()?;
            let node = page.node()?;
            let on_target = page.target.as_ref().and_then(|target| {
                node.children
                    .iter()
                    .find(|child| leads_to(&child_path(&path, &child.uci), target))
            });
            on_target
                .or(node.children.first())
                .map(|child| child.uci.clone())
        })
    }

    fn play(&mut self, uci: &str) {
        self.on_page(|page, cx| page.play(uci, cx));
        self.settle();
    }

    fn play_until(&mut self, plies: usize) {
        for _ in 0..40 {
            if self.plies() >= plies {
                return;
            }
            match self.yours() {
                Some(uci) => self.play(&uci),
                None => self.wait(REPLY),
            }
        }
        panic!("never reached ply {plies}");
    }

    fn finish(&mut self) {
        for _ in 0..40 {
            if self.seen().tally.0 > 0 {
                return;
            }
            match self.yours() {
                Some(uci) => self.play(&uci),
                None => self.wait(REPLY),
            }
        }
        panic!("the line never ends");
    }

    fn path(&mut self) -> String {
        self.on_page(|page, _| page.at.clone()).expect("a line").1
    }

    fn plies(&mut self) -> usize {
        self.path().split_whitespace().count()
    }

    fn feedback(&mut self) -> Option<String> {
        self.on_page(|page, _| page.feedback.as_ref().map(|feedback| feedback.text.clone()))
    }

    fn seen(&mut self) -> Seen {
        self.on_page(|page, cx| Seen {
            at: page.at.clone(),
            board: page.board.read(cx).state().fen.clone(),
            hints: page.hint.len(),
            missed: page.line_missed,
            tally: (page.lines, page.correct, page.wrong),
        })
    }

    fn prepared(&mut self) -> Prepared {
        self.on_page(|page, cx| {
            assert!(!page.preparing);
            let summary = page.summary(cx);
            Prepared {
                tree: page.drill.as_ref().expect("the tree").to_pgn(),
                note: page.note.clone(),
                target: page.target.clone(),
                due: summary.due,
                next_due: summary.next_due,
            }
        })
    }

    fn reviewed(&mut self) -> Vec<String> {
        self.script
            .calls::<calls::ReviewRepertoireLine>()
            .iter()
            .map(|call| call[1].as_str().expect("a line").to_string())
            .collect()
    }
}

fn a_line_past_the_opening(cx: &mut gpui_kit::TestAppContext, color: Color) -> String {
    let mut drill = Drill::open(cx, RepertoireSchedule::default());
    drill.color(color);
    drill.sicilian();
    let tree = drill.on_page(|page, _| page.drill.clone()).expect("a tree");
    leaves(&tree).pop().expect("a line")
}

#[gpui_kit::test]
fn an_opening_is_played_while_its_popular_replies_are_looked_up(cx: &mut gpui_kit::TestAppContext) {
    let mut drill = Drill::open(cx, RepertoireSchedule::default());
    let hold = drill.script.hold::<calls::PositionLookup>();
    drill.sicilian();
    assert_eq!(hold.waiting(), 1, "no lookup has finished");
    assert_eq!(drill.yours().as_deref(), Some("e2e4"));
    assert_eq!(drill.feedback(), None, "whether a line is due is not known");

    drill.play_until(SICILIAN.len());
    assert_eq!(drill.feedback().as_deref(), Some("d4 ✓"));
    let waiting = drill.seen();
    assert_eq!(waiting.tally, (0, 3, 0));
    assert_eq!(drill.actions(), [RepertoireAction::Restart]);
    drill.wait(Duration::from_secs(60));
    drill.play("a2a3");
    assert_eq!(drill.seen(), waiting, "nothing ends, repeats or is counted");
    assert!(drill.reviewed().is_empty());

    drill.release_all(&hold);
    assert_eq!(drill.path(), SICILIAN.join(" "));
    assert!(drill.yours().is_some(), "the drill goes on from there");
    drill.finish();
    let reviewed = drill.reviewed();
    assert_eq!(reviewed.len(), 1);
    assert!(reviewed[0].starts_with(&format!("{} ", SICILIAN.join(" "))));
}

#[gpui_kit::test]
fn popular_replies_arriving_at_any_moment_change_nothing_on_the_board(
    cx: &mut gpui_kit::TestAppContext,
) {
    for color in [Color::White, Color::Black] {
        let line = a_line_past_the_opening(cx, color);
        let schedule = overdue(&[&line, &SICILIAN.join(" ")]);
        let expected = {
            let mut drill = Drill::open(cx, schedule.clone());
            drill.color(color);
            drill.sicilian();
            assert_eq!(drill.feedback().as_deref(), Some("Line due for review"));
            drill.prepared()
        };
        assert_eq!(expected.target.as_deref(), Some(line.as_str()));
        assert_eq!(expected.due, 1);
        for plies in 0..=SICILIAN.len() {
            let mut drill = Drill::open(cx, schedule.clone());
            drill.color(color);
            let hold = drill.script.hold::<calls::PositionLookup>();
            drill.sicilian();
            assert_eq!(drill.on_page(|page, cx| page.summary(cx).due), 0);
            drill.play_until(plies);
            drill.wait(Duration::from_millis(200));
            let before = drill.seen();
            drill.release_all(&hold);
            assert_eq!(drill.seen(), before, "{color:?} after {plies} plies");
            assert_eq!(drill.prepared(), expected, "{color:?} after {plies} plies");
            assert!(drill.feedback().is_some());
            if plies < SICILIAN.len() && drill.yours().is_none() {
                drill.wait(REPLY - Duration::from_millis(200));
                assert_eq!(drill.plies(), plies + 1, "the reply is not put off");
            }
            drill.finish();
            assert_eq!(drill.reviewed(), [line.as_str()], "{color:?} {plies}");
        }
    }
}

#[gpui_kit::test]
fn a_failed_lookup_leaves_what_was_found_and_says_so(cx: &mut gpui_kit::TestAppContext) {
    for failing in [1, 2, LOOKUP_BUDGET] {
        let expected = {
            let mut drill = Drill::open(cx, RepertoireSchedule::default());
            drill.explorer_fails_at(Some(failing));
            drill.sicilian();
            drill.prepared()
        };
        assert!(expected.note.contains("Lichess is busy"), "{expected:?}");
        for plies in [0, 3, SICILIAN.len()] {
            let mut drill = Drill::open(cx, RepertoireSchedule::default());
            drill.explorer_fails_at(Some(failing));
            let hold = drill.script.hold::<calls::PositionLookup>();
            drill.sicilian();
            drill.play_until(plies);
            drill.release_all(&hold);
            assert_eq!(drill.prepared(), expected, "{failing} after {plies} plies");
            assert_eq!(drill.script.count::<calls::PositionLookup>(), failing);
            let ends = failing == 1 && plies == SICILIAN.len();
            assert_eq!(drill.seen().tally.0, u32::from(ends), "{failing} {plies}");
            drill.finish();
            assert_eq!(drill.feedback().as_deref(), Some("End of this line"));
            assert_eq!(drill.reviewed().len(), 1);
            if failing == 1 {
                assert_eq!(drill.reviewed(), [SICILIAN.join(" ")]);
            }
            drill.wait(NEXT_LINE);
            assert_eq!(drill.plies(), 0, "the next line starts");
        }
    }
}

#[gpui_kit::test]
fn a_mistake_a_hint_and_a_restart_while_looking_up_count_as_ever(
    cx: &mut gpui_kit::TestAppContext,
) {
    let mut drill = Drill::open(cx, RepertoireSchedule::default());
    let hold = drill.script.hold::<calls::PositionLookup>();
    drill.sicilian();
    drill.act(RepertoireAction::ShowMove);
    assert_eq!((drill.seen().hints, drill.seen().missed), (1, true));
    drill.act(RepertoireAction::Restart);
    assert_eq!((drill.seen().hints, drill.seen().missed), (0, false));
    drill.play_until(2);
    drill.play("a2a3");
    assert_eq!(drill.feedback().as_deref(), Some("Not in your repertoire"));
    assert_eq!(drill.script.count::<calls::RecordRepertoireMiss>(), 1);
    let missed = drill.seen();
    assert_eq!(missed.tally, (0, 1, 1));
    assert_eq!((missed.hints, missed.missed), (1, true));
    drill.release_all(&hold);
    assert_eq!(drill.seen(), missed, "the answer stays drawn");
    assert_eq!(drill.feedback().as_deref(), Some("Not in your repertoire"));
    drill.finish();
    let reviewed = drill.script.calls::<calls::ReviewRepertoireLine>();
    assert_eq!(reviewed[0][2], false, "answered wrong");
    drop(drill);

    let mut drill = Drill::open(cx, RepertoireSchedule::default());
    let hold = drill.script.hold::<calls::PositionLookup>();
    drill.sicilian();
    drill.play_until(SICILIAN.len());
    drill.act(RepertoireAction::Restart);
    assert_eq!((drill.plies(), drill.feedback()), (0, None));
    assert_eq!(hold.waiting(), 1, "looked up once");
    drill.release_all(&hold);
    assert_eq!(drill.plies(), 0);
    assert_eq!(drill.feedback().as_deref(), Some("New line"));
    assert_eq!(drill.script.count::<calls::PositionLookup>(), LOOKUP_BUDGET);
}

#[gpui_kit::test]
fn another_choice_while_looking_up_drops_the_first(cx: &mut gpui_kit::TestAppContext) {
    let expected = |cx: &mut gpui_kit::TestAppContext, color, choice| {
        let mut drill = Drill::open(cx, RepertoireSchedule::default());
        drill.color(color);
        drill.drill(choice);
        drill.prepared()
    };
    let black = expected(cx, Color::Black, opening("Sicilian", &SICILIAN));
    let french = expected(cx, Color::Black, opening("French", &FRENCH));

    let mut drill = Drill::open(cx, RepertoireSchedule::default());
    let hold = drill.script.hold::<calls::PositionLookup>();
    drill.sicilian();
    drill.play_until(SICILIAN.len());
    drill.color(Color::Black);
    assert_eq!((drill.plies(), drill.yours()), (0, None));
    assert_eq!(hold.waiting(), 1, "White's lookup is dropped");
    drill.wait(FIRST_REPLY);
    assert_eq!(drill.yours().as_deref(), Some("c7c5"));
    drill.release_all(&hold);
    assert_eq!(drill.prepared(), black);

    drill.color(Color::White);
    drill.color(Color::Black);
    drill.play_until(3);
    drill.drill(opening("French", &FRENCH));
    assert_eq!((drill.plies(), hold.waiting()), (0, 1));
    drill.play_until(FRENCH.len());
    drill.release_all(&hold);
    assert_eq!(drill.prepared(), french);
    assert_eq!(drill.path(), FRENCH.join(" "));

    drill.sicilian();
    drill.play_until(2);
    drill.set(ViewPreference::RepertoireStudy(Some(
        RepertoireStudy::Study("gone".into()),
    )));
    assert_eq!(hold.waiting(), 0, "a study needs no lookup");
    assert_eq!(drill.on_page(|page, _| page.roots.len()), 0);
}

#[gpui_kit::test]
fn an_opening_is_saved_only_with_its_popular_replies(cx: &mut gpui_kit::TestAppContext) {
    let mut drill = Drill::open(cx, RepertoireSchedule::default());
    let hold = drill.script.hold::<calls::PositionLookup>();
    drill.sicilian();
    for plies in [0, 2, SICILIAN.len()] {
        drill.play_until(plies);
        assert!(!drill.actions().contains(&RepertoireAction::Save));
    }
    let page = drill.page.clone();
    drill.app.with_window(|window, cx| {
        page.update(cx, |page, cx| page.save_opening(window, cx));
    });
    assert!(!drill.on_page(|page, _| page.saving));
    drill.release_all(&hold);
    assert!(drill.actions().contains(&RepertoireAction::Save));
}

#[gpui_kit::test]
fn a_review_under_way_does_not_hold_up_the_opening_chosen_next(cx: &mut gpui_kit::TestAppContext) {
    let mut drill = Drill::open(cx, RepertoireSchedule::default());
    let hold = drill.script.hold::<calls::PositionLookup>();
    drill.on_page(|page, _| {
        page.studies = Vec::<Study>::new();
        page.reviewing = true;
    });
    drill.sicilian();
    assert_eq!(drill.yours().as_deref(), Some("e2e4"));
    drill.release_all(&hold);
    assert_eq!(drill.feedback().as_deref(), Some("New line"));
}

#[gpui_kit::test]
fn an_opening_without_a_playable_move_goes_on_with_the_popular_ones(
    cx: &mut gpui_kit::TestAppContext,
) {
    for pause in [Duration::ZERO, FIRST_REPLY] {
        let mut drill = Drill::open(cx, RepertoireSchedule::default());
        let hold = drill.script.hold::<calls::PositionLookup>();
        drill.drill(opening("Unreadable", &["e2e5"]));
        drill.wait(pause);
        assert_eq!((drill.plies(), drill.yours()), (0, None));
        drill.release_all(&hold);
        drill.wait(FIRST_REPLY);
        assert_eq!(drill.plies(), 0, "the first move is still the player's");
        assert!(drill.yours().is_some());
        assert_eq!(drill.feedback().as_deref(), Some("New line"));
    }
}
