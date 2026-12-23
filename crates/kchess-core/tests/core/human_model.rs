use std::sync::Arc;

use kchess_core::{Config, Core, TestSwitches};
use serde_json::{Value, json};

use crate::fixtures::{self, Reply};
use crate::support;

const START: &str = "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1";

#[tokio::test]
async fn the_core_refuses_another_file_and_says_nothing_of_people_without_the_model() {
    let profile = tempfile::tempdir().unwrap();
    let served =
        fixtures::serve(|_| Reply::Bytes(200, Vec::new(), b"not the model".to_vec())).await;
    let config = Config {
        test: Some(TestSwitches {
            lichess_origin: Some(served.base.clone()),
            ..TestSwitches::default()
        }),
        ..Config::new(profile.path().to_path_buf())
    };
    let core = Arc::new(Core::open(config, support::host()).expect("opens"));
    let missing = json!({ "installed": false, "bytes": 20_968_519, "busy": false });
    let status = core.call("humanModelStatus", vec![]).await.expect("status");
    assert_eq!(status, missing);
    core.call("resumeOnline", vec![])
        .await
        .expect("no game is live");
    let people = core
        .call("humanChances", vec![json!(START), json!(1500)])
        .await
        .expect("answers");
    assert_eq!(people, Value::Null);

    let counted = core.call("usage", vec![]).await.expect("usage");
    core.call("humanModelInstall", vec![])
        .await
        .expect_err("not the pinned file");
    let asked: Vec<String> = served
        .requests()
        .iter()
        .map(|request| request.path().to_string())
        .collect();
    assert_eq!(asked, ["/human-model"]);
    let usage = core.call("usage", vec![]).await.expect("usage");
    assert_eq!(usage, counted, "only Lichess and Chess.com are counted");
    core.call("humanModelCancel", vec![])
        .await
        .expect("nothing to cancel");
    let deleted = core
        .call("humanModelDelete", vec![])
        .await
        .expect("deletes");
    assert_eq!(deleted, missing);
    core.close().await;
}
