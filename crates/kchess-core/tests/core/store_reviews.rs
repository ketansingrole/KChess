use crate::support;

use std::path::Path;
use std::sync::Arc;

use kchess_contracts::CoreError;
use kchess_contracts::core_api::GamesApi as _;
use kchess_contracts::types::StoredReview;
use kchess_core::{Config, Core};
use kchess_core_engine::engine::review::GameToReview;
use kchess_core_store::store::{StoreContext, insights, reviews};
use rusqlite::Connection;
use serde_json::{Value, json};
use support::{Recording, wire};

const INITIAL_FEN: &str = "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1";

struct Profile {
    _dir: tempfile::TempDir,
    path: std::path::PathBuf,
    core: Core,
}

fn profile() -> Profile {
    let dir = tempfile::tempdir().expect("temporary profile");
    let path = dir.path().to_path_buf();
    let mut config = Config::new(path.clone());
    config.bundled_engine_path = Some(path.join("no-engine"));
    let core = Core::open(config, Arc::new(Recording::default())).expect("the profile opens");
    core.database_for_tests()
        .read(|_| Ok(()))
        .expect("the database opens");
    Profile {
        _dir: dir,
        path,
        core,
    }
}

impl Profile {
    fn exec(&self, sql: &str) {
        database(&self.path).execute_batch(sql).expect("seeding");
    }

    fn read<T: serde::Serialize>(
        &self,
        work: impl FnOnce(&StoreContext) -> Result<T, CoreError>,
    ) -> Value {
        let value = self.core.database_for_tests().read(work).expect("read");
        serde_json::to_value(value).expect("json")
    }

    fn write_reviews(&self, reviews: &Value) -> Result<Value, CoreError> {
        let reviews: Vec<StoredReview> =
            serde_json::from_value(reviews.clone()).expect("stored reviews");
        let stored = self
            .core
            .database_for_tests()
            .write(|c| reviews::write_reviews(c.host, c.db, &reviews))?;
        Ok(serde_json::to_value(stored).expect("json"))
    }

    fn write_review(&self, review: &Value) -> Value {
        let review: StoredReview = serde_json::from_value(review.clone()).expect("a stored review");
        let update = self
            .core
            .database_for_tests()
            .write(|c| reviews::write_review(c.host, c.db, review))
            .expect("writeReview");
        serde_json::to_value(update).expect("json")
    }

    fn read_review(&self, key: &str) -> Value {
        self.read(|c| reviews::read_review(c.host, c.db, key))
    }

    fn review_summaries(&self, ids: &[&str]) -> Value {
        let ids: Vec<String> = ids.iter().map(|id| id.to_string()).collect();
        self.read(|c| reviews::review_summaries(c.host, c.db, &ids))
    }

    fn games_to_review(&self, accounts: &[&str]) -> Value {
        let accounts: Vec<String> = accounts.iter().map(|name| name.to_string()).collect();
        self.read(|c| reviews::games_to_review(c.db, &accounts, 0.0, 300.0))
    }

    fn insights(&self, account: &str) -> Value {
        let query = support::store::insights_query(&json!({ "account": account }));
        self.read(|c| insights::insights(c.host, c.db, &query, kchess_core::time::now_ms() as f64))
    }

    async fn request_review(&self, request: Value) -> Value {
        self.core
            .call("resumeOnline", vec![])
            .await
            .expect("no game to resume");
        self.core
            .call("reviewRequest", vec![request])
            .await
            .expect("the review request answers")
    }

    fn resigned_game_as_white(&self, id: &str, account: &str) {
        self.exec(&format!(
            "INSERT INTO games (account,id,createdAt,lastMoveAt,rated,speed,perf,status,color,opponent,moves) VALUES ('{account}', '{id}', 1,1,0,'blitz','blitz','resign','white','Bob','e4 e5')"
        ));
    }

    fn clear(&self) {
        self.exec("DELETE FROM game_reviews; DELETE FROM reviews; DELETE FROM games");
    }
}

fn database(dir: &Path) -> Connection {
    Connection::open(dir.join("kchess.db")).expect("the database file opens")
}

fn keys(summaries: &Value) -> Vec<String> {
    let mut keys: Vec<String> = summaries
        .as_object()
        .expect("summaries")
        .keys()
        .cloned()
        .collect();
    keys.sort();
    keys
}

