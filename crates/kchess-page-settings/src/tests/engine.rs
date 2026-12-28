use super::Section;
use super::Settings;
use super::engine_status;
use super::open_with;
use kchess_contracts::calls;
use kchess_contracts::types::EngineInstalled;
use kchess_contracts::types::EngineManaged;
use kchess_contracts::types::EngineStatus;
use kchess_contracts::types::LichessEngine;
use kchess_contracts::types::Reply;
use kchess_contracts::types::ReviewAuto;
use kchess_ui_app::fixtures::{account, app_data};
use std::sync::Arc;
use std::sync::Mutex;

const MANAGED: &str = "/profile/engines/stockfish";

fn found(path: &str, installed: bool) -> EngineStatus {
    EngineStatus {
        ready: true,
        path: path.into(),
        bundled: path.is_empty(),
        managed: EngineManaged {
            installed,
            path: MANAGED.into(),
            version: installed.then(|| "17.1".into()),
            bytes: if installed { 80 << 20 } else { 0 },
        },
        can_download: true,
        identity: Some("stockfish".into()),
    }
}

fn core_finds(script: &kchess_ui_app::scripted::Script, installed: &Arc<Mutex<bool>>) {
    let installed = installed.clone();
    script
        .on::<calls::TrustEnginePath>(move |_| Ok(()))
        .on::<calls::EngineStatus>(move |_| Ok(found("", *installed.lock().unwrap())));
}

fn in_use(settings: &mut Settings) -> String {
    settings.settings().core.engine_path
}

#[gpui_kit::test]
fn downloading_stockfish_makes_it_the_engine_in_use(cx: &mut gpui_kit::TestAppContext) {
    let installed = Arc::new(Mutex::new(false));
    let mut settings = open_with(cx, |script| {
        core_finds(script, &installed);
        let installed = installed.clone();
        script.on::<calls::InstallEngine>(move |_| {
            *installed.lock().unwrap() = true;
            Ok(EngineInstalled {
                path: MANAGED.into(),
                version: "17.1".into(),
                updated: true,
            })
        });
    });
    settings.show(Section::Engine);
    assert_eq!(
        settings.label("engine-download").as_deref(),
        Some("Download")
    );
    assert!(
        !settings.shows("engine-use-bundled"),
        "the bundled one is in use"
    );
    assert!(
        !settings.shows("engine-delete"),
        "nothing downloaded to delete"
    );
    let before = settings.notifications();
    settings.click("engine-download");
    assert_eq!(settings.script.count::<calls::InstallEngine>(), 1);
    assert_eq!(in_use(&mut settings), MANAGED);
    assert_eq!(
        settings.notifications(),
        before + 1,
        "Stockfish 17.1 downloaded"
    );
    assert_eq!(
        settings.label("engine-download").as_deref(),
        Some("Check for update")
    );
    assert!(settings.shows("engine-delete"));
    assert!(settings.shows("engine-use-bundled"));
    assert!(!settings.shows("engine-use-downloaded"), "already in use");
    settings.click("engine-use-bundled");
    assert_eq!(in_use(&mut settings), "");
    assert!(settings.shows("engine-use-downloaded"));
    settings.click("engine-use-downloaded");
    assert_eq!(in_use(&mut settings), MANAGED);
}

#[gpui_kit::test]
fn a_failed_download_says_so_and_can_be_tried_again(cx: &mut gpui_kit::TestAppContext) {
    let mut settings = open_with(cx, |script| {
        script
            .answer::<calls::EngineStatus>(found("", false))
            .fail::<calls::InstallEngine>("The download stopped.");
    });
    settings.show(Section::Engine);
    let before = settings.notifications();
    settings.click("engine-download");
    assert_eq!(
        settings.notifications(),
        before + 1,
        "Could not download Stockfish"
    );
    assert_eq!(in_use(&mut settings), "");
    assert!(settings.enabled("engine-download"));
    settings.click("engine-download");
    assert_eq!(settings.script.count::<calls::InstallEngine>(), 2);
}

#[gpui_kit::test]
fn the_latest_stockfish_already_there_leaves_the_choice_alone(cx: &mut gpui_kit::TestAppContext) {
    let mut settings = open_with(cx, |script| {
        script
            .answer::<calls::EngineStatus>(found("", true))
            .answer::<calls::InstallEngine>(EngineInstalled {
                path: MANAGED.into(),
                version: "17.1".into(),
                updated: false,
            });
    });
    settings.show(Section::Engine);
    let before = settings.notifications();
    settings.click("engine-download");
    assert_eq!(settings.notifications(), before + 1);
    assert_eq!(in_use(&mut settings), "", "the bundled one stays in use");
}

