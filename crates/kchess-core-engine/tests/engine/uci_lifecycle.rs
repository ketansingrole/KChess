use crate::support;

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::time::Duration;

use kchess_contracts::error::CoreError;
use kchess_contracts::said;
use kchess_core_engine::engine::uci::{
    DEFAULT_DEADLINE, EngineHub, UciController, search_cancelled,
};
use tokio::sync::oneshot;
use tokio_util::sync::CancellationToken;

const HANDSHAKE: Duration = DEFAULT_DEADLINE;

#[tokio::test]
async fn fails_a_search_whose_engine_closes_its_output_and_keeps_running() {
    let host = support::host();
    let hub = support::hub(&host);
    let engine = UciController::start(&hub, support::fake("mute", None), HANDSHAKE)
        .expect("spawn the fake engine");
    engine.ready().await.expect("handshake");
    let searched = tokio::time::timeout(
        Duration::from_secs(10),
        engine.search("go infinite", |_line: &str| {}, None, None),
    )
    .await
    .expect("the search ends");
    assert_eq!(
        searched.unwrap_err().message,
        "The engine stopped answering."
    );
    tokio::time::timeout(Duration::from_secs(5), engine.closed())
        .await
        .expect("the mute engine process exits");
}

#[tokio::test]
async fn an_engine_whose_line_never_ends_is_given_up() {
    let host = support::host();
    let hub = support::hub(&host);
    let engine = UciController::start(&hub, support::fake("long-line", None), HANDSHAKE)
        .expect("spawn the fake engine");
    let refused = engine.ready().await.expect_err("no line is read");
    assert_eq!(refused.said, said::INVALID_ENGINE_OUTPUT);
    tokio::time::timeout(Duration::from_secs(5), engine.closed())
        .await
        .expect("the engine is terminated");
}

async fn cancel_after(token: &CancellationToken, delay: Duration) {
    tokio::time::sleep(delay).await;
    token.cancel();
}

async fn maintained<T, Fut: std::future::Future<Output = Result<T, CoreError>>>(
    hub: &EngineHub,
    action: impl FnOnce() -> Fut,
) -> Result<T, CoreError> {
    let _hold = hub.suspend(|| {}).await?;
    action().await
}

#[tokio::test]
async fn kills_a_search_that_ignores_stop_instead_of_waiting_indefinitely() {
    let host = support::host();
    let hub = support::hub(&host);
    let engine = UciController::start(&hub, support::fake("stop-ignore", None), HANDSHAKE)
        .expect("spawn the fake engine");
    engine.ready().await.expect("handshake");
    let token = CancellationToken::new();
    let (result, ()) = tokio::join!(
        engine.search("go infinite", |_line: &str| {}, None, Some(&token)),
        cancel_after(&token, Duration::from_millis(20)),
    );
    let error = result.unwrap_err();
    assert!(error.message.contains("did not stop"), "{}", error.message);
    tokio::time::timeout(Duration::from_secs(5), engine.closed())
        .await
        .expect("the engine that ignored stop is terminated");
}

#[tokio::test]
async fn a_dropped_search_retires_its_engine() {
    let host = support::host();
    let hub = support::hub(&host);
    let engine = UciController::start(&hub, support::fake("stop-ack", None), HANDSHAKE)
        .expect("spawn the fake engine");
    engine.ready().await.expect("handshake");
    let mut search = Box::pin(engine.search("go infinite", |_line: &str| {}, None, None));
    tokio::select! {
        biased;
        _ = &mut search => panic!("an infinite search does not end by itself"),
        () = tokio::time::sleep(Duration::from_millis(20)) => {}
    }
    drop(search);
    assert_eq!(engine.failed(), Some(search_cancelled()));
    let next = engine
        .search("go movetime 1", |_line: &str| {}, None, None)
        .await
        .unwrap_err();
    assert_eq!(next, search_cancelled());
    tokio::time::timeout(Duration::from_secs(5), engine.closed())
        .await
        .expect("the retired engine process exits");
}

