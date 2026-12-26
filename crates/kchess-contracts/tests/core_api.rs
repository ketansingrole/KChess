#![allow(
    clippy::disallowed_types,
    reason = "tests write their fixtures as JSON"
)]

use std::sync::Mutex;

use kchess_contracts::calls::{self, CoreCall};
use kchess_contracts::core_api::{self, METHODS, check_arguments, dispatch};
use kchess_contracts::types::Assistance::{self, Allowed, LiveGame, Unverified};
use kchess_contracts::types::ProfileArea;
use serde_json::{Value, json};

fn check(method: &str, args: &[Value]) -> Option<Result<Vec<Value>, String>> {
    check_arguments(method, args.to_vec())
}

fn passes(method: &str, args: &[Value]) -> bool {
    matches!(check(method, args), Some(Ok(_)))
}

#[test]
fn a_live_read_writes_nothing_and_its_call_names_its_areas() {
    let live: Vec<_> = METHODS
        .iter()
        .filter(|method| !method.reads.is_empty())
        .collect();
    assert!(!live.is_empty(), "some method is a live read");
    for method in live {
        assert!(method.writes.is_empty(), "{} reads and writes", method.name);
    }
    assert_eq!(calls::Notifications::READS, [ProfileArea::Notifications]);
    assert_eq!(
        core_api::method("notifications").expect("declared").reads,
        calls::Notifications::READS
    );
    assert!(calls::RecordNotification::READS.is_empty());
}

#[test]
fn a_picture_is_asked_only_of_lichess_over_https() {
    for url in [
        "https://image.lichess.org/display?path=cover.webp",
        "https://image.lichess1.org/display?path=cover.jpg",
        "https://lichess.org/assets/cover.png",
    ] {
        assert!(passes("lichessPicture", &[json!(url)]), "{url}");
    }
    for url in [
        "http://image.lichess.org/cover.png",
        "https://image.lichess.org.example.com/cover.png",
        "https://image.lichess.org:8443/cover.png",
        "https://someone@image.lichess.org/cover.png",
        "https://lichess.org\\@example.com/cover.png",
        "file:///etc/passwd",
        "",
    ] {
        assert!(!passes("lichessPicture", &[json!(url)]), "{url}");
    }
}

#[test]
fn a_position_lookup_checks_a_variant_position_by_its_rules() {
    let zh = json!("rnb1kbnr/ppp1pppp/8/3q4/8/8/PPPP1PPP/RNBQKBNR[Pp] w KQkq - 0 3");
    let lookup = |fen: &Value, options: Value| {
        passes("positionLookup", &[json!("opening"), fen.clone(), options])
    };
    assert!(lookup(&zh, json!({ "variant": "crazyhouse" })));
    assert!(!lookup(&zh, json!({})));
    assert!(!lookup(&zh, json!({ "variant": "bughouse" })));
    let start = json!("rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1");
    assert!(lookup(&start, json!({ "variant": "standard" })));
    assert_eq!(
        check("positionLookup", &[json!("opening"), start.clone()]),
        Some(Ok(vec![json!("opening"), start, Value::Null]))
    );
}

#[test]
fn a_stored_review_checks_a_variant_game_by_its_rules() {
    let zh = json!("rnb1kbnr/ppp1pppp/8/3q4/8/8/PPPP1PPP/RNBQKBNR[Pp] w KQkq - 0 3");
    assert!(passes(
        "reviewGet",
        &[zh.clone(), json!([]), json!("crazyhouse")]
    ));
    assert!(!passes("reviewGet", &[zh, json!([])]));
    let start = json!("rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1");
    assert!(passes("reviewGet", &[start.clone(), json!(["e2e4"])]));
    assert!(!passes("reviewGet", &[start, json!(["e9e4"])]));
}

#[test]
fn a_save_may_be_based_on_a_large_chapter() {
    use kchess_contracts::check::{ChapterPgn, check};
    let large = format!("1. e4 {{{}}} *", "a".repeat(600_000));
    assert_eq!(
        check::<ChapterPgn>(Value::String(large.clone()))
            .expect("a large chapter")
            .as_str(),
        large
    );
    let too_large = "a".repeat(kchess_domain::misc::MAX_DOCUMENT + 1);
    assert!(check::<ChapterPgn>(Value::String(too_large)).is_err());
}

