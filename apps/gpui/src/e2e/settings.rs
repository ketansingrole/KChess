use super::Harness;
use crate::prefs::ViewPreference;
use serde_json::json;

#[gpui_kit::test]
fn settings_are_kept_when_the_app_restarts(cx: &mut gpui_kit::TestAppContext) {
    let mut app = Harness::start(cx);
    app.open_settings("Sound");
    app.click("sound");
    assert_eq!(app.find("sound").checked(), Some(false));
    let mut app = app.restart();
    app.open_settings("Sound");
    assert_eq!(app.find("sound").checked(), Some(false));
}

#[gpui_kit::test]
fn an_earlier_releases_window_and_interface_size_move_into_the_core(
    cx: &mut gpui_kit::TestAppContext,
) {
    use crate::interface_zoom::{Setting, setting};
    let mut app = Harness::start_with(cx, |profile| {
        let state = json!({ "x": 0, "y": 0, "width": 1100, "height": 800 });
        std::fs::write(profile.join("window-state.json"), state.to_string())
            .expect("the window state");
        std::fs::write(profile.join("interface-zoom.json"), r#"{"zoom":125}"#)
            .expect("the interface size");
    });
    assert_eq!(app.cx.update(|cx| setting(cx)), Setting::Percent(125));
    let size = app.with_window(|window, _| window.bounds().size);
    assert_eq!((size.width.as_f32(), size.height.as_f32()), (1100., 800.));
    app.wait_for_view_preference(ViewPreference::InterfaceZoom(Some(125)));
    app.wait_for_view_preference(ViewPreference::WindowState(Some(
        crate::window_state::WindowState {
            x: 0.,
            y: 0.,
            width: 1100.,
            height: 800.,
            maximized: false,
            full_screen: false,
        },
    )));
    let profile = app
        .profile
        .as_ref()
        .expect("the profile")
        .path()
        .to_path_buf();
    app.wait_for_app("the earlier release's files to be removed", |_| {
        !profile.join("window-state.json").exists() && !profile.join("interface-zoom.json").exists()
    });
}

#[gpui_kit::test]
fn storage_cleans_up_what_earlier_versions_left(cx: &mut gpui_kit::TestAppContext) {
    let mut profile = std::path::PathBuf::new();
    let mut app = Harness::start_with(cx, |dir| {
        profile = dir.to_path_buf();
        std::fs::create_dir_all(dir.join("IndexedDB/app.leveldb")).expect("IndexedDB");
        std::fs::write(
            dir.join("IndexedDB/app.leveldb/000003.log"),
            vec![0; 3 << 20],
        )
        .expect("a leftover");
        std::fs::write(dir.join("Cookies"), [0; 64]).expect("cookies");
        std::fs::create_dir_all(dir.join("databases")).expect("databases");
        std::fs::write(dir.join("databases/kept.txt"), "KChess's own").expect("an own file");
    });
    app.open_settings("Storage");
    let row = app
        .find("storage-leftovers")
        .label()
        .unwrap_or_default()
        .to_string();
    assert_eq!(row, "Files from earlier versions, 3.0 MB");
    let mut rows: Vec<(gpui_kit::Pixels, String)> =
        ["storage-leftovers", "storage-own", "storage-other"]
            .into_iter()
            .map(|id| {
                let row = app.find(id);
                let label = row.label().unwrap_or_default();
                let title = label.split(", ").next().unwrap_or_default().to_string();
                (row.bounds().top(), title)
            })
            .collect();
    rows.sort_by(|a, b| f32::from(a.0).total_cmp(&f32::from(b.0)));
    let mut segments: Vec<(String, gpui_kit::Pixels)> = Vec::new();
    for index in 0..9usize {
        if app.shows(("storage-segment", index)) {
            let segment = app.find(("storage-segment", index));
            let label = segment.label().unwrap_or_default().to_string();
            segments.push((label, segment.bounds().size.width));
        }
    }
    let titles: Vec<&str> = rows.iter().map(|(_, title)| title.as_str()).collect();
    let drawn: Vec<&str> = segments.iter().map(|(title, _)| title.as_str()).collect();
    assert_eq!(drawn, titles);
    assert!(
        segments.windows(2).all(|pair| pair[0].1 >= pair[1].1),
        "{segments:?}"
    );
    app.click("storage-leftovers-remove");
    app.click_label("Clean up");
    app.wait_gone("storage-leftovers");
    assert!(!profile.join("IndexedDB").exists() && !profile.join("Cookies").exists());
    assert!(profile.join("databases/kept.txt").exists());
}

#[gpui_kit::test]
fn a_compact_settings_dialog_shows_its_categories_or_one_with_a_way_back(
    cx: &mut gpui_kit::TestAppContext,
) {
    use gpui_kit::{px, size};
    let mut app = Harness::start(cx);
    app.cx
        .simulate_window_resize(app.window, size(px(640.), px(620.)));
    app.click("settings");
    assert!(app.shows("settings-sections"));
    assert!(!app.shows("settings-page"));
    assert!(!app.shows("settings-categories"));
    app.click("s1-2");
    assert!(app.shows("settings-page"));
    assert!(!app.shows("settings-sections"));
    assert_eq!(
        app.find("settings-categories").label(),
        Some("All settings")
    );
    app.click("settings-categories");
    assert!(app.shows("settings-sections"));
    assert!(!app.shows("settings-page"));
    app.cx
        .simulate_window_resize(app.window, size(px(1320.), px(880.)));
    app.settle();
    assert!(app.shows("settings-sections"));
    assert!(app.shows("settings-page"));
    assert!(!app.shows("settings-categories"));
}

#[gpui_kit::test]
fn settings_opened_at_a_category_in_a_compact_window_shows_that_category(
    cx: &mut gpui_kit::TestAppContext,
) {
    use gpui_kit::{px, size};
    let mut app = Harness::start(cx);
    app.cx
        .simulate_window_resize(app.window, size(px(640.), px(620.)));
    app.with_window(|window, cx| {
        crate::shell::open_settings(crate::pages::settings::Section::Sound, window, cx)
    });
    app.settle();
    assert!(app.shows("settings-page"));
    assert!(app.shows("settings-categories"));
    assert!(!app.shows("settings-sections"));
}

#[gpui_kit::test]
fn the_storage_page_settles_only_once_its_sizes_arrive(cx: &mut gpui_kit::TestAppContext) {
    let mut app = Harness::start(cx);
    app.answer_late::<kchess_contracts::calls::ProfileSize>(std::time::Duration::from_millis(500));
    app.open_settings("Storage");
    app.settle();
    let measured = app.with_window(|window, _| {
        use gpui_kit::test::TestWindowExt as _;
        window.try_find("storage-other").is_some()
    });
    assert!(measured, "settled before the profile's size arrived");
}

#[gpui_kit::test]
fn deleting_all_data_erases_the_profile_and_quits(cx: &mut gpui_kit::TestAppContext) {
    let mut profile = std::path::PathBuf::new();
    let mut app = Harness::start_with(cx, |dir| profile = dir.to_path_buf());
    app.answer_late::<kchess_contracts::calls::ProfileSize>(std::time::Duration::from_millis(200));
    app.open_settings("Storage");
    super::practice::reveal(&mut app, "settings-page", "data-delete-all");
    app.click("data-delete-all");
    let ok = gpui_kit::ElementId::from("ok");
    let mut confirm = None;
    app.wait_for("the dialog's Delete all data", |window, _| {
        use gpui_kit::test::TestQueryExt as _;
        confirm = window
            .find_all_by_label("Delete all data")
            .into_iter()
            .find(|element| element.path().contains(&ok))
            .map(|element| element.bounds().center());
        confirm.is_some()
    });
    assert!(profile.join("kchess.db").exists());
    let platform = app.cx.clone();
    let quits = platform.quit_requests();
    app.click_point(confirm.expect("found"));
    app.wait_for_app("KChess to quit", |_| platform.quit_requests() > quits);
    assert!(!profile.join("kchess.db").exists());
}