#[gpui_kit::test]
fn deleting_the_downloaded_stockfish_asks_first(cx: &mut gpui_kit::TestAppContext) {
    let installed = Arc::new(Mutex::new(true));
    let mut settings = open_with(cx, |script| {
        core_finds(script, &installed);
        let installed = installed.clone();
        script.on::<calls::DeleteEngine>(move |_| {
            *installed.lock().unwrap() = false;
            Ok(())
        });
    });
    settings.change(|s| s.core.engine_path = MANAGED.into());
    settings.show(Section::Engine);
    settings.click("engine-delete");
    assert!(settings.asking());
    settings.cancel();
    assert!(!settings.asking());
    assert_eq!(settings.script.count::<calls::DeleteEngine>(), 0);
    assert_eq!(in_use(&mut settings), MANAGED);

    settings.click("engine-delete");
    settings.confirm("Delete");
    assert_eq!(settings.script.count::<calls::DeleteEngine>(), 1);
    assert_eq!(in_use(&mut settings), "", "the bundled one takes over");
    assert!(!settings.shows("engine-delete"));
    assert_eq!(
        settings.label("engine-download").as_deref(),
        Some("Download")
    );
}

#[gpui_kit::test]
fn a_refused_delete_keeps_the_engine(cx: &mut gpui_kit::TestAppContext) {
    let mut settings = open_with(cx, |script| {
        script
            .answer::<calls::EngineStatus>(found(MANAGED, true))
            .fail::<calls::DeleteEngine>("The file is in use.");
    });
    settings.change(|s| s.core.engine_path = MANAGED.into());
    settings.show(Section::Engine);
    let before = settings.notifications();
    settings.click("engine-delete");
    settings.confirm("Delete");
    assert_eq!(
        settings.notifications(),
        before + 1,
        "Could not delete Stockfish"
    );
    assert_eq!(in_use(&mut settings), MANAGED);
    assert!(settings.enabled("engine-delete"));
}

#[gpui_kit::test]
fn storage_downloads_and_deletes_stockfish(cx: &mut gpui_kit::TestAppContext) {
    let installed = Arc::new(Mutex::new(false));
    let mut settings = open_with(cx, |script| {
        core_finds(script, &installed);
        let (install, delete) = (installed.clone(), installed.clone());
        script
            .on::<calls::InstallEngine>(move |_| {
                *install.lock().unwrap() = true;
                Ok(EngineInstalled {
                    path: MANAGED.into(),
                    version: "17.1".into(),
                    updated: true,
                })
            })
            .on::<calls::DeleteEngine>(move |_| {
                *delete.lock().unwrap() = false;
                Ok(())
            });
    });
    settings.show(Section::Storage);
    assert_eq!(
        settings.label("storage-engine-download").as_deref(),
        Some("Download")
    );
    settings.click("storage-engine-download");
    assert_eq!(in_use(&mut settings), MANAGED);
    assert_eq!(
        settings.label("storage-engine-download").as_deref(),
        Some("Update")
    );
    let row = settings.label("storage-engine").unwrap_or_default();
    assert!(row.contains("Version 17.1 · 80.0 MB"), "{row}");
    settings.click("storage-engine-delete");
    settings.confirm("Delete");
    assert_eq!(settings.script.count::<calls::DeleteEngine>(), 1);
    assert!(!settings.shows("storage-engine-delete"));
    assert_eq!(in_use(&mut settings), "");
}

#[gpui_kit::test]
fn without_an_official_build_nothing_is_offered(cx: &mut gpui_kit::TestAppContext) {
    let mut settings = open_with(cx, |script| {
        script.answer::<calls::EngineStatus>(engine_status(true));
    });
    settings.show(Section::Storage);
    assert!(!settings.shows("storage-engine"));
    settings.show(Section::Engine);
    assert!(!settings.shows("engine-download"));
    assert!(settings.shows("engine-choose"));
}

#[gpui_kit::test]
fn automatic_review_off_turns_its_battery_switch_off(cx: &mut gpui_kit::TestAppContext) {
    let mut settings = open_with(cx, |_| {});
    settings.show(Section::Engine);
    assert!(settings.enabled("review-battery"));
    settings.click(("review-auto", 0usize));
    assert_eq!(settings.settings().core.review_auto, ReviewAuto::Off);
    assert!(!settings.enabled("review-battery"));
    assert!(settings.shows("reset-reviewAuto"));
    settings.click("reset-reviewAuto");
    assert_ne!(settings.settings().core.review_auto, ReviewAuto::Off);
    assert!(settings.enabled("review-battery"));
}