#[tokio::test]
async fn bounds_a_silent_startup_and_terminates_its_process() {
    let host = support::host();
    let hub = support::hub(&host);
    let engine = UciController::start(
        &hub,
        support::fake("silent", None),
        Duration::from_millis(20),
    )
    .expect("spawn the fake engine");
    let error = engine.ready().await.unwrap_err();
    assert!(error.message.contains("timed out"), "{}", error.message);
    tokio::time::timeout(Duration::from_secs(5), engine.closed())
        .await
        .expect("the timed-out engine process exits");
}

#[cfg(unix)]
#[tokio::test]
async fn waits_for_process_exit_before_replacement_and_blocks_new_engines_until_it_finishes() {
    let host = support::host();
    let hub = Arc::new(support::hub(&host));

    let engine = UciController::start(&hub, support::fake("ignore-term", None), HANDSHAKE)
        .expect("spawn the fake engine");
    engine.ready().await.expect("handshake");

    let replaced = Arc::new(AtomicBool::new(false));
    let (release, released) = oneshot::channel::<()>();
    let operation = {
        let hub = Arc::clone(&hub);
        let replaced = Arc::clone(&replaced);
        tokio::spawn(async move {
            maintained(&hub, move || async move {
                replaced.store(true, Ordering::SeqCst);
                let _ = released.await;
                Ok::<(), CoreError>(())
            })
            .await
        })
    };
    tokio::time::sleep(Duration::from_millis(50)).await;
    assert!(
        !replaced.load(Ordering::SeqCst),
        "the replacement waits for the engine to exit"
    );
    let blocked = hub.assert_available().unwrap_err();
    assert_eq!(
        blocked.message,
        "Stockfish is being updated. Retry shortly."
    );

    support::until("the replacement to start", || {
        replaced.load(Ordering::SeqCst)
    })
    .await;
    assert!(
        hub.assert_available().is_err(),
        "still blocked while the replacement runs"
    );
    release.send(()).expect("release the replacement");
    operation
        .await
        .expect("join")
        .expect("maintenance succeeds");
    hub.assert_available()
        .expect("available again after maintenance");

    let failed = maintained(&hub, || async {
        Err::<(), _>(CoreError::new(said::UPDATE_NOT_INSTALLED))
    })
    .await;
    assert_eq!(failed.unwrap_err().said, said::UPDATE_NOT_INSTALLED);
    hub.assert_available()
        .expect("a failed replacement also clears the flag");
}

#[cfg(unix)]
#[tokio::test]
async fn retains_the_executable_when_an_engine_will_not_exit_before_the_maintenance_deadline() {
    let host = support::host();

    let hub = support::hub(&host).with_exit_deadline(Duration::from_millis(100));
    let engine = UciController::start(&hub, support::fake("ignore-term", None), HANDSHAKE)
        .expect("spawn the fake engine");
    engine.ready().await.expect("handshake");

    let calls = AtomicUsize::new(0);
    let operation = maintained(&hub, || {
        calls.fetch_add(1, Ordering::SeqCst);
        async { Ok::<(), CoreError>(()) }
    })
    .await;
    let error = operation.unwrap_err();
    assert!(
        error.message.contains("previous engine was retained"),
        "{}",
        error.message
    );
    assert_eq!(
        calls.load(Ordering::SeqCst),
        0,
        "the executable is not replaced"
    );
    tokio::time::timeout(Duration::from_secs(5), engine.closed())
        .await
        .expect("the SIGKILL escalation ends the engine");
}

#[tokio::test]
async fn a_search_cancelled_as_it_finishes_is_cancelled() {
    let host = support::host();
    let hub = support::hub(&host);
    for _ in 0..20 {
        let engine = UciController::start(&hub, support::fake("search", None), HANDSHAKE)
            .expect("spawn the fake engine");
        engine.ready().await.expect("handshake");
        let token = CancellationToken::new();
        let cancels = token.clone();

        let result = engine
            .search(
                "go depth 1",
                move |line: &str| {
                    if line.starts_with("info") {
                        cancels.cancel();
                    }
                },
                None,
                Some(&token),
            )
            .await;
        assert_eq!(result.unwrap_err(), search_cancelled());
        engine.close();
    }
}
