use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use crate::fixtures::Recording;
use crate::signed_in::{self, Profile};
use kchess_core::{Config, Core};
use kchess_testkit::loopback::{self, Fixture, Reply, Step};
use serde_json::{Value, json};

const MODELS: &str = "/v1/models";
const RESPONSES: &str = "/v1/responses";

struct ChatGpt {
    profile: Profile,
    server: Fixture,
    offline: Arc<AtomicBool>,
    listed: Arc<Mutex<Vec<&'static str>>>,
}

impl ChatGpt {
    async fn open(listed: &[&'static str]) -> ChatGpt {
        let offline = Arc::new(AtomicBool::new(false));
        let listed = Arc::new(Mutex::new(listed.to_vec()));
        let (down, models) = (Arc::clone(&offline), Arc::clone(&listed));
        let server = loopback::serve(move |request| {
            if down.load(Ordering::SeqCst) {
                return Reply::Script(vec![Step::Close]);
            }
            if request.path() == MODELS {
                let models: Vec<Value> = models
                    .lock()
                    .unwrap()
                    .iter()
                    .map(|slug| json!({ "slug": slug, "visibility": "list" }))
                    .collect();
                return Reply::Json(200, json!({ "models": models }).to_string());
            }
            let events = concat!(
                "data: {\"type\":\"response.output_text.delta\",\"delta\":\"Develop with tempo.\"}\n\n",
                "data: {\"type\":\"response.completed\"}\n\n"
            );
            Reply::Text(200, "text/event-stream", events.into())
        })
        .await;
        let profile = signed_in::open_with_openai_alone(&server.base);
        profile.core.call("resumeOnline", vec![]).await.unwrap();
        let chatgpt = ChatGpt {
            profile,
            server,
            offline,
            listed,
        };
        chatgpt.sign_in(Some("a@example.test"));
        chatgpt
    }

    fn sign_in(&self, email: Option<&str>) {
        let tokens = json!({ "access": "a", "refresh": "r", "expiresAt": 1e15 }).to_string();
        self.save_connection(json!({ "clientId": "oaiapp_1", "email": email, "sealed": tokens }));
    }

    fn save_connection(&self, connection: Value) {
        let database = self.profile.core.database_for_tests();
        tokio::task::block_in_place(|| {
            database.write(|c| kchess_core_store::store::ai::save_connection(c, &connection))
        })
        .unwrap();
    }

    async fn explain(&self) -> Value {
        let request = json!({
            "kind": "nudge",
            "fen": "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1",
            "moves": ["e2e4"],
        });
        self.profile
            .core
            .call("aiExplain", vec![request])
            .await
            .unwrap()
    }

    fn asked(&self) -> (usize, usize) {
        (
            self.server.to(MODELS).len(),
            self.server.to(RESPONSES).len(),
        )
    }
}

fn told() -> Value {
    json!({ "text": "Develop with tempo." })
}

#[tokio::test(flavor = "multi_thread")]
async fn a_saved_explanation_needs_no_model_list_and_no_network() {
    let chatgpt = ChatGpt::open(&["gpt-a"]).await;
    assert_eq!(chatgpt.explain().await, told());
    assert_eq!(chatgpt.asked(), (1, 1), "a miss lists the models and asks");
    assert_eq!(chatgpt.explain().await, told());
    assert_eq!(chatgpt.asked(), (1, 1), "a saved answer asks for nothing");
    chatgpt.offline.store(true, Ordering::SeqCst);
    assert_eq!(chatgpt.explain().await, told());
    assert_eq!(chatgpt.asked(), (1, 1));
    chatgpt.save_connection(json!({ "clientId": "oaiapp_1", "email": "a@example.test" }));
    assert_eq!(chatgpt.explain().await, json!({ "problem": "connect" }));
    chatgpt.profile.core.close().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_new_question_lists_the_models_again() {
    let chatgpt = ChatGpt::open(&["gpt-a"]).await;
    chatgpt.profile.core.call("aiModels", vec![]).await.unwrap();
    *chatgpt.listed.lock().unwrap() = vec!["gpt-b", "gpt-a"];
    assert_eq!(chatgpt.explain().await, told());
    assert_eq!(chatgpt.asked(), (2, 1));
    let asked = chatgpt.server.to(RESPONSES);
    let question: Value = serde_json::from_str(&asked[0].body).unwrap();
    assert_eq!(question["model"], "gpt-b");
    chatgpt.profile.core.close().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn another_account_is_not_shown_an_answer_from_the_first_ones_model() {
    let chatgpt = ChatGpt::open(&["gpt-a"]).await;
    assert_eq!(chatgpt.explain().await, told());
    for (email, model, asked) in [
        (Some("b@example.test"), "gpt-b", (2, 2)),
        (None, "gpt-c", (3, 3)),
        (None, "gpt-d", (4, 4)),
    ] {
        *chatgpt.listed.lock().unwrap() = vec![model];
        chatgpt.sign_in(email);
        assert_eq!(chatgpt.explain().await, told());
        assert_eq!(chatgpt.asked(), asked, "{model}");
    }
    chatgpt.profile.core.close().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn an_unreadable_connection_is_kept_rather_than_replaced() {
    let dir = tempfile::tempdir().unwrap();
    let host = Arc::new(Recording::default());
    let config = Config::new(dir.path().to_path_buf());
    let core = Core::open(config, Arc::clone(&host) as Arc<dyn kchess_core::Host>).unwrap();
    let damaged = r#"{"hostId":"urn:uuid:1","sealed":42}"#;
    let database = core.database_for_tests();
    tokio::task::block_in_place(|| {
        database.write(|ctx| {
            ctx.db
                .execute(
                    "INSERT INTO documents (key, body, updatedAt) VALUES ('ai:connection', ?1, 0)",
                    [damaged],
                )
                .map_err(|cause| {
                    kchess_contracts::CoreError::new(kchess_contracts::said::Said::data(
                        cause.to_string(),
                    ))
                })
        })
    })
    .unwrap();

    let unreadable = "The ChatGPT connection saved in this profile could not be read.";
    let status = core.call("aiStatus", vec![]).await.unwrap_err();
    assert_eq!(status.message, unreadable);
    let chosen = core
        .call("aiSetOptions", vec![json!("gpt-a"), json!("low")])
        .await
        .unwrap_err();
    assert_eq!(chosen.message, unreadable);
    let kept =
        tokio::task::block_in_place(|| database.read(kchess_core_store::store::ai::connection))
            .unwrap();
    assert_eq!(kept.as_deref(), Some(damaged));
    core.close().await;
}
