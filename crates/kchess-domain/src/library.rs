use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::decode::{Loose, Object, object, present};
use crate::js::{self, within};
use crate::misc::constants::HistoryKind;
use crate::misc::patterns::lichess_id;
use crate::named::Named;
use crate::records::review::Judgment;
use crate::replay;
use crate::result::GameResult;
use crate::tactics::MissedTactic;
use crate::tree;

pub const MAX_STUDIES: usize = 50;
pub const MAX_CHAPTERS: usize = 64;
pub const MAX_MISTAKES: usize = 500;

use crate::variant::{Setup, Variant};

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, schemars::JsonSchema)]
#[serde(expecting = "an object")]
pub struct StudyChapter {
    pub id: String,
    pub name: String,
    pub pgn: String,
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct StudyCloud {
    pub account: String,
    pub id: String,
    pub downloaded_pgn: String,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub structure_changed: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub downloaded_at: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lichess_modified: Option<f64>,
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct Study {
    pub id: String,
    pub name: String,
    pub pgn: String,
    pub chapters: Vec<StudyChapter>,
    pub updated_at: serde_json::Number,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cloud: Option<StudyCloud>,
}

impl Study {
    pub fn chapter(&self, id: &str) -> Option<&StudyChapter> {
        self.chapters.iter().find(|chapter| chapter.id == id)
    }

    pub fn updated_at_ms(&self) -> f64 {
        self.updated_at.as_f64().unwrap_or_default()
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct StoredStudy {
    id: String,
    name: String,
    pgn: String,
    updated_at: f64,
    #[serde(default)]
    chapters: Option<Vec<Object<StoredChapter>>>,
    #[serde(default)]
    cloud: Object<StoredCloud>,
}

#[derive(Deserialize)]
struct StoredChapter {
    id: String,
    name: String,
    pgn: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct StoredCloud {
    account: String,
    id: String,
    downloaded_pgn: String,
    #[serde(default)]
    structure_changed: Loose<bool>,
    #[serde(default)]
    downloaded_at: Loose<f64>,
    #[serde(default)]
    lichess_modified: Loose<f64>,
}

fn decode_chapters(
    chapters: Option<Vec<Object<StoredChapter>>>,
    fallback: StudyChapter,
) -> Option<Vec<StudyChapter>> {
    let Some(chapters) = chapters else {
        return tree::valid_pgn(&fallback.pgn).then(|| vec![fallback]);
    };
    if chapters.is_empty() || chapters.len() > MAX_CHAPTERS {
        return None;
    }
    chapters
        .into_iter()
        .map(|Object(chapter)| {
            let StoredChapter { id, name, pgn } = chapter?;
            tree::valid_pgn(&pgn).then_some(StudyChapter { id, name, pgn })
        })
        .collect()
}

pub fn decode_study(raw: &Value) -> Option<Study> {
    study_of(object(raw)?)
}

fn study_of(item: StoredStudy) -> Option<Study> {
    let chapters = decode_chapters(
        item.chapters,
        StudyChapter {
            id: item.id.clone(),
            name: item.name.clone(),
            pgn: item.pgn,
        },
    )?;
    let cloud = item.cloud.0.and_then(|cloud| {
        lichess_id(&cloud.id).then(|| StudyCloud {
            account: cloud.account,
            id: cloud.id,
            downloaded_pgn: cloud.downloaded_pgn,
            structure_changed: cloud.structure_changed.0 == Some(true),
            downloaded_at: cloud.downloaded_at.0,
            lichess_modified: cloud.lichess_modified.0,
        })
    });
    Some(Study {
        id: item.id,
        name: item.name,
        pgn: chapters[0].pgn.clone(),
        chapters,
        updated_at: float(item.updated_at),
        cloud,
    })
}

#[derive(Deserialize)]
struct StoredStudies {
    #[serde(default, deserialize_with = "present")]
    version: Option<Value>,
    #[serde(default)]
    items: Loose<Vec<Object<StoredStudy>>>,
}

pub fn decode_studies(raw: &Value) -> Option<Vec<Study>> {
    let doc: StoredStudies = object(raw)?;
    let version = js::to_number(doc.version.as_ref());
    if doc.version.is_none() || !(version == 1.0 || version == 2.0) {
        return None;
    }
    Some(
        doc.items
            .0?
            .into_iter()
            .take(MAX_STUDIES)
            .filter_map(|Object(study)| study_of(study?))
            .collect(),
    )
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct PlayedGame {
    pub id: String,
    pub source: HistoryKind,
    pub started_at: f64,
    pub updated_at: f64,
    pub white: String,
    pub black: String,
    pub result: GameResult,
    pub reason: String,
    pub finished: bool,
    pub setup: Setup,
    pub moves: Vec<String>,
    pub time_control: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub clock_summary: Option<String>,
}

impl PlayedGame {
    pub fn player_side(&self) -> Option<shakmaty::Color> {
        use crate::games::computer::PLAYER;
        if self.source != HistoryKind::Computer {
            None
        } else if self.white == PLAYER {
            Some(shakmaty::Color::White)
        } else if self.black == PLAYER {
            Some(shakmaty::Color::Black)
        } else {
            None
        }
    }

    pub fn outcome(&self) -> &'static str {
        if self.source == HistoryKind::Clock {
            return "clock";
        }
        match self.result.winner() {
            Some(winner) => match self.player_side() {
                None => crate::color::name(winner),
                Some(you) if you == winner => "win",
                Some(_) => "loss",
            },
            None if self.result == GameResult::Draw => "draw",
            None if !self.finished => "ongoing",
            None => "unfinished",
        }
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct StoredGame {
    id: String,
    source: String,
    started_at: f64,
    updated_at: f64,
    result: String,
    finished: bool,
    white: String,
    black: String,
    reason: String,
    time_control: String,
    #[serde(default, deserialize_with = "present")]
    clock_summary: Option<String>,
    setup: Object<StoredSetup>,
    moves: Vec<String>,
}

#[derive(Deserialize)]
struct StoredSetup {
    variant: String,
    fen: String,
}

pub fn decode_archived_game(raw: &Value) -> Option<PlayedGame> {
    let g: StoredGame = object(raw)?;
    let id = within(g.id, 80)?;
    let source = HistoryKind::from_key(&g.source)?;
    let result = GameResult::from_key(&g.result)?;
    let white = within(g.white, 200)?;
    let black = within(g.black, 200)?;
    let reason = within(g.reason, 200)?;
    let time_control = within(g.time_control, 200)?;
    let clock_summary = match g.clock_summary {
        None => None,
        Some(summary) => Some(within(summary, 200)?),
    };
    let setup = g.setup.0?;
    let variant = Variant::from_key(&setup.variant)?;
    let fen = within(setup.fen, 120)?;
    if g.moves.len() > 1024 || g.moves.iter().any(|m| js::utf16_len(m) > 10) {
        return None;
    }
    if replay::replay_setup_count(variant, &fen, &g.moves) != Some(g.moves.len()) {
        return None;
    }
    Some(PlayedGame {
        id,
        source,
        started_at: g.started_at,
        updated_at: g.updated_at,
        white,
        black,
        result,
        reason,
        finished: g.finished,
        setup: Setup { variant, fen },
        moves: g.moves,
        time_control,
        clock_summary,
    })
}

pub const MAX_ARCHIVED_GAMES: usize = 500;

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct Drill {
    pub id: String,
    pub fen: String,
    pub solution: Vec<String>,
    pub judgment: Named<Judgment>,
    pub due_at: serde_json::Number,
    pub streak: serde_json::Number,
    pub attempts: serde_json::Number,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub variant: Option<Variant>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tactic: Option<MissedTactic>,
}

impl Drill {
    pub fn due_at_ms(&self) -> f64 {
        self.due_at.as_f64().unwrap_or_default()
    }

    pub fn streak(&self) -> f64 {
        self.streak.as_f64().unwrap_or_default()
    }

    pub fn attempts(&self) -> f64 {
        self.attempts.as_f64().unwrap_or_default()
    }
}

fn float(n: f64) -> serde_json::Number {
    serde_json::Number::from_f64(n).unwrap_or_else(|| 0.into())
}

#[derive(Deserialize)]
struct StoredMistakes {
    #[serde(default)]
    version: Loose<f64>,
    #[serde(default)]
    items: Loose<Vec<Object<StoredDrill>>>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct StoredDrill {
    id: String,
    fen: String,
    solution: Vec<String>,
    #[serde(default)]
    variant: Option<String>,
    due_at: f64,
    streak: f64,
    attempts: f64,
    #[serde(default)]
    tactic: Loose<String>,
    #[serde(default, deserialize_with = "present")]
    judgment: Option<Value>,
}

pub fn decode_mistakes(raw: &Value) -> Option<Vec<Drill>> {
    let doc: StoredMistakes = object(raw)?;
    if doc.version.0 != Some(1.0) {
        return None;
    }
    Some(
        doc.items
            .0?
            .into_iter()
            .take(MAX_MISTAKES)
            .filter_map(|Object(item)| drill_of(item?))
            .collect(),
    )
}

fn drill_of(item: StoredDrill) -> Option<Drill> {
    let variant = match item.variant {
        None => None,
        Some(variant) => Some(Variant::from_key(&variant)?),
    };
    let solution = item.solution;
    let playable = match variant {
        Some(variant) => replay::replay_setup_count(variant, &item.fen, &solution)? + 1,
        None => replay::replay_positions_count(&item.fen, &solution),
    };
    if playable != solution.len() + 1 {
        return None;
    }
    let whole = |n: f64| (n.fract() == 0.0).then_some(n);
    Some(Drill {
        judgment: Named::from(js::to_string(item.judgment.as_ref())),
        id: item.id,
        fen: item.fen,
        solution,
        due_at: float(item.due_at),
        streak: float(whole(item.streak)?),
        attempts: float(whole(item.attempts)?),
        variant,
        tactic: item.tactic.0.as_deref().and_then(MissedTactic::from_key),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    const START: &str = "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1";

    fn game(moves: &[&str]) -> Value {
        json!({
            "id": "g1", "source": "board", "startedAt": 1, "updatedAt": 2,
            "white": "A", "black": "B", "result": "*", "reason": "", "finished": false,
            "setup": { "variant": "standard", "fen": START }, "moves": moves, "timeControl": "-",
        })
    }

    #[test]
    fn stored_played_games_keep_their_result_strings() {
        for result in ["*", "1-0", "0-1", "1/2-1/2"] {
            let stored = json!({
                "id": "g1", "source": "computer", "startedAt": 1.5, "updatedAt": 2.5,
                "white": "You", "black": "Stockfish", "result": result, "reason": "Checkmate",
                "finished": true, "setup": { "variant": "standard", "fen": START },
                "moves": ["e2e4"], "timeControl": "-",
            });
            let game = decode_archived_game(&stored).unwrap();
            assert_eq!(game.result.as_str(), result);
            assert_eq!(serde_json::to_value(&game).unwrap(), stored);
            assert_eq!(serde_json::from_value::<PlayedGame>(stored).unwrap(), game);
        }
        for result in ["draw", "", "½-½", "1–0"] {
            let mut stored = game(&[]);
            stored["result"] = json!(result);
            assert_eq!(decode_archived_game(&stored), None, "{result}");
        }
    }

    #[test]
    fn studies_drop_invalid_chapters_and_keep_cloud_links() {
        let doc = json!({ "version": 2, "items": [
            { "id": "s", "name": "S", "pgn": "1. e4 *", "updatedAt": 1,
              "cloud": { "account": "a", "id": "abcdEFGH", "downloadedPgn": "", "structureChanged": true } },
            { "id": "bad", "name": "B", "pgn": "1. e5 *", "updatedAt": 1 },
        ]});
        let studies = decode_studies(&doc).unwrap();
        assert_eq!(studies.len(), 1);
        assert!(studies[0].cloud.as_ref().unwrap().structure_changed);
        assert_eq!(studies[0].chapters[0].id, "s");
    }

    #[test]
    fn a_stored_study_reads_back_as_the_library_writes_it() {
        let stored = json!({ "updatedAt": 7, "pgn": "1. e4 *", "name": "S", "id": "s",
            "cloud": { "account": "a", "id": "abcdEFGH", "downloadedPgn": "1. e4 *", "structureChanged": false } });
        assert_eq!(
            serde_json::to_string(&decode_study(&stored).unwrap()).unwrap(),
            r#"{"id":"s","name":"S","pgn":"1. e4 *","chapters":[{"id":"s","name":"S","pgn":"1. e4 *"}],"updatedAt":7.0,"cloud":{"account":"a","id":"abcdEFGH","downloadedPgn":"1. e4 *"}}"#
        );
        let broken = json!({ "id": "s", "name": "S", "pgn": "*", "updatedAt": 1, "cloud": { "id": "short" } });
        assert_eq!(decode_study(&broken).unwrap().cloud, None);
    }

    #[test]
    fn a_drill_keeps_its_tactic_and_survives_an_unknown_one() {
        let tactic = |tactic: Value| {
            let doc = json!({ "version": 1, "items": [
                { "id": "m", "fen": START, "solution": ["e2e4"], "dueAt": 1, "streak": 0,
                  "attempts": 0, "tactic": tactic },
            ]});
            decode_mistakes(&doc).unwrap()[0].tactic
        };
        assert_eq!(tactic(json!("missedFork")), Some(MissedTactic::MissedFork));
        assert_eq!(tactic(json!("skewer")), None);
        assert_eq!(tactic(Value::Null), None);
    }

    #[test]
    fn a_drill_keeps_its_judgment_text() {
        let judgment = |judgment: Value| {
            let mut item = json!({ "id": "m", "fen": START, "solution": ["e2e4"], "dueAt": 1,
                                   "streak": 0, "attempts": 0 });
            if !judgment.is_null() {
                item["judgment"] = judgment;
            }
            let drill =
                decode_mistakes(&json!({ "version": 1, "items": [item] })).unwrap()[0].clone();
            let written = serde_json::to_value(&drill).unwrap();
            let read: Drill = serde_json::from_value(written.clone()).unwrap();
            assert_eq!(read, drill);
            (drill.judgment, written["judgment"].clone())
        };
        for known in Judgment::ALL {
            let (read, written) = judgment(json!(known.as_str()));
            assert_eq!(
                (read.known(), written),
                (Some(*known), json!(known.as_str()))
            );
        }
        let (read, written) = judgment(json!("dubious"));
        assert_eq!((read.known(), written), (None, json!("dubious")));
        let (read, written) = judgment(Value::Null);
        assert_eq!((read.known(), written), (None, json!("undefined")));
    }

    #[test]
    fn a_cloud_link_needs_an_eight_character_id() {
        let cloud = |id: &str| {
            let stored = json!({ "id": "s", "name": "S", "pgn": "*", "updatedAt": 1,
                "cloud": { "account": "a", "id": id, "downloadedPgn": "" } });
            decode_study(&stored).unwrap().cloud.map(|cloud| cloud.id)
        };
        assert_eq!(cloud("abcdEFG1").as_deref(), Some("abcdEFG1"));
        for broken in ["abcd-FGH", "abcdEFG", "abcdEFGH1", ""] {
            assert_eq!(cloud(broken), None, "{broken:?}");
        }
    }

    #[test]
    fn a_study_library_has_a_known_version_and_its_items() {
        let study = json!({ "id": "s", "name": "S", "pgn": "1. e4 *", "updatedAt": 1 });
        let count = |doc: Value| decode_studies(&doc).map(|studies| studies.len());
        assert_eq!(count(json!({ "version": 1, "items": [study] })), Some(1));
        assert_eq!(count(json!({ "version": 2, "items": [study] })), Some(1));
        assert_eq!(count(json!({ "version": 3, "items": [study] })), None);
        assert_eq!(count(json!({ "items": [study] })), None);
        assert_eq!(count(json!({ "version": 2 })), None);
        assert_eq!(count(json!({ "version": 2, "items": {} })), None);
    }

    #[test]
    fn a_played_game_holds_1024_moves_at_most() {
        let shuffle = |count: usize| {
            ["g1f3", "g8f6", "f3g1", "f6g8"]
                .iter()
                .cycle()
                .take(count)
                .copied()
                .collect::<Vec<_>>()
        };
        let kept = decode_archived_game(&game(&shuffle(1024))).expect("1024 moves are kept");
        assert_eq!(kept.moves.len(), 1024);
        assert!(decode_archived_game(&game(&shuffle(1025))).is_none());
    }

    #[test]
    fn a_variant_drill_is_kept_when_its_solution_is_playable() {
        let drills = |solution: Value| {
            decode_mistakes(&json!({ "version": 1, "items": [
                { "id": "m", "fen": START, "variant": "atomic", "solution": solution,
                  "dueAt": 1, "streak": 0, "attempts": 0 },
            ]}))
            .unwrap()
        };
        let kept = drills(json!(["e2e4", "e7e5"]));
        assert_eq!(kept.len(), 1);
        assert_eq!(kept[0].variant, Some(Variant::Atomic));
        assert!(drills(json!(["e2e4", "e2e4"])).is_empty());
    }

    #[test]
    fn a_played_game_keeps_its_variant() {
        let mut atomic = game(&["e2e4"]);
        atomic["setup"]["variant"] = json!("atomic");
        assert_eq!(
            decode_archived_game(&atomic).unwrap().setup.variant,
            Variant::Atomic
        );
        atomic["setup"]["variant"] = json!("shogi");
        assert!(decode_archived_game(&atomic).is_none());
    }

    mod by_value {
        use super::super::*;
        use crate::js::string;
        use serde_json::{Map, Value};

        fn text(v: Option<&Value>, max: usize) -> Option<&str> {
            match v {
                Some(Value::String(s)) if js::utf16_len(s) <= max => Some(s),
                _ => None,
            }
        }

        fn finite(v: Option<&Value>) -> Option<f64> {
            match v {
                Some(Value::Number(n)) => n.as_f64(),
                _ => None,
            }
        }

        fn is_variant(v: Option<&Value>) -> Option<Variant> {
            string(v).and_then(Variant::from_key)
        }

        fn object(v: Option<&Value>) -> Option<&Map<String, Value>> {
            match v {
                Some(Value::Object(map)) => Some(map),
                _ => None,
            }
        }

        pub(super) fn decode_archived_game(raw: &Value) -> Option<PlayedGame> {
            let g = object(Some(raw))?;
            let id = text(g.get("id"), 80)?;
            let source = string(g.get("source")).and_then(HistoryKind::from_key)?;
            let started_at = finite(g.get("startedAt"))?;
            let updated_at = finite(g.get("updatedAt"))?;
            let result = string(g.get("result")).and_then(GameResult::from_key)?;
            let Some(Value::Bool(finished)) = g.get("finished") else {
                return None;
            };
            let white = text(g.get("white"), 200)?;
            let black = text(g.get("black"), 200)?;
            let reason = text(g.get("reason"), 200)?;
            let time_control = text(g.get("timeControl"), 200)?;
            let clock_summary = match g.get("clockSummary") {
                None => None,
                some => Some(text(some, 200)?),
            };
            if js::falsy(g.get("setup")) {
                return None;
            }
            let setup = object(g.get("setup"))?;
            let variant = is_variant(setup.get("variant"))?;
            let fen = text(setup.get("fen"), 120)?;
            let Some(Value::Array(moves)) = g.get("moves") else {
                return None;
            };
            if moves.len() > 1024 {
                return None;
            }
            let moves: Vec<&str> = moves
                .iter()
                .map(|m| text(Some(m), 10))
                .collect::<Option<_>>()?;
            if replay::replay_setup_count(variant, fen, &moves) != Some(moves.len()) {
                return None;
            }
            Some(PlayedGame {
                id: id.into(),
                source,
                started_at,
                updated_at,
                white: white.into(),
                black: black.into(),
                result,
                reason: reason.into(),
                finished: *finished,
                setup: Setup {
                    variant,
                    fen: fen.into(),
                },
                moves: moves.into_iter().map(String::from).collect(),
                time_control: time_control.into(),
                clock_summary: clock_summary.map(String::from),
            })
        }
    }

    fn recorded_game() -> Value {
        json!({
            "id": "g1", "source": "computer", "startedAt": 1.5, "updatedAt": 2,
            "white": "You", "black": "Stockfish", "result": "1-0", "reason": "Checkmate",
            "finished": true, "setup": { "variant": "atomic", "fen": START },
            "moves": ["e2e4", "e7e5"], "timeControl": "5+0", "clockSummary": "1:00 0:59",
        })
    }

    #[test]
    fn played_games_read_as_before() {
        let mut checked = 0;
        for case in crate::decode::cases::variants(&recorded_game()) {
            assert_eq!(
                decode_archived_game(&case),
                by_value::decode_archived_game(&case),
                "{case}"
            );
            checked += 1;
        }
        assert!(checked > 350, "{checked}");
        assert!(decode_archived_game(&recorded_game()).is_some());
    }
}
