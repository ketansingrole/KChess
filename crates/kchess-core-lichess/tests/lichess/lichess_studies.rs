use crate::fixtures;

use std::sync::{Arc, Mutex};

use fixtures::{MemoryStore, MemoryTokens, Recording, Reply, form_field, lichess_service, serve};
use kchess_contracts::types::{StudySyncRequest, StudySyncRequestFields};
use kchess_core_lichess::lichess::accounts::Reply as Answer;
use kchess_core_lichess::lichess::studies::{
    export_to_lichess_study, split_pgn, sync_lichess_study,
};

const BASELINE: &str = "[Site \"https://lichess.org/study/Study001/Chapter1\"]\n[Event \"Example\"]\n[Result \"*\"]\n\n1. e4 {Keep} e5 (1... c5 $1) *";

async fn study_fixture(cloud: Arc<Mutex<String>>, post: u16) -> fixtures::Fixture {
    serve(move |seen| {
        if seen.method == "GET" {
            Reply::Text(
                200,
                "application/x-chess-pgn",
                cloud.lock().unwrap().clone(),
            )
        } else if post == 200 && seen.path().ends_with("/import-pgn") {
            let pgn = form_field(&seen.body, "pgn").unwrap_or_default();
            let mut cloud = cloud.lock().unwrap();
            let site = format!(
                "[Site \"https://lichess.org/study/Study001/Added{}\"]\n",
                cloud.matches("[Site").count()
            );
            *cloud = format!("{cloud}\n\n{site}{pgn}");
            Reply::Json(200, "{\"chapters\":[{\"id\":\"Added\"}]}".into())
        } else if post == 200 {
            Reply::Json(200, "{\"ok\":true}".into())
        } else {
            Reply::Json(post, "{}".into())
        }
    })
    .await
}

fn request(pgn: &str) -> StudySyncRequest {
    request_from("Alice", BASELINE, pgn)
}

fn request_from(account: &str, baseline: &str, pgn: &str) -> StudySyncRequest {
    StudySyncRequest::new(StudySyncRequestFields {
        account: account.into(),
        study_id: "Study001".into(),
        baseline: baseline.into(),
        pgn: pgn.into(),
    })
    .expect("an upload the core takes")
}

fn service(base: &str) -> Arc<kchess_core_lichess::lichess::accounts::Lichess> {
    lichess_service(
        base,
        &Arc::new(Recording::default()),
        MemoryStore::with_accounts(&[("Alice", true)]),
        MemoryTokens::with(&[("Alice", "lip_alice")]),
    )
}

fn posts(fixture: &fixtures::Fixture) -> Vec<fixtures::Request> {
    fixture
        .requests()
        .into_iter()
        .filter(|seen| seen.method == "POST")
        .collect()
}

#[tokio::test]
async fn checks_the_cloud_baseline_before_updating_the_same_chapter_preserving_pgn_annotations() {
    let cloud = Arc::new(Mutex::new(BASELINE.to_string()));
    let fixture = study_fixture(Arc::clone(&cloud), 200).await;
    let lichess = service(&fixture.base);
    let edited = BASELINE.replace("{Keep}", "{Edited notes}");
    sync_lichess_study(&lichess, &request(&edited))
        .await
        .unwrap();
    let posts = posts(&fixture);
    let targets: Vec<&str> = posts.iter().map(|seen| seen.path()).collect();
    assert_eq!(
        targets,
        [
            "/api/study/Study001/Chapter1/moves",
            "/api/study/Study001/Chapter1/tags"
        ]
    );
    let pgn = form_field(&posts[0].body, "pgn").unwrap();
    assert!(pgn.contains("Edited notes"));
    assert!(pgn.contains("c5 $1"));
}

const UPLOAD: &str = "[Event \"Najdorf\"]\n[Result \"*\"]\n\n1. e4 c5 2. Nf3 d6 *";
const EMPTY_CHAPTER: &str = "[Event \"Najdorf: Chapter 1\"]\n[Site \"https://lichess.org/study/Fresh001/Chap0001\"]\n[Result \"*\"]\n\n*";
const FILLED_CHAPTER: &str = "[Event \"Najdorf: Najdorf\"]\n[Site \"https://lichess.org/study/Fresh001/Chap0001\"]\n[Result \"*\"]\n\n1. e4 c5 2. Nf3 d6 *";

fn held_only(landed: &str) -> Option<kchess_contracts::said::Said> {
    Some(
        kchess_contracts::said::lichess_holds_only_of_chapters_upload_again(
            landed.to_string(),
            "1".to_string(),
        ),
    )
}

#[tokio::test]
async fn a_study_made_whose_import_failed_is_answered_with_its_id_and_never_made_twice() {
    for (held, finished, said) in [
        (EMPTY_CHAPTER, false, held_only("0")),
        (FILLED_CHAPTER, true, None),
        ("", false, None),
    ] {
        let fixture = serve(move |seen| match (seen.method.as_str(), seen.path()) {
            ("POST", "/api/study") => Reply::Json(200, "{\"id\":\"Fresh001\"}".into()),
            ("POST", _) => Reply::Json(500, "{}".into()),
            _ if held.is_empty() => Reply::Json(404, "{}".into()),
            _ => Reply::Text(200, "application/x-chess-pgn", held.to_string()),
        })
        .await;
        let lichess = service(&fixture.base);
        let Answer::Done(exported) =
            export_to_lichess_study(&lichess, "Alice", "", "Najdorf", UPLOAD)
                .await
                .expect("the study made is answered, not lost")
        else {
            panic!("Alice is connected");
        };
        assert_eq!(exported.id, "Fresh001");
        assert_eq!(exported.unfinished.is_none(), finished, "{held}");
        if said.is_some() {
            assert_eq!(exported.unfinished, said, "{held}");
        }
        let made = posts(&fixture)
            .iter()
            .filter(|seen| seen.path() == "/api/study")
            .count();
        assert_eq!(made, 1);
    }
}