#[derive(Default)]
struct Recorder {
    blocked: Mutex<Vec<Assistance>>,
    changed: Mutex<Vec<&'static [ProfileArea]>>,
}

impl Recorder {
    fn blocked_after(&self, checks: &[Assistance]) {
        *self.blocked.lock().unwrap() = checks.iter().rev().copied().collect();
    }
}

#[test]
fn the_dispatch_gates_assistance_before_and_after_and_reports_writes() {
    let api = recorder::Api::default();
    let fen = json!("rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1");
    api.0.blocked_after(&[Unverified]);
    let refused = futures_lite_block_on(dispatch(&api, "reviewGet", vec![fen.clone(), json!([])]));
    assert_eq!(
        refused.unwrap_err().message,
        "Review is unavailable until your Lichess game status is verified."
    );
    assert_eq!(api.calls(), Vec::<String>::new());
    api.0.blocked_after(&[LiveGame]);
    let refused = futures_lite_block_on(dispatch(&api, "reviewGet", vec![fen.clone(), json!([])]));
    assert_eq!(
        refused.unwrap_err().message,
        "Review is unavailable during a live Lichess game."
    );
    assert_eq!(api.calls(), Vec::<String>::new());
    api.0.blocked_after(&[Allowed, LiveGame]);
    let held = futures_lite_block_on(dispatch(&api, "reviewGet", vec![fen.clone(), json!([])]));
    assert_eq!(
        held.unwrap_err().message,
        "Review is unavailable during a live Lichess game."
    );
    assert_eq!(api.calls(), ["reviewGet"]);
    api.0.blocked_after(&[Allowed, Allowed]);
    let answered = futures_lite_block_on(dispatch(&api, "reviewGet", vec![fen, json!([])]));
    assert_eq!(answered, Ok(Value::Null));
    assert_eq!(api.calls(), ["reviewGet"]);
    let saved = futures_lite_block_on(dispatch(&api, "removeArchivedGame", vec![json!("game-1")]));
    assert_eq!(saved, Ok(Value::Null));
    assert_eq!(api.calls(), ["removeArchivedGame"]);
    assert_eq!(
        api.0.changed.lock().unwrap().as_slice(),
        [&[ProfileArea::PlayedGames][..]]
    );
}

fn futures_lite_block_on<F: std::future::Future>(future: F) -> F::Output {
    let mut future = std::pin::pin!(future);
    let mut cx = std::task::Context::from_waker(std::task::Waker::noop());
    match future.as_mut().poll(&mut cx) {
        std::task::Poll::Ready(output) => output,
        std::task::Poll::Pending => panic!("the test core never waits"),
    }
}

#[allow(unused_variables)]
mod recorder {
    use super::*;
    use kchess_contracts::CoreError;
    use kchess_contracts::core_api::*;

    #[derive(Default)]
    pub struct Api(pub Recorder, pub Mutex<Vec<String>>);

    impl Api {
        pub fn calls(&self) -> Vec<String> {
            std::mem::take(&mut self.1.lock().unwrap())
        }

        fn ran(&self, method: &str) -> Result<Value, CoreError> {
            self.1.lock().unwrap().push(method.into());
            Ok(Value::Null)
        }
    }

    impl CoreApi for Api {
        fn assistance(&self) -> Assistance {
            self.0.blocked.lock().unwrap().pop().unwrap_or(Allowed)
        }
        fn refused_arguments(&self, method: &str, cause: &str) {}
        fn changed(&self, areas: &'static [ProfileArea]) {
            self.0.changed.lock().unwrap().push(areas);
        }
        fn failed(&self, method: &str, cause: &CoreError) {}
    }

    impl AnswerEveryMethod for Api {
        fn answer_method(&self, method: &'static str) -> Result<Value, CoreError> {
            self.ran(method)
        }
    }
}
