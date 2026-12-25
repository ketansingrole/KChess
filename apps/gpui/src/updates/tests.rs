#[test]
fn the_release_key_file_holds_one_key_or_none() {
    let committed = include_str!("../../update-key.pub");
    let has_key_line = committed
        .lines()
        .any(|line| !line.trim().is_empty() && !line.trim().starts_with('#'));
    assert_eq!(super::update_key().is_some(), has_key_line);
}

fn release(version: &str) -> kchess_updater::Release {
    let assets: Vec<_> = kchess_updater::Package::for_platform()
        .and_then(|package| kchess_updater::asset_name(version, package))
        .map(|name| serde_json::json!({ "name": name, "browser_download_url": "", "size": 0 }))
        .into_iter()
        .collect();
    serde_json::from_value(serde_json::json!({ "tag_name": version, "assets": assets }))
        .expect("a release")
}

#[gpui_kit::test]
fn a_failed_install_is_shown_until_kchess_is_up_to_date(cx: &mut gpui_kit::TestAppContext) {
    use gpui_kit::AppContext as _;
    let mut app = crate::e2e::Harness::start(cx);
    app.with_window(|_, cx| {
        crate::settings::change(cx, |settings| {
            settings.frontend.update_auto_check = true;
            settings.frontend.update_auto_download = false;
        });
        let failed = kchess_contracts::said::LAST_UPDATE_NOT_INSTALLED;
        let said = kchess_ui::text::said(&failed);
        let updates = cx.new(|cx| {
            let mut updates = super::Updates::new(super::Phase::Error, Some(&failed), cx);
            updates.current = "2026.1.1".into();
            updates.feed = Some("http://127.0.0.1:1".into());
            updates.schedule(cx);
            updates
        });
        updates.update(cx, |updates, cx| {
            assert_eq!(updates.phase, super::Phase::Checking);
            assert_eq!(updates.failure().as_ref(), Some(&said));
            updates.found(release("2026.1.2"), cx);
            assert_eq!(updates.phase, super::Phase::Available);
            assert_eq!(updates.failure().as_ref(), Some(&said));
            updates.found(release("2026.1.1"), cx);
            assert_eq!(updates.phase, super::Phase::UpToDate);
            assert_eq!(updates.failure(), None);
        });
    });
}