fn review(game: Option<&str>, overrides: &[(&str, Value)]) -> Value {
    let moves = json!(["e2e4", "e7e5"]);
    let key = review_key();
    let mut review = json!({
        "key": key,
        "fen": INITIAL_FEN,
        "moves": moves,
        "source": "local",
        "complete": true,
        "depth": 18,
        "updatedAt": 1,
        "evals": [{ "cp": 0 }, { "cp": 0 }, { "cp": 0 }],
    });
    if let Some(game) = game {
        review["gameId"] = json!(game);
    }
    let object = review.as_object_mut().expect("a review is an object");
    for (field, value) in overrides {
        object.insert((*field).to_string(), value.clone());
    }
    review
}

fn review_key() -> String {
    kchess_domain::records::review::review_key(INITIAL_FEN, &["e2e4", "e7e5"], None)
}

fn moves() -> Value {
    json!(["e2e4", "e7e5"])
}

fn fresh() -> Profile {
    let profile = profile();
    profile.clear();
    profile
}

#[test]
fn all_associations_are_retained_through_updates_and_each_account_copy_leaves_the_queue() {
    let profile = fresh();
    profile.resigned_game_as_white("Game0001", "Alice");
    profile.resigned_game_as_white("Game0002", "Alice");
    profile.resigned_game_as_white("Game0001", "Bob");
    profile.write_review(&review(Some("Game0001"), &[]));
    profile.write_review(&review(Some("Game0002"), &[]));
    profile.write_review(&review(Some("Game0002"), &[("depth", json!(20))]));
    assert_eq!(
        keys(&profile.review_summaries(&["Game0001", "Game0002"])),
        ["Game0001", "Game0002"]
    );
    assert_eq!(profile.games_to_review(&["Alice", "Bob"]), json!([]));
    assert_eq!(profile.insights("Alice")["accuracy"]["games"], json!(2));
}

#[test]
fn a_stored_review_is_kept_only_over_a_lower_ranked_one() {
    let profile = fresh();
    let complete_lichess_by_rank = [(false, false), (false, true), (true, false), (true, true)];
    let of = |(complete, lichess): (bool, bool), depth: u32| {
        let source = if lichess { "lichess" } else { "local" };
        review(
            None,
            &[
                ("complete", json!(complete)),
                ("source", json!(source)),
                ("depth", json!(depth)),
            ],
        )
    };
    for (stored_rank, stored) in complete_lichess_by_rank.iter().enumerate() {
        for (written_rank, written) in complete_lichess_by_rank.iter().enumerate() {
            profile.clear();
            profile.write_review(&of(*stored, 11));
            profile.write_review(&of(*written, 22));
            let kept = if stored_rank > written_rank { 11 } else { 22 };
            assert_eq!(
                profile.read_review(&review_key())["depth"],
                json!(kept),
                "{stored:?} stored, {written:?} written"
            );
        }
    }
}

#[test]
fn games_to_review_rows_parse_as_the_queue_expects() {
    let profile = fresh();
    profile.resigned_game_as_white("Game0001", "Alice");
    let games: Vec<GameToReview> = serde_json::from_value(profile.games_to_review(&["Alice"]))
        .expect("the queue reads the games to review");
    assert_eq!(games.len(), 1);
    assert_eq!(games[0].id, "Game0001");
    assert_eq!(games[0].created_at, 1);
}

#[test]
fn a_second_game_is_linked_even_when_a_stronger_review_prevents_replacing_its_evaluations() {
    let profile = fresh();
    profile.write_review(&review(Some("Game0001"), &[("source", json!("lichess"))]));
    let result = profile.write_review(&review(Some("Game0002"), &[("complete", json!(false))]));
    assert_eq!(result["review"]["source"], json!("lichess"));
    assert_eq!(result["review"]["complete"], json!(true));
    assert_eq!(result["review"]["gameId"], json!("Game0002"));
    assert_eq!(
        profile.read_review(&review_key())["source"],
        json!("lichess")
    );
    assert_eq!(
        profile.review_summaries(&["Game0001", "Game0002"])["Game0002"]["complete"],
        json!(true)
    );
}

