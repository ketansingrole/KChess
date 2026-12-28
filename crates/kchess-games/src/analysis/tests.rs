use kchess_contracts::ErrorKind;
use kchess_contracts::types::AnalysisReason;

use super::*;

const START: &str = kchess_domain::rules::INITIAL_FEN;
const ONE_REPLY: &str = "4k3/8/8/8/8/8/3PP2P/r3K3 w - - 0 1";
const TWO_REPLIES: &str = "4k3/8/8/8/8/8/4P2P/r3K3 w - - 0 1";

fn subject(moves: &[&str]) -> Subject {
    Subject {
        root_fen: START.into(),
        moves: moves.iter().map(|uci| (*uci).to_string()).collect(),
        fen: format!("after {}", moves.len()),
        threat_fen: None,
        variant: None,
    }
}

const WANTED: Wanted = Wanted {
    engine_on: true,
    lines: 3,
    infinite: false,
    allowed: true,
    beside: false,
    over: false,
};

fn engine() -> AnalysisEngine {
    let mut engine = AnalysisEngine::new(8);
    engine.status(Some(
        serde_json::from_value(serde_json::json!({
            "ready": true, "path": "", "bundled": true, "canDownload": false,
            "managed": {"installed": false, "path": "", "bytes": 0},
            "identity": "stockfish",
        }))
        .expect("a status"),
    ));
    engine
}

fn finished(subject: &Subject, lines: usize) -> AnalysisUpdate {
    AnalysisUpdate {
        id: 1,
        fen: subject.searched_fen().into(),
        depth: 26.,
        nps: None,
        lines: (1..=lines)
            .map(|rank| EngineLine {
                rank: rank as u32,
                depth: 26.,
                cp: Some(10.),
                mate: None,
                pv: vec!["e2e4".into()],
            })
            .collect(),
        done: true,
        context: subject.context(),
        client_id: None,
        reason: Some(AnalysisReason::Completed),
        engine: "stockfish".into(),
        error: None,
        beside: false,
    }
}

#[test]
fn a_finished_search_is_not_run_again_even_with_fewer_moves_than_lines() {
    for (fen, lines) in [(START, 3), (TWO_REPLIES, 2), (ONE_REPLY, 1)] {
        let mut engine = engine();
        let at = Subject {
            fen: fen.into(),
            ..subject(&["e2e4"])
        };
        let wanted = WANTED;
        assert!(matches!(engine.plan(&at, &wanted), Plan::Search(_)));
        engine.remember(&finished(&at, lines));
        assert_eq!(engine.plan(&at, &wanted), Plan::Settled, "{fen}");
        let infinite = Wanted {
            infinite: true,
            ..wanted
        };
        assert!(matches!(engine.plan(&at, &infinite), Plan::Search(_)));
    }
}

#[test]
fn a_threat_with_one_move_is_not_searched_again() {
    let mut engine = engine();
    let at = Subject {
        threat_fen: Some(ONE_REPLY.into()),
        ..subject(&["e2e4"])
    };
    assert!(matches!(engine.plan(&at, &WANTED), Plan::Search(_)));
    engine.remember(&finished(&at, 1));
    assert_eq!(engine.plan(&at, &WANTED), Plan::Settled);
}

#[test]
fn a_second_engine_is_asked_until_it_has_finished_too() {
    let mut engine = engine();
    engine.choose_second("/opt/lc0");
    let at = subject(&["e2e4"]);
    let both = Wanted {
        beside: true,
        ..WANTED
    };
    engine.remember(&finished(&at, 3));
    let Plan::Search(asked) = engine.plan(&at, &both) else {
        panic!("the second engine has not searched here");
    };
    assert_eq!(asked.beside, Some(true));
    let second = AnalysisUpdate {
        engine: "lc0".into(),
        beside: true,
        ..finished(&at, 3)
    };
    engine.remember(&second);
    assert_eq!(engine.plan(&at, &both), Plan::Settled);
    assert_eq!(engine.shown_beside(None, &at), Some(&second));
    assert_eq!(
        engine.shown(None, &at).map(|shown| shown.engine.as_str()),
        Some("stockfish")
    );

    engine.choose_second("/opt/komodo");
    assert_eq!(engine.shown_beside(None, &at), None);
    assert!(matches!(engine.plan(&at, &both), Plan::Search(_)));
}

