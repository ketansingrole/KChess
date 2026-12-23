use kchess_core::{Config, Core};
use serde_json::json;

use crate::support;

#[tokio::test]
async fn settings_are_backed_up_and_restored() {
    let (profile, files) = (
        tempfile::tempdir().expect("profile"),
        tempfile::tempdir().expect("files"),
    );
    let core =
        Core::open(Config::new(profile.path().to_path_buf()), support::host()).expect("opens");
    let mut chosen = core.call("desktopSettings", vec![]).await.expect("reads");
    chosen["zenMode"] = json!(true);
    chosen["soundVolume"] = json!(0.25);
    core.call("saveDesktopSettings", vec![chosen.clone()])
        .await
        .expect("saves");
    let path = files.path().join("kchess-settings.json");
    core.call("settingsExport", vec![json!(path.to_string_lossy())])
        .await
        .expect("backs up");
    let mut other = chosen.clone();
    other["zenMode"] = json!(false);
    other["soundVolume"] = json!(1);
    core.call("saveDesktopSettings", vec![other])
        .await
        .expect("saves");
    let restored = core
        .call("settingsImport", vec![json!(path.to_string_lossy())])
        .await
        .expect("restores");
    assert_eq!(restored["zenMode"], json!(true));
    assert_eq!(restored["soundVolume"], json!(0.25));
    let stored = core.call("desktopSettings", vec![]).await.expect("reads");
    assert_eq!(stored, restored);

    let stranger = files.path().join("other.json");
    std::fs::write(&stranger, r#"{ "theme": "dark" }"#).expect("writes");
    let refused = core
        .call("settingsImport", vec![json!(stranger.to_string_lossy())])
        .await
        .expect_err("not a backup");
    assert_eq!(
        refused.message,
        "That file is not a KChess settings backup."
    );
    core.close().await;
}

#[tokio::test]
async fn choosing_the_engine_keeps_a_desktop_change_saved_in_between() {
    let (profile, files) = (
        tempfile::tempdir().expect("profile"),
        tempfile::tempdir().expect("files"),
    );
    let core =
        Core::open(Config::new(profile.path().to_path_buf()), support::host()).expect("opens");
    let read_before_choosing = core.call("settings", vec![]).await.expect("reads");
    let mut desktop = core.call("desktopSettings", vec![]).await.expect("reads");
    let cloud_eval = !read_before_choosing["cloudEval"].as_bool().expect("a flag");
    desktop["cloudEval"] = json!(cloud_eval);
    core.call("saveDesktopSettings", vec![desktop])
        .await
        .expect("saves");
    let engine = files.path().join("stockfish");
    std::fs::write(&engine, b"").expect("writes");
    let engine = json!(engine.to_string_lossy());
    core.call("trustEnginePath", vec![engine.clone()])
        .await
        .expect("trusts");

    let saved = core
        .call("saveEnginePath", vec![engine.clone()])
        .await
        .expect("saves the engine");

    assert_eq!(saved["enginePath"], engine);
    assert_eq!(saved["cloudEval"], json!(cloud_eval));
    let stored = core.call("settings", vec![]).await.expect("reads");
    assert_eq!(stored, saved);
    let untrusted = files.path().join("other");
    let refused = core
        .call("saveEnginePath", vec![json!(untrusted.to_string_lossy())])
        .await
        .expect_err("an untrusted engine");
    assert_eq!(
        refused.said,
        kchess_contracts::said::CHOOSE_THE_STOCKFISH_EXECUTABLE_WITH_THE_FILE
    );
    let mut second = core.call("desktopSettings", vec![]).await.expect("reads");
    second["secondEnginePath"] = json!(untrusted.to_string_lossy());
    let refused = core
        .call("saveDesktopSettings", vec![second.clone()])
        .await
        .expect_err("an untrusted second engine");
    assert_eq!(
        refused.said,
        kchess_contracts::said::CHOOSE_THE_STOCKFISH_EXECUTABLE_WITH_THE_FILE
    );
    core.call("trustEnginePath", vec![second["secondEnginePath"].clone()])
        .await
        .expect("trusts");
    let kept = core
        .call("saveDesktopSettings", vec![second.clone()])
        .await
        .expect("a chosen second engine");
    assert_eq!(kept["secondEnginePath"], second["secondEnginePath"]);
    let stored = core.call("desktopSettings", vec![]).await.expect("reads");
    assert_eq!(stored, kept);

    let backup = files.path().join("another-computer.json");
    let mut theirs = kept.clone();
    theirs["enginePath"] = json!("/another/computer/first");
    theirs["secondEnginePath"] = json!("/another/computer/second");
    theirs["zenMode"] = json!(!kept["zenMode"].as_bool().expect("a flag"));
    std::fs::write(&backup, json!({ "kchessSettings": theirs }).to_string()).expect("writes");
    let restored = core
        .call("settingsImport", vec![json!(backup.to_string_lossy())])
        .await
        .expect("restores another computer's backup");
    assert_eq!(restored["enginePath"], kept["enginePath"]);
    assert_eq!(restored["secondEnginePath"], kept["secondEnginePath"]);
    assert_eq!(restored["zenMode"], theirs["zenMode"]);
    core.close().await;
}

#[tokio::test]
async fn a_window_saving_from_an_older_read_changes_only_what_it_changed() {
    let (profile, files) = (
        tempfile::tempdir().expect("profile"),
        tempfile::tempdir().expect("files"),
    );
    let core =
        Core::open(Config::new(profile.path().to_path_buf()), support::host()).expect("opens");
    let read_by_both = core.call("desktopSettings", vec![]).await.expect("reads");
    let engine = files.path().join("stockfish");
    std::fs::write(&engine, b"").expect("writes");
    let engine = json!(engine.to_string_lossy());
    core.call("trustEnginePath", vec![engine.clone()])
        .await
        .expect("trusts");
    core.call("saveEnginePath", vec![engine.clone()])
        .await
        .expect("the command line chooses an engine");

    let zen = !read_by_both["zenMode"].as_bool().expect("a flag");
    for (key, value) in [("soundVolume", json!(0.25)), ("zenMode", json!(zen))] {
        let mut wanted = read_by_both.clone();
        wanted[key] = value;
        core.call("saveDesktopSettings", vec![wanted, read_by_both.clone()])
            .await
            .expect("a window saves");
    }

    let mut all = read_by_both;
    all["enginePath"] = engine;
    all["soundVolume"] = json!(0.25);
    all["zenMode"] = json!(zen);
    let stored = core.call("desktopSettings", vec![]).await.expect("reads");
    assert_eq!(stored, all);
    core.close().await;
}