#[tokio::test]
async fn a_requesting_game_is_linked_before_a_cached_lichess_review_is_returned() {
    let profile = fresh();
    profile.write_review(&review(Some("Game0001"), &[("source", json!("lichess"))]));
    let answer = profile
        .request_review(json!({ "fen": INITIAL_FEN, "moves": moves(), "gameId": "Game0002" }))
        .await;
    assert_eq!(answer["gameId"], json!("Game0002"));
    wire::assert_wire_steady("reviewRequest.cached-lichess", &answer, &["updatedAt"]);
    assert_eq!(
        profile
            .review_summaries(&["Game0001", "Game0002"])
            .as_object()
            .map(|map| map.len()),
        Some(2)
    );
    let summaries = profile
        .core
        .call("reviewSummaries", vec![json!(["Game0002", "Game0001"])])
        .await
        .expect("the summaries");
    wire::assert_wire("reviewSummaries.two-games", &summaries);
    let found = profile
        .core
        .call("reviewGet", vec![json!(INITIAL_FEN), moves()])
        .await
        .expect("the stored review");
    wire::assert_wire_steady("reviewGet.lichess", &found, &["updatedAt"]);
    let missing = profile
        .core
        .call("reviewGet", vec![json!(INITIAL_FEN), json!(["d2d4"])])
        .await
        .expect("no review");
    wire::assert_wire("reviewGet.none", &missing);
    profile.core.close().await;
}

#[tokio::test]
async fn a_lichess_review_is_read_with_its_labels_and_accuracy() {
    let profile = fresh();
    profile.write_review(&review(
        Some("Game0001"),
        &[
            ("source", json!("lichess")),
            ("depth", json!(0)),
            (
                "evals",
                json!([{ "cp": 15 }, { "cp": 20, "best": "g1f3", "pv": ["g1f3"] }, null]),
            ),
            ("judgments", json!([null, "mistake"])),
            ("accuracy", json!({ "white": 87, "black": 64.5 })),
        ],
    ));
    profile
        .core
        .call("resumeOnline", vec![])
        .await
        .expect("no game to resume");
    let found = profile
        .core
        .call("reviewGet", vec![json!(INITIAL_FEN), moves()])
        .await
        .expect("the stored review");
    wire::assert_wire_steady("reviewGet.lichess-labels", &found, &["updatedAt"]);
    let summaries = profile
        .core
        .call("reviewSummaries", vec![json!(["Game0001"])])
        .await
        .expect("the summaries");
    wire::assert_wire("reviewSummaries.lichess", &summaries);
    profile.core.close().await;
}

#[tokio::test]
async fn both_associations_are_retained_when_identical_searches_are_queued_before_their_first_output()
 {
    let profile = fresh();
    profile
        .request_review(json!({ "fen": INITIAL_FEN, "moves": moves(), "gameId": "Game0001" }))
        .await;
    profile
        .request_review(json!({ "fen": INITIAL_FEN, "moves": moves(), "gameId": "Game0002" }))
        .await;
    profile.write_review(&review(Some("Game0002"), &[]));
    assert_eq!(
        profile
            .review_summaries(&["Game0001", "Game0002"])
            .as_object()
            .map(|map| map.len()),
        Some(2)
    );
    profile.core.close().await;
}

#[test]
fn a_review_batch_writes_atomically_and_a_failed_batch_keeps_the_previous_reviews() {
    let profile = fresh();
    let first = review(Some("Game0001"), &[]);
    let first_key = first["key"].as_str().expect("review key").to_string();
    profile.write_review(&first);
    let second = {
        let mut second = review(Some("Game0002"), &[]);
        second["key"] = json!("batch-second-key");
        second
    };
    let bad = review(
        None,
        &[
            ("key", json!("batch-bad-key")),
            ("fen", json!("8/8/8/8/8/8/8/8 w - - 0 1")),
        ],
    );
    let outcome = profile.write_reviews(&json!([second, bad]));
    assert!(outcome.is_err(), "a malformed batch member fails the batch");
    assert!(
        profile.read_review("batch-second-key").is_null(),
        "the failed batch keeps the previous reviews"
    );
    let stored = profile
        .write_reviews(&json!([second]))
        .expect("writeReviews");
    assert_eq!(stored.as_array().map(Vec::len), Some(1));
    assert_eq!(
        profile.read_review("batch-second-key")["gameId"],
        json!("Game0002")
    );
    assert_eq!(profile.read_review(&first_key)["gameId"], json!("Game0001"));
}