#[test]
fn another_engine_searches_again() {
    let mut engine = engine();
    let at = subject(&[]);
    engine.remember(&finished(&at, 3));
    assert!(engine.choose_remote(Some(LichessEngineChoice {
        account: "me".into(),
        id: "abc".into(),
    })));
    let Plan::Search(asked) = engine.plan(&at, &WANTED) else {
        panic!("the other engine was not asked");
    };
    assert_eq!(
        asked.lichess_engine.map(|choice| choice.id),
        Some("abc".into())
    );
}

#[test]
fn nothing_is_searched_when_it_may_not_or_cannot_be() {
    let engine = engine();
    let at = subject(&[]);
    let rest = |release_engine| Plan::Rest { release_engine };
    let off = Wanted {
        engine_on: false,
        ..WANTED
    };
    let barred = Wanted {
        allowed: false,
        ..WANTED
    };
    assert_eq!(engine.plan(&at, &off), rest(true));
    assert_eq!(engine.plan(&at, &barred), rest(false));
    let over = Wanted {
        over: true,
        ..WANTED
    };
    assert_eq!(engine.plan(&at, &over), rest(false));
    assert_eq!(AnalysisEngine::new(8).plan(&at, &WANTED), rest(false));
}

#[test]
fn a_late_result_is_never_shown_for_a_newer_position() {
    let engine = engine();
    let (before, now) = (subject(&["e2e4"]), subject(&["e2e4", "e7e5"]));
    let late = finished(&before, 3);
    assert_eq!(engine.shown(Some(&late), &now), None);
    assert_eq!(engine.shown(Some(&late), &before), Some(&late));
    let transposed = Subject {
        moves: vec!["d2d4".into()],
        ..before
    };
    assert_eq!(
        engine.shown(Some(&late), &transposed),
        None,
        "the same board by other moves is another search"
    );
}

#[test]
fn the_threat_is_searched_from_its_own_position() {
    let at = Subject {
        threat_fen: Some("their move".into()),
        ..subject(&["e2e4"])
    };
    let Plan::Search(asked) = engine().plan(&at, &WANTED) else {
        panic!("the threat was not searched");
    };
    assert_eq!(asked.fen, "their move");
    assert_eq!(asked.root_fen.as_deref(), Some("their move"));
    assert_eq!(asked.moves, Some(Vec::new()));
}

#[test]
fn a_cloud_answer_counts_only_for_the_position_asked_about_last() {
    let found = |fen: &str| {
        Ok(Some(CloudEval {
            fen: fen.into(),
            depth: 40,
            knodes: 1,
            lines: Vec::new(),
        }))
    };
    let mut cloud = CloudLookup::default();
    let first = cloud.begin("a");
    assert!(cloud.asked(first) && cloud.asking());
    let second = cloud.begin("b");
    assert!(!cloud.asking(), "the new question has not been sent yet");
    assert!(!cloud.answered(first, found("a")));
    assert!(cloud.asked(second) && cloud.answered(second, found("b")));
    assert!(cloud.of("b").is_some() && cloud.of("a").is_none());
    cloud.begin("b");
    assert!(cloud.of("b").is_some(), "known until a new answer comes");
    cloud.stop();
    assert!(cloud.of("b").is_none());
    assert!(!cloud.answered(second, found("b")));
}

#[test]
fn only_a_cloud_question_left_unanswered_is_worth_asking_again() {
    let mut cloud = CloudLookup::default();
    let failed = |kind| Err(CoreError::new(Said::data("no")).with_kind(kind));
    for (kind, again) in [
        (ErrorKind::Offline, true),
        (ErrorKind::TimedOut, true),
        (ErrorKind::Unavailable, true),
        (ErrorKind::RateLimited, false),
        (ErrorKind::Withheld, false),
    ] {
        let turn = cloud.begin("a");
        assert!(!cloud.unanswered(), "{kind:?}: only just asked");
        assert!(cloud.answered(turn, failed(kind)));
        assert_eq!(cloud.unanswered(), again, "{kind:?}");
    }
    cloud.stop();
    assert!(!cloud.unanswered(), "the cloud was turned off");
}
