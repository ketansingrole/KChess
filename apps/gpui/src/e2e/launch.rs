use std::time::{Duration, Instant};

use gpui_kit::test::TestWindowExt as _;
use gpui_kit::{AppContext as _, TestAppContext};

use super::{Harness, draw, stand_in, use_layout};
use crate::launch::Look;

const WINDOW_BUDGET: Duration = Duration::from_secs(1);

fn prepare(cx: &mut TestAppContext) -> tempfile::TempDir {
    let profile = tempfile::tempdir().expect("a temporary profile");
    crate::profile::TEST_DATA_DIR.set(Some(profile.path().to_path_buf()));
    cx.executor().allow_parking();
    cx.update(|cx| {
        use_layout(cx, stand_in());
        crate::startup::init(cx);
        cx.set_reduce_motion(true);
    });
    profile
}

#[gpui_kit::test]
fn the_window_is_drawn_before_the_core_has_started(cx: &mut TestAppContext) {
    let _profile = prepare(cx);
    let began = Instant::now();
    let never = cx.update(|cx| {
        cx.background_spawn(futures::future::pending::<
            Result<crate::core::Opened, String>,
        >())
    });
    cx.update(|cx| crate::launch::begin_with(Look::default(), never, cx, |_| {}));
    cx.run_until_parked();
    let window = cx
        .update(|cx| cx.windows().first().copied())
        .expect("the window opened before the core");
    cx.update_window(window, |_, window, cx| {
        draw(window, cx);
        assert!(window.try_find("launch-loading").is_some());
    })
    .expect("the window draws");
    let drawn = began.elapsed();
    assert!(!cx.update(|cx| cx.has_global::<crate::core::AppCore>()));
    assert!(cx.update(|cx| crate::launch::times(cx).window.is_some()));
    assert!(
        drawn < WINDOW_BUDGET,
        "the first window took {drawn:?}, over its {WINDOW_BUDGET:?}"
    );
    crate::profile::TEST_DATA_DIR.set(None);
}

#[gpui_kit::test]
fn the_launch_window_becomes_the_workspace(cx: &mut TestAppContext) {
    let profile = prepare(cx);
    let (layout, dir) = (
        cx.update(|cx| crate::core::layout(cx)),
        profile.path().to_path_buf(),
    );
    let opening =
        cx.update(|cx| cx.background_spawn(async move { crate::core::open_profile(&layout, dir) }));
    cx.update(|cx| crate::launch::begin_with(Look::default(), opening, cx, crate::startup::start));
    super::started(cx);
    let windows = cx.update(|cx| cx.windows());
    assert_eq!(
        windows.len(),
        1,
        "the launch window is the one the app shows"
    );
    let window = windows[0];
    let mut app = Harness {
        cx: cx.clone(),
        window,
        profile: Some(profile),
        owns_app: false,
        quit: false,
    };
    app.find("settings");
    app.with_window(|window, cx| {
        use gpui_kit::component::WindowExt as _;
        use kchess_ui::notice::PushNotice as _;
        window.push_notice("Signed in", cx);
        assert!(!window.notifications(cx).is_empty());
    });
    app.cx
        .update_window(window, |_, window, cx| draw(window, cx))
        .expect("the window draws");
    let times = app.cx.update(|cx| crate::launch::times(cx));
    assert!(times.ready.is_some(), "the workspace drew its first frame");
}

#[gpui_kit::test]
fn a_core_that_cannot_open_the_profile_is_explained_in_the_launch_window(cx: &mut TestAppContext) {
    let _profile = prepare(cx);
    let refused = cx.update(|cx| {
        cx.background_spawn(async {
            Err::<crate::core::Opened, String>("KChess 9.9 (GPUI) is open on this profile.".into())
        })
    });
    cx.update(|cx| crate::launch::begin_with(Look::default(), refused, cx, |_| {}));
    cx.run_until_parked();
    assert_eq!(cx.update(|cx| cx.windows().len()), 1);
    assert!(cx.has_pending_prompt());
    crate::profile::TEST_DATA_DIR.set(None);
}
