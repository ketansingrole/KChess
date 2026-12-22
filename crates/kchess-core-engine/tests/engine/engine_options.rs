use crate::support;

use std::time::Duration;

use kchess_core_engine::engine::uci::{DEFAULT_DEADLINE, UciController};
use tempfile::TempDir;

const HANDSHAKE: Duration = DEFAULT_DEADLINE;

fn setoptions(lines: &[String]) -> Vec<String> {
    lines
        .iter()
        .filter(|line| line.starts_with("setoption"))
        .cloned()
        .collect()
}

fn since_of(log: &std::path::Path, mark: usize) -> Vec<String> {
    support::received(log)[mark..].to_vec()
}

#[tokio::test]
async fn an_abandoned_commands_answer_is_not_given_to_the_next() {
    let host = support::host();
    let hub = support::hub(&host);
    let engine = UciController::start(&hub, support::fake("handshake", None), HANDSHAKE)
        .expect("spawn the fake engine");
    engine.ready().await.expect("handshake");

    let mut abandoned = Box::pin(engine.command("isready", |line| line == "readyok", None, None));
    tokio::select! {
        biased;
        _ = &mut abandoned => panic!("answered within one poll"),
        () = std::future::ready(()) => {}
    }
    drop(abandoned);

    let answer = engine
        .command(
            "uci",
            |line| line == "uciok" || line == "readyok",
            None,
            None,
        )
        .await
        .expect("uci");
    assert_eq!(answer, "uciok");
    engine.close();
}

#[tokio::test]
async fn a_change_dropped_before_its_acknowledgement_is_sent_again() {
    let dir = TempDir::new().expect("temp dir");
    let log = dir.path().join("commands.log");
    let host = support::host();
    let hub = support::hub(&host);
    let engine = UciController::start(&hub, support::fake("handshake", Some(&log)), HANDSHAKE)
        .expect("spawn the fake engine");
    engine.ready().await.expect("handshake");
    engine
        .ensure_options(&[("Skill Level", "5")])
        .await
        .expect("options");
    let mark = support::received(&log).len();

    let mut stronger = Box::pin(engine.ensure_options(&[("Skill Level", "20")]));
    tokio::select! {
        biased;
        _ = &mut stronger => panic!("acknowledged within one poll"),
        () = std::future::ready(()) => {}
    }
    drop(stronger);

    engine
        .ensure_options(&[("Skill Level", "5")])
        .await
        .expect("options");
    assert_eq!(
        setoptions(&since_of(&log, mark)),
        [
            "setoption name Skill Level value 20",
            "setoption name Skill Level value 5"
        ]
    );
    engine.close();
}