#[tokio::test]
async fn uploading_into_a_made_study_imports_only_what_lichess_does_not_hold() {
    for (held, imported, refused) in [
        (EMPTY_CHAPTER, 1, false),
        (FILLED_CHAPTER, 0, false),
        (BASELINE, 0, true),
    ] {
        let cloud = Arc::new(Mutex::new(held.to_string()));
        let fixture = study_fixture(Arc::clone(&cloud), 200).await;
        let lichess = service(&fixture.base);
        let request = StudySyncRequest::new(StudySyncRequestFields {
            account: "Alice".into(),
            study_id: "Fresh001".into(),
            baseline: String::new(),
            pgn: UPLOAD.into(),
        })
        .expect("an upload the core takes");
        let synced = sync_lichess_study(&lichess, &request).await;
        assert_eq!(synced.is_err(), refused, "{held}");
        let imports = posts(&fixture)
            .iter()
            .filter(|seen| seen.path() == "/api/study/Fresh001/import-pgn")
            .count();
        assert_eq!(imports, imported, "{held}");
    }
}

#[test]
fn splits_a_study_into_chapters() {
    let two = format!(
        "{BASELINE}\n\n\n{}\n",
        BASELINE.replace("Example", "Second")
    );
    assert_eq!(split_pgn(&two).len(), 2);
}

#[tokio::test]
async fn two_accounts_uploads_of_one_study_take_turns() {
    let cloud = Arc::new(Mutex::new(BASELINE.to_string()));
    let fixture = serve({
        let cloud = Arc::clone(&cloud);
        move |seen| {
            if seen.method == "GET" {
                Reply::Text(
                    200,
                    "application/x-chess-pgn",
                    cloud.lock().unwrap().clone(),
                )
            } else {
                if seen.path().ends_with("/moves") {
                    *cloud.lock().unwrap() = form_field(&seen.body, "pgn").unwrap_or_default();
                }
                Reply::Json(200, "{\"ok\":true}".into())
            }
        }
    })
    .await;
    let lichess = lichess_service(
        &fixture.base,
        &Arc::new(Recording::default()),
        MemoryStore::with_accounts(&[("Alice", true), ("Bob", true)]),
        MemoryTokens::with(&[("Alice", "lip_alice"), ("Bob", "lip_bob")]),
    );
    let first = BASELINE.replace("{Keep}", "{First window}");
    let second = BASELINE.replace("{Keep}", "{Second window}");
    let (first, second) = (request(&first), request_from("Bob", BASELINE, &second));
    let (one, two) = tokio::join!(
        sync_lichess_study(&lichess, &first),
        sync_lichess_study(&lichess, &second),
    );
    let refused = [&one, &two]
        .iter()
        .filter(|result| {
            result.as_ref().is_err_and(|error| {
                error.said == kchess_contracts::said::THE_CLOUD_STUDY_CHANGED_DOWNLOAD_ITS_LATEST
            })
        })
        .count();
    assert_eq!(refused, 1, "{one:?} {two:?}");
    let moves = posts(&fixture)
        .iter()
        .filter(|seen| seen.path().ends_with("/moves"))
        .count();
    assert_eq!(moves, 1);
}

#[tokio::test]
async fn resumes_an_upload_that_stopped_partway_without_rewriting_what_it_wrote() {
    let second = "[Site \"https://lichess.org/study/Study001/Chapter2\"]\n[Event \"Two\"]\n[Result \"*\"]\n\n1. d4 *";
    let baseline = format!("{BASELINE}\n\n{second}");
    let edited = format!(
        "{}\n\n{}",
        BASELINE.replace("{Keep}", "{Edited notes}"),
        second.replace("1. d4", "1. c4")
    );

    let written = BASELINE
        .replace("{Keep}", "{Edited notes}")
        .replace("[Result", "[Annotator \"Alice\"]\n[Result");
    let cloud = Arc::new(Mutex::new(format!("{written}\n\n{second}")));
    let fixture = study_fixture(cloud, 200).await;
    let lichess = service(&fixture.base);
    let retry = request_from("Alice", &baseline, &edited);
    sync_lichess_study(&lichess, &retry).await.unwrap();
    let targets: Vec<String> = posts(&fixture)
        .iter()
        .map(|seen| seen.path().to_string())
        .collect();
    assert_eq!(
        targets,
        [
            "/api/study/Study001/Chapter2/moves",
            "/api/study/Study001/Chapter2/tags"
        ]
    );
}

#[tokio::test]
async fn blocks_upload_when_the_cloud_changed_without_any_mutations() {
    let cloud = Arc::new(Mutex::new(BASELINE.replace("Keep", "Cloud edit")));
    let fixture = study_fixture(cloud, 200).await;
    let lichess = service(&fixture.base);
    let edited = BASELINE.replace("{Keep}", "{Edited notes}");
    let error = sync_lichess_study(&lichess, &request(&edited))
        .await
        .unwrap_err();
    assert_eq!(
        error.said,
        kchess_contracts::said::THE_CLOUD_STUDY_CHANGED_DOWNLOAD_ITS_LATEST
    );
    assert!(posts(&fixture).is_empty());
}
