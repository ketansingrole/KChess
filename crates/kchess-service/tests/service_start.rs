#![allow(
    clippy::disallowed_types,
    reason = "tests write their fixtures as JSON"
)]

use std::time::Duration;

use kchess_service::{Capability, Hello, Start, connect_or_start, discovery, protocol};
use support::{Cores, service_in};

mod support;

fn window(kind: &str) -> Hello {
    Hello {
        kind: kind.into(),
        capabilities: vec![Capability::Browser, Capability::Focus],
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn the_first_app_starts_the_service_and_the_second_reuses_it() {
    let profile = tempfile::tempdir().expect("profile");
    let runtime = tempfile::tempdir().expect("runtime");
    let _cores = Cores::of([profile.path()]);
    let earlier = runtime.path().join("core").join("1999.1.0");
    std::fs::create_dir_all(&earlier).expect("earlier release");
    let programs = tempfile::tempdir().expect("programs");
    let start = Start {
        binary: service_in(programs.path()),
        config: kchess_core::Config::default(),
        runtime: Some(runtime.path().join("core")),
    };
    let (gpui, _gpui_events) = connect_or_start(profile.path(), &window("gpui"), &start)
        .await
        .expect("started");
    let info = discovery::read_info(profile.path()).expect("core.json");
    assert_ne!(info.pid, std::process::id(), "a process of its own");
    let copied = runtime
        .path()
        .join("core")
        .join(protocol::release())
        .join(start.binary.file_name().expect("name"));
    assert!(copied.exists(), "it runs from this release's copy");
    assert!(!earlier.exists(), "other releases' copies are removed");

    let (second, _second_events) = connect_or_start(profile.path(), &window("second"), &start)
        .await
        .expect("reused");
    assert_eq!(
        discovery::read_info(profile.path()).expect("core.json").pid,
        info.pid
    );
    assert_ne!(gpui.connection(), second.connection());
    second.call("library", vec![]).await.expect("works");

    drop((gpui, second));
    let deadline = tokio::time::Instant::now() + Duration::from_secs(20);
    while discovery::read_info(profile.path()).is_some() {
        assert!(
            tokio::time::Instant::now() < deadline,
            "the service stops when idle"
        );
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_core_a_test_started_ends_with_the_test() {
    let profile = tempfile::tempdir().expect("profile");
    let runtime = tempfile::tempdir().expect("runtime");
    let cores = Cores::of([profile.path()]);
    let programs = tempfile::tempdir().expect("programs");
    let start = Start {
        binary: service_in(programs.path()),
        config: kchess_core::Config::default(),
        runtime: Some(runtime.path().to_path_buf()),
    };
    let (client, _events) = connect_or_start(profile.path(), &window("gpui"), &start)
        .await
        .expect("started");
    drop(client);
    let info = discovery::read_info(profile.path()).expect("core.json");
    assert_eq!(kchess_client::launched::running(profile.path()), [info.pid]);
    drop(cores);
    assert_eq!(
        kchess_client::launched::running(profile.path()),
        [] as [u32; 0],
        "the idle core is stopped with its test, not left to outlive it"
    );
}
