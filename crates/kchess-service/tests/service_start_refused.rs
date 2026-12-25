#![allow(
    clippy::disallowed_types,
    reason = "tests write their fixtures as JSON"
)]

use std::fs::File;
use std::path::Path;
use std::time::{Duration, Instant};

use kchess_service::{
    Capability, ConnectError, Hello, Start, connect_or_start, connect_or_start_within,
};
use support::{Cores, service_in};

mod support;

fn window() -> Hello {
    Hello {
        kind: "gpui".into(),
        capabilities: vec![Capability::Browser, Capability::Focus],
    }
}

fn start(programs: &Path, runtime: &Path) -> Start {
    Start {
        binary: service_in(programs),
        config: kchess_core::Config::default(),
        runtime: Some(runtime.to_path_buf()),
    }
}

fn hold_profile(profile: &Path) -> File {
    let lock = File::create(profile.join(kchess_host::config::PROFILE_LOCK)).expect("lock file");
    lock.try_lock().expect("the test holds the profile");
    lock
}

fn failure(started: Result<impl Sized, ConnectError>) -> String {
    match started {
        Err(ConnectError::Failed(message)) => message.english(),
        Err(other) => panic!("another failure: {other:?}"),
        Ok(_) => panic!("the core started"),
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_core_that_cannot_start_says_why_at_once_and_one_held_elsewhere_waits_for_it() {
    let runtime = tempfile::tempdir().expect("runtime");
    let programs = tempfile::tempdir().expect("programs");
    let start = start(programs.path(), runtime.path());
    let folder = tempfile::tempdir().expect("folder");
    let not_a_folder = folder.path().join("profile");
    let profile = tempfile::tempdir().expect("profile");
    let _cores = Cores::of([not_a_folder.as_path(), profile.path()]);

    std::fs::write(&not_a_folder, b"a file").expect("a file");
    let deadline = Duration::from_secs(5 * 60);
    let asked = Instant::now();
    let message =
        failure(connect_or_start_within(&not_a_folder, &window(), &start, deadline).await);
    assert!(
        message.starts_with("Could not lock the profile."),
        "{message}"
    );
    assert!(
        asked.elapsed() < deadline,
        "told after {:?}, not at the start deadline",
        asked.elapsed()
    );

    let held = hold_profile(profile.path());
    let asked = Instant::now();
    let message = failure(
        connect_or_start_within(profile.path(), &window(), &start, Duration::from_secs(1)).await,
    );
    assert_eq!(message, "Another KChess core still holds this profile.");
    assert!(asked.elapsed() >= Duration::from_secs(1));

    let starting = tokio::spawn({
        let profile = profile.path().to_path_buf();
        async move { connect_or_start(&profile, &window(), &start).await }
    });
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert!(
        !starting.is_finished(),
        "it waits while the profile is held"
    );
    drop(held);
    let (client, _events) = starting
        .await
        .expect("joined")
        .expect("started once the profile was released");
    client.call("library", vec![]).await.expect("works");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_start_too_slow_to_report_names_the_core_holding_the_profile() {
    let runtime = tempfile::tempdir().expect("runtime");
    let programs = tempfile::tempdir().expect("programs");
    let start = start(programs.path(), runtime.path());
    let profile = tempfile::tempdir().expect("profile");
    let _cores = Cores::of([profile.path()]);
    let _held = hold_profile(profile.path());
    let message =
        failure(connect_or_start_within(profile.path(), &window(), &start, Duration::ZERO).await);
    assert_eq!(message, "Another KChess core still holds this profile.");
}
