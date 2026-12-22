use crate::fixtures;

use std::sync::Arc;
use std::time::Duration;

use fixtures::{Recording, Reply, http_client, serve};
use kchess_contracts::ErrorKind;
use kchess_contracts::types::UsageKind;
use kchess_core_lichess::lichess::client::{Auth, LichessClient};
use kchess_core_lichess::lichess::policy::Lane;
use kchess_core_lichess::lichess::policy::Policy;
use serde_json::Value;
use tokio::sync::mpsc;
use tokio_util::sync::CancellationToken;

fn client_for(base: &str, host: Arc<Recording>) -> LichessClient {
    client_with_timeout(base, host, Duration::from_secs(5))
}

fn client_with_timeout(base: &str, host: Arc<Recording>, timeout: Duration) -> LichessClient {
    let policy = Policy::with_timeout(
        host.clone(),
        host,
        http_client(),
        CancellationToken::new(),
        timeout,
    );
    LichessClient::with_base(base, policy)
}

fn nobody(client: &LichessClient) -> Auth {
    client.anonymous(UsageKind::Other)
}

#[tokio::test]
async fn the_token_is_sent_as_a_bearer_header_and_never_logged() {
    let fixture = serve(|seen| {
        if seen.path() == "/api/account" {
            Reply::Json(401, r#"{"error":"Invalid token"}"#.into())
        } else {
            Reply::Json(200, r#"{"username":"alice"}"#.into())
        }
    })
    .await;
    let host = Arc::new(Recording::default());
    let client = client_for(&fixture.base, Arc::clone(&host));
    let auth = nobody(&client).with_token("lip_secret_token_value");
    let shown = format!("{auth:?}");
    assert!(!shown.contains("lip_secret"), "{shown}");
    assert!(
        shown.starts_with("Auth {") && shown.contains("signed_in: true"),
        "{shown}"
    );
    let rejected = client
        .get("/api/account", &auth)
        .read_json::<Value>()
        .await
        .unwrap_err();
    assert_eq!(rejected.kind, Some(ErrorKind::Login));
    let sent = fixture.to("/api/account");
    assert_eq!(
        sent[0].header("authorization"),
        Some("Bearer lip_secret_token_value")
    );
    assert!(!rejected.message.contains("lip_secret"));
    assert!(!host.logged().contains("lip_secret"));
    client
        .get("/api/user/alice", &nobody(&client))
        .read_json::<Value>()
        .await
        .unwrap();
    assert!(
        fixture.to("/api/user/alice")[0]
            .header("authorization")
            .is_none()
    );
}

#[tokio::test]
async fn cancelling_an_open_stream_ends_the_read_with_an_abort() {
    let (keep_open, receive) = mpsc::unbounded_channel::<String>();
    let mut receive = Some(receive);
    let fixture = serve(move |_| Reply::Stream(receive.take().expect("one stream"))).await;
    let client = client_for(&fixture.base, Arc::new(Recording::default()));
    let cancel = CancellationToken::new();
    let canceller = cancel.clone();

    keep_open.send("{}\n".into()).unwrap();
    let error = client
        .get("/api/stream/event", &nobody(&client))
        .lane(Lane::Live)
        .cancel(&cancel)
        .lines(
            || {},
            move |_| {
                canceller.cancel();
                Ok(())
            },
        )
        .await
        .unwrap_err();
    assert!(error.aborted);
}
