#[cfg(any(test, feature = "real-core"))]
use std::sync::Arc;

#[cfg(any(test, feature = "real-core"))]
use gpui_kit::{App, AppContext as _};
#[cfg(any(test, feature = "real-core"))]
use kchess_client::{CoreHandle, Hello, Mode, Options};

#[cfg(any(test, feature = "real-core"))]
use crate::core::{AppCore, CoreBridge, CoreEvents};

#[cfg(any(test, feature = "real-core"))]
pub struct TestCore {
    _profile: tempfile::TempDir,
}

#[cfg(any(test, feature = "real-core"))]
pub fn start_core(cx: &mut App) -> TestCore {
    start_core_with_lichess(cx, None)
}

#[cfg(any(test, feature = "real-core"))]
pub(crate) fn start_core_with_lichess(cx: &mut App, origin: Option<String>) -> TestCore {
    open(cx, origin, false)
}

#[cfg(any(test, feature = "real-core"))]
pub fn start_core_delivering(cx: &mut App, origin: Option<String>) -> TestCore {
    open(cx, origin, true)
}

#[cfg(any(test, feature = "real-core"))]
fn open(cx: &mut App, origin: Option<String>, deliver: bool) -> TestCore {
    let (profile, bridge, events) = embedded(origin);
    let events = deliver.then(|| bridge.deliver(events));
    let core = AppCore {
        bridge: Arc::new(bridge),
        events: cx.new(|_| CoreEvents),
    };
    cx.set_global(core.clone());
    let Some(mut events) = events else {
        return TestCore { _profile: profile };
    };
    cx.spawn(async move |cx| {
        while let Some(event) = events.recv().await {
            core.events.update(cx, |_, cx| cx.emit(event));
        }
    })
    .detach();
    TestCore { _profile: profile }
}

#[cfg(any(test, feature = "real-core"))]
pub(crate) fn embedded(
    origin: Option<String>,
) -> (tempfile::TempDir, CoreBridge, kchess_client::Events) {
    let profile = tempfile::tempdir().expect("a profile");
    let runtime = kchess_client::core_runtime().expect("the core's runtime");
    let mut config = kchess_core::Config::new(profile.path().to_path_buf());
    config.test = origin.map(|origin| kchess_core::TestSwitches {
        lichess_origin: Some(origin),
        ..Default::default()
    });
    let options = Options {
        config,
        hello: Hello {
            kind: "test".into(),
            capabilities: Vec::new(),
        },
        mode: Mode::Embedded,
        embed: kchess_service::embed(),
        reconnect: false,
        log: Arc::new(|_, _, _| {}),
        answer: None,
    };
    let (handle, events) = runtime
        .block_on(CoreHandle::open(options))
        .expect("the core");
    (profile, CoreBridge::new(runtime, handle), events)
}

const REAL_TIME_LIMIT: std::time::Duration = std::time::Duration::from_secs(30);

pub fn stepped_until(
    cx: &mut gpui_kit::TestAppContext,
    mut ready: impl FnMut(&mut gpui_kit::TestAppContext) -> bool,
) -> bool {
    let started = std::time::Instant::now();
    loop {
        cx.run_until_parked();
        if ready(cx) {
            return true;
        }
        if started.elapsed() > REAL_TIME_LIMIT {
            return false;
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
}

pub fn wait_in_real_time(
    cx: &mut gpui_kit::TestAppContext,
    what: &str,
    ready: impl FnMut(&mut gpui_kit::TestAppContext) -> bool,
) {
    assert!(
        stepped_until(cx, ready),
        "timed out after {REAL_TIME_LIMIT:?} waiting for {what}"
    );
}

pub fn open_window<V: gpui_kit::Render>(
    cx: &mut gpui_kit::TestAppContext,
    options: gpui_kit::WindowOptions,
    build: impl FnOnce(&mut gpui_kit::Window, &mut gpui_kit::App) -> gpui_kit::Entity<V> + 'static,
) -> (gpui_kit::AnyWindowHandle, gpui_kit::Entity<V>) {
    let opening = cx.update(|cx| gpui_kit::open_window(options, cx, build));
    cx.run_until_parked();
    let mut opening = std::pin::pin!(opening);
    let polled = std::future::Future::poll(
        opening.as_mut(),
        &mut std::task::Context::from_waker(std::task::Waker::noop()),
    );
    match polled {
        std::task::Poll::Ready(opened) => opened.expect("a window"),
        std::task::Poll::Pending => panic!("the window did not open"),
    }
}
