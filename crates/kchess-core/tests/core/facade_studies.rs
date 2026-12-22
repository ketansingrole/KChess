use crate::fixtures;
use crate::signed_in;

use fixtures::{Reply, serve};
use serde_json::{Value, json};

fn chapter(id: &str, moves: &str) -> Value {
    json!({
        "name": id,
        "pgn": format!("[Site \"https://lichess.org/study/Study001/{id}\"]\n[ChapterName \"{id}\"]\n\n{moves}"),
    })
}

async fn linked_study(core: &kchess_core::Core) -> (String, Vec<String>) {
    let saved = core
        .call(
            "studyCommand",
            vec![json!({
                "op": "offline", "account": "Alice",
                "remote": { "id": "Study001", "name": "Cloud" },
                "chapters": [chapter("Chapter1", "1. e4 *"), chapter("Chapter2", "1. d4 *"),
                             chapter("Chapter3", "1. c4 *")],
            })],
        )
        .await
        .unwrap();
    let id = saved["id"].as_str().unwrap().to_string();
    let chapters = study(core, &id).await["chapters"]
        .as_array()
        .unwrap()
        .iter()
        .map(|chapter| chapter["id"].as_str().unwrap().to_string())
        .collect();
    (id, chapters)
}

async fn study(core: &kchess_core::Core, id: &str) -> Value {
    let library = core.call("library", vec![]).await.unwrap();
    library["studies"]
        .as_array()
        .unwrap()
        .iter()
        .find(|study| study["id"] == id)
        .cloned()
        .unwrap()
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_linked_chapter_is_deleted_on_lichess_and_here() {
    let fixture = serve(|seen| match seen.path() {
        "/api/stream/event" => Reply::Hang,
        _ if seen.method == "DELETE" => Reply::Text(204, "text/plain", String::new()),
        _ => Reply::Json(200, "{}".into()),
    })
    .await;
    let profile = signed_in::open(&fixture.base).await;
    let core = &profile.core;
    let (id, chapters) = linked_study(core).await;

    core.call("deleteCloudChapter", vec![json!(id), json!(chapters[1])])
        .await
        .unwrap();
    let deleted = fixture.to("/api/study/Study001/Chapter2");
    assert_eq!(deleted.len(), 1);
    assert_eq!(deleted[0].method, "DELETE");
    assert_eq!(
        deleted[0].header("Authorization"),
        Some(signed_in::ALICE_LOGIN)
    );

    let study = study(core, &id).await;
    let names: Vec<&str> = study["chapters"]
        .as_array()
        .unwrap()
        .iter()
        .map(|chapter| chapter["name"].as_str().unwrap())
        .collect();
    assert_eq!(names, ["Chapter1", "Chapter3"]);
    let cloud = &study["cloud"];
    assert_eq!(cloud.get("structureChanged"), None);
    let baseline = cloud["downloadedPgn"].as_str().unwrap();
    assert!(baseline.contains("Chapter1") && baseline.contains("Chapter3"));
    assert!(!baseline.contains("Chapter2"));
    core.close().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn two_editors_of_one_chapter_conflict_and_of_two_chapters_both_save() {
    let fixture = serve(|_| Reply::Hang).await;
    let profile = signed_in::open(&fixture.base).await;
    let core = &profile.core;
    let (id, chapters) = linked_study(core).await;
    let read = |study: &Value, index: usize| study["chapters"][index]["pgn"].clone();
    let opened = study(core, &id).await;
    let (first, second) = (read(&opened, 0), read(&opened, 1));
    let save = |chapter: &str, moves: &str, based_on: &Value| {
        let pgn = format!("[ChapterName \"{chapter}\"]\n\n{moves}");
        let command = json!({ "op": "save", "name": "Cloud", "pgn": pgn, "id": id,
                              "chapterId": chapter });
        core.call("studyCommand", vec![command, Value::Null, based_on.clone()])
    };

    save(&chapters[0], "1. e4 e5 *", &first)
        .await
        .expect("the first editor saves");
    let refused = save(&chapters[0], "1. e4 c5 *", &first)
        .await
        .expect_err("the second editor started from the same chapter");
    assert_eq!(refused.kind, Some(kchess_contracts::ErrorKind::Conflict));
    let after = study(core, &id).await;
    assert!(
        read(&after, 0).as_str().unwrap().contains("e5"),
        "the first editor's chapter is kept"
    );

    save(&chapters[1], "1. d4 d5 *", &second)
        .await
        .expect("an edit of another chapter saves");
    let after = study(core, &id).await;
    assert!(read(&after, 0).as_str().unwrap().contains("e5"));
    assert!(read(&after, 1).as_str().unwrap().contains("d5"));
    core.close().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_study_downloaded_again_during_the_deletion_loses_nothing() {
    let (open, gate) = tokio::sync::watch::channel(false);
    let fixture = serve(move |seen| match seen.path() {
        "/api/stream/event" => Reply::Hang,
        _ if seen.method == "DELETE" => Reply::Gated(
            gate.clone(),
            Box::new(Reply::Text(204, "text/plain", String::new())),
        ),
        _ => Reply::Json(200, "{}".into()),
    })
    .await;
    let profile = signed_in::open(&fixture.base).await;
    let core = &profile.core;
    let (id, chapters) = linked_study(core).await;

    let deleting = {
        let (core, id, chapter) = (std::sync::Arc::clone(core), id.clone(), chapters[1].clone());
        tokio::spawn(async move {
            core.call("deleteCloudChapter", vec![json!(id), json!(chapter)])
                .await
        })
    };
    fixture
        .wait_for("the deletion", |requests| {
            requests.iter().any(|seen| seen.method == "DELETE")
        })
        .await;
    core.call(
        "studyCommand",
        vec![json!({
            "op": "offline", "account": "Alice",
            "remote": { "id": "Study001", "name": "Cloud" },
            "chapters": [chapter("Chapter1", "1. e4 *"), chapter("Chapter3", "1. c4 *")],
        })],
    )
    .await
    .unwrap();
    open.send(true).unwrap();
    let refused = deleting.await.unwrap().unwrap_err();
    assert!(
        refused.message.contains("Download it again"),
        "{}",
        refused.message
    );
    let names: Vec<String> = study(core, &id).await["chapters"]
        .as_array()
        .unwrap()
        .iter()
        .map(|chapter| chapter["name"].as_str().unwrap().to_string())
        .collect();
    assert_eq!(names, ["Chapter1", "Chapter3"]);
    core.close().await;
}