#[test]
fn time_use_counts_blunders_made_short_of_time() {
    let profile = fresh();
    let pgn = "[TimeControl \"180+0\"]\n\n\
        1. e4 { [%clk 0:03:00] } 1... e5 { [%clk 0:03:00] } 2. Nf3 { [%clk 0:00:10] } \
        2... Nc6 { [%clk 0:02:50] } 3. Bc4 { [%clk 0:00:08] } 1-0";
    profile.exec(&format!(
        "INSERT INTO games (account,id,createdAt,lastMoveAt,rated,speed,perf,status,winner,color,opponent,moves,pgn) \
         VALUES ('Alice','Clocked1',1,1,1,'blitz','blitz','resign','white','white','Bob','e4 e5 Nf3 Nc6 Bc4','{pgn}')"
    ));
    profile.resigned_game_as_white("Unclocked", "Alice");
    let report = profile.insights("Alice");
    assert_eq!(report["total"], json!(2));
    let time = &report["timeUse"];
    assert_eq!(time["games"], json!(1));
    assert_eq!(time["trouble"]["win"], json!(1));
    assert_eq!(time["spare"]["total"], json!(0));
    assert_eq!(time["phases"].as_array().map(Vec::len), Some(1));
    assert_eq!(time["phases"][0]["phase"], json!("opening"));
    assert_eq!(time["phases"][0]["moves"], json!(3));
    assert_eq!(time["phases"][0]["share"], json!(100));
    assert_eq!(time["clockAt"], json!([]), "the game never reached move 20");
    assert!(time.get("blunders").is_none(), "no review yet");

    let moves = json!(["e2e4", "e7e5", "g1f3", "b8c6", "f1c4"]);
    profile.write_review(&json!({
        "key": "clocked-review",
        "gameId": "Clocked1",
        "fen": INITIAL_FEN,
        "moves": moves,
        "source": "local",
        "complete": true,
        "depth": 18,
        "updatedAt": 1,
        "evals": [{ "cp": 15 }, { "cp": 15 }, { "cp": 15 }, { "cp": 15 }, { "cp": 15 }, { "cp": -900 }],
    }));
    let time = profile.insights("Alice")["timeUse"].clone();
    assert_eq!(
        time["blunders"],
        json!({
            "games": 1,
            "short": { "moves": 1, "blunders": 1 },
            "spare": { "moves": 2, "blunders": 0 },
        })
    );
}

#[test]
fn an_empty_review_summary_leaves_insights_working() {
    let profile = fresh();
    profile.resigned_game_as_white("Reviewed", "Alice");
    profile.write_review(&review(Some("Reviewed"), &[]));
    profile.exec("UPDATE reviews SET summary = 'null'");
    let report = profile.insights("Alice");
    assert_eq!(report["total"], json!(1));
}

#[test]
fn insights_name_a_saved_game_on_neither_side() {
    let profile = fresh();
    profile.exec(
        "INSERT INTO games (account,id,createdAt,lastMoveAt,rated,speed,perf,status,color,opponent,moves) \
         VALUES ('Alice','Sideless',1,1,0,'blitz','blitz','resign','green','Bob','e4 e5')",
    );
    let query = support::store::insights_query(&json!({ "account": "Alice" }));
    let refused = profile
        .core
        .database_for_tests()
        .read(|c| insights::insights(c.host, c.db, &query, kchess_core::time::now_ms() as f64))
        .expect_err("a game on neither side");
    assert_eq!(
        refused.message,
        "A saved game was played as \"green\", which is neither white nor black."
    );
}

#[test]
fn a_failed_game_link_leaves_no_half_saved_review() {
    let profile = fresh();
    profile.resigned_game_as_white("Game0001", "Alice");
    profile.exec("CREATE TRIGGER refuse_link BEFORE INSERT ON game_reviews BEGIN SELECT RAISE(ABORT, 'link failed'); END;");
    let value = review(Some("Game0001"), &[]);
    let row = serde_json::from_value(value.clone()).unwrap();
    profile
        .core
        .database_for_tests()
        .write(|c| reviews::write_review(c.host, c.db, row))
        .expect_err("the game link was refused");
    assert_eq!(profile.read_review(&review_key()), Value::Null);
    profile.exec("DROP TRIGGER refuse_link");
    profile.write_review(&value);
    assert_eq!(keys(&profile.review_summaries(&["Game0001"])), ["Game0001"]);
}

struct HeldWhileComputing {
    computing: tokio::sync::mpsc::UnboundedSender<()>,
    go_on: std::sync::Mutex<std::sync::mpsc::Receiver<()>>,
}