fn lichess_engine(id: &str, name: &str, here: bool) -> LichessEngine {
    LichessEngine {
        id: id.into(),
        name: name.into(),
        max_threads: 8,
        max_hash: 512,
        variants: vec!["chess".into()],
        here,
    }
}

#[gpui_kit::test]
fn lichess_engines_are_listed_registered_and_served(cx: &mut gpui_kit::TestAppContext) {
    let registered = Arc::new(Mutex::new(Vec::<LichessEngine>::new()));
    let mut settings = open_with(cx, |script| {
        let (list, register) = (registered.clone(), registered.clone());
        script
            .answer::<calls::LoadData>(app_data(vec![account("alice", true)]))
            .on::<calls::LichessEngines>(move |_| Ok(Reply::Done(list.lock().unwrap().clone())))
            .answer::<calls::LichessEngineServing>(false)
            .on::<calls::RegisterLichessEngine>(move |_| {
                let engine = lichess_engine("eei_studio", "KChess on this Mac", true);
                register.lock().unwrap().push(engine.clone());
                Ok(Reply::Done(engine))
            })
            .on::<calls::ServeLichessEngines>(|call| Ok(call.on));
    });
    settings.show(Section::Engine);
    assert_eq!(
        settings.label("lichess-engine-register-alice").as_deref(),
        Some("Register this computer")
    );
    assert!(
        !settings.shows("lichess-engine-serve"),
        "nothing here to serve"
    );
    settings.click("lichess-engine-register-alice");
    assert_eq!(settings.script.count::<calls::RegisterLichessEngine>(), 1);
    assert_eq!(
        settings
            .label("lichess-engine-rename-eei_studio")
            .as_deref(),
        Some("Rename KChess on this Mac")
    );
    assert_eq!(settings.checked("lichess-engine-serve"), Some(false));
    settings.click("lichess-engine-serve");
    assert_eq!(settings.checked("lichess-engine-serve"), Some(true));
    assert_eq!(
        settings.script.calls::<calls::ServeLichessEngines>().len(),
        1
    );
}

#[gpui_kit::test]
fn deleting_a_lichess_engine_asks_first(cx: &mut gpui_kit::TestAppContext) {
    let registered = Arc::new(Mutex::new(vec![lichess_engine(
        "eei_studio",
        "Studio",
        false,
    )]));
    let mut settings = open_with(cx, |script| {
        let (list, delete) = (registered.clone(), registered.clone());
        script
            .answer::<calls::LoadData>(app_data(vec![account("alice", true)]))
            .on::<calls::LichessEngines>(move |_| Ok(Reply::Done(list.lock().unwrap().clone())))
            .answer::<calls::LichessEngineServing>(false)
            .on::<calls::DeleteLichessEngine>(move |_| {
                delete.lock().unwrap().clear();
                Ok(Reply::Done(true))
            });
    });
    settings.show(Section::Engine);
    settings.click("lichess-engine-delete-eei_studio");
    settings.cancel();
    assert_eq!(settings.script.count::<calls::DeleteLichessEngine>(), 0);
    assert!(settings.shows("lichess-engine-delete-eei_studio"));
    settings.click("lichess-engine-delete-eei_studio");
    settings.confirm("Delete");
    assert_eq!(settings.script.count::<calls::DeleteLichessEngine>(), 1);
    assert!(!settings.shows("lichess-engine-delete-eei_studio"));
}

#[gpui_kit::test]
fn a_login_without_the_engine_permission_asks_to_reconnect(cx: &mut gpui_kit::TestAppContext) {
    let mut settings = open_with(cx, |script| {
        script
            .answer::<calls::LoadData>(app_data(vec![account("alice", true)]))
            .answer::<calls::LichessEngines>(Reply::NeedsReconnect)
            .answer::<calls::LichessEngineServing>(false);
    });
    settings.show(Section::Engine);
    assert!(settings.shows("lichess-engine-reconnect-alice"));
    assert!(!settings.shows("lichess-engine-register-alice"));
    settings
        .script
        .answer::<calls::LichessEngines>(Reply::Done(Vec::new()));
    settings.sign_in_again("lichess-engine-reconnect-alice");
    assert!(!settings.shows("lichess-engine-reconnect-alice"));
    assert!(settings.shows("lichess-engine-register-alice"));
}