impl kchess_core::Host for HeldWhileComputing {
    fn log(&self, _: kchess_core::Level, _: &str, message: &str) {
        if message.starts_with("Review left out") {
            let _ = self.computing.send(());
            let _ = self.go_on.lock().expect("the gate").recv();
        }
    }

    fn emit(&self, _: kchess_contracts::events::CoreEvent) {}
}

#[tokio::test(flavor = "multi_thread")]
async fn the_database_answers_while_a_report_is_computed_and_a_change_then_is_not_hidden() {
    let dir = tempfile::tempdir().expect("temporary profile");
    let (computing, mut started) = tokio::sync::mpsc::unbounded_channel();
    let (go_on, held) = std::sync::mpsc::channel();
    let host = Arc::new(HeldWhileComputing {
        computing,
        go_on: std::sync::Mutex::new(held),
    });
    let mut config = Config::new(dir.path().to_path_buf());
    config.bundled_engine_path = Some(dir.path().join("no-engine"));
    let core = Arc::new(Core::open(config, host).expect("the profile opens"));
    let database = Arc::clone(core.database_for_tests());
    let add_game = |id: &'static str| {
        database.write_async(move |c| {
            c.db.execute(
                "INSERT INTO games (account,id,createdAt,lastMoveAt,rated,speed,perf,status,color,opponent,moves) \
                 VALUES ('Alice',?1,1,1,0,'blitz','blitz','resign','white','Bob','e4 e5')",
                [id],
            )
            .expect("a game");
            Ok(())
        })
    };
    add_game("Reviewed").await.expect("the first game");
    let stored = serde_json::from_value(review(Some("Reviewed"), &[])).expect("a stored review");
    database
        .write_async(move |c| {
            reviews::write_review(c.host, c.db, stored)?;
            c.db.execute("UPDATE reviews SET data = '{'", [])
                .expect("a damaged review");
            Ok(())
        })
        .await
        .expect("the review");
    let ask = || {
        let core = Arc::clone(&core);
        let query = support::store::insights_query(&json!({ "account": "Alice" }));
        tokio::spawn(async move { core.insights(query).await.expect("insights") })
    };

    let first = ask();
    started.recv().await.expect("the report is being computed");
    let meanwhile =
        tokio::time::timeout(std::time::Duration::from_secs(20), add_game("Added")).await;
    go_on.send(()).expect("the report goes on");
    meanwhile
        .expect("the database answered while the report was computed")
        .expect("the second game");
    assert_eq!(first.await.expect("the first report").total, 1);

    let second = ask();
    started.recv().await.expect("the report is made again");
    go_on.send(()).expect("the report goes on");
    assert_eq!(second.await.expect("the second report").total, 2);
    assert_eq!(ask().await.expect("the kept report").total, 2);
    core.close().await;
}

#[tokio::test]
async fn the_report_computed_off_the_database_is_the_whole_report() {
    let profile = fresh();
    let pgn = "[TimeControl \"180+0\"]\n\n\
        1. e4 { [%clk 0:03:00] } 1... e5 { [%clk 0:02:50] } 1-0";
    for (id, speed, pgn) in [
        ("Clocked1", "blitz", pgn),
        ("Clocked2", "blitz", pgn),
        ("Unclocked", "blitz", ""),
        ("ByMail01", "correspondence", pgn),
    ] {
        profile.exec(&format!(
            "INSERT INTO games (account,id,createdAt,lastMoveAt,rated,speed,perf,status,winner,color,opponent,moves,pgn) \
             VALUES ('Alice','{id}',1,1,1,'{speed}','{speed}','resign','white','white','Bob','e4 e5','{pgn}')"
        ));
        if id != "Clocked2" {
            profile.write_review(&review(Some(id), &[]));
        }
    }
    let query = support::store::insights_query(&json!({ "account": "Alice" }));
    let (mut whole, replayed) = profile
        .core
        .database_for_tests()
        .read(|c| {
            let now = kchess_core::time::now_ms() as f64;
            Ok((
                insights::insights(c.host, c.db, &query, now)?,
                insights::replayed_games(c.db, &query, now, None)?,
            ))
        })
        .expect("the whole report");
    (whole.endgames, whole.structures) = replayed;
    assert_eq!(whole.time_use.as_ref().map(|time| time.games), Some(2));
    assert_eq!(whole.tactics.as_ref().map(|tactics| tactics.games), Some(3));
    let answered = profile.core.insights(query).await.expect("insights");
    assert_eq!(answered, whole);
    profile.core.close().await;
}
