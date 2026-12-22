use super::engine_status;
use super::open_with;
use kchess_contracts::types::EngineStatus;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::AtomicBool;
use std::sync::atomic::Ordering;

use kchess_contracts::calls;

use super::{Section, Settings, open};

struct Folder(PathBuf);

impl Folder {
    fn new(name: &str) -> Folder {
        let path =
            std::env::temp_dir().join(format!("kchess-settings-{name}-{}", std::process::id()));
        std::fs::create_dir_all(&path).expect("a folder");
        Folder(path)
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        std::fs::remove_dir_all(&self.0).ok();
    }
}

fn save_settings_through_the_core(settings: &mut Settings) {
    let stored = kchess_contracts::defaults::default_settings();
    settings
        .script
        .answer::<calls::SaveDesktopSettings>(stored.clone());
    let themes = kchess_contracts::types::CustomThemeReport {
        themes: Vec::new(),
        dir: String::new(),
        problems: Vec::new(),
    };
    settings
        .app
        .cx()
        .update(|cx| kchess_ui_app::settings::init(stored, Ok(themes), cx));
}

fn diagnostics_note(settings: &mut Settings) -> Option<String> {
    let page = settings.page.clone();
    settings
        .app
        .cx()
        .update(|cx| page.read(cx).exports.diagnostics_note.clone())
        .map(|note| kchess_ui::text::said(&note))
}

#[gpui_kit::test]
fn diagnostics_are_saved_where_chosen(cx: &mut gpui_kit::TestAppContext) {
    let folder = Folder::new("diagnostics");
    let file = folder.0.join("diagnostics.json");
    let mut settings = open(cx);
    settings.reveal(Section::Storage, "Diagnostics");
    settings.click("data-diagnostics");
    assert!(settings.app.cx().did_prompt_for_new_path());
    settings.app.cx().simulate_new_path_selection(|_| None);
    settings.drawn(|_, _| ());
    assert_eq!(diagnostics_note(&mut settings), None, "cancelled");

    settings.click("data-diagnostics");
    let chosen = file.clone();
    settings
        .app
        .cx()
        .simulate_new_path_selection(move |_| Some(chosen));
    settings.drawn(|_, _| ());
    assert_eq!(
        diagnostics_note(&mut settings).as_deref(),
        Some("Diagnostics exported")
    );
    let saved = std::fs::read_to_string(&file).expect("the diagnostics");
    let report: serde_json::Value = serde_json::from_str(&saved).expect("JSON");
    assert_eq!(report["client"], "gpui");
    assert!(report["logs"].is_array());
}

#[gpui_kit::test]
fn settings_are_backed_up_and_restored_from_files_chosen(cx: &mut gpui_kit::TestAppContext) {
    let folder = Folder::new("backup");
    let file = folder.0.join("kchess-settings.json");
    let mut settings = open(cx);
    save_settings_through_the_core(&mut settings);
    settings.script.answer::<calls::SettingsExport>(());
    settings.show(Section::Storage);
    settings.click("data-back-up-settings");
    let chosen = file.clone();
    settings
        .app
        .cx()
        .simulate_new_path_selection(move |_| Some(chosen));
    settings.drawn(|_, _| ());
    let exported = settings.script.calls::<calls::SettingsExport>();
    assert_eq!(
        exported[0][0].as_str(),
        Some(file.to_string_lossy().as_ref())
    );
    assert!(settings.shows("show-in-folder"));

    let restored = kchess_contracts::defaults::default_settings();
    settings.script.answer::<calls::SettingsImport>(restored);
    settings.click("data-restore-settings");
    settings.app.cx().run_until_parked();
    assert!(settings.app.cx().did_prompt_for_paths());
    let chosen = vec![file.clone()];
    settings
        .app
        .cx()
        .simulate_path_prompt_response(move |_| Some(chosen));
    settings.drawn(|_, _| ());
    assert_eq!(settings.script.count::<calls::SettingsImport>(), 1);

    settings
        .script
        .fail::<calls::SettingsImport>("That file is not a KChess settings backup.");
    settings.click("data-restore-settings");
    settings.app.cx().run_until_parked();
    let chosen = vec![file.clone()];
    settings
        .app
        .cx()
        .simulate_path_prompt_response(move |_| Some(chosen));
    settings.drawn(|_, _| ());
    let note = settings.app.cx().update({
        let page = settings.page.clone();
        move |cx| {
            page.read(cx)
                .exports
                .backup_note
                .as_ref()
                .map(kchess_ui::text::said)
        }
    });
    assert_eq!(
        note.as_deref(),
        Some("That file is not a KChess settings backup.")
    );
}

#[gpui_kit::test]
fn settings_are_not_backed_up_while_they_cannot_be_saved(cx: &mut gpui_kit::TestAppContext) {
    let folder = Folder::new("unsaved-backup");
    let file = folder.0.join("kchess-settings.json");
    let mut settings = open(cx);
    save_settings_through_the_core(&mut settings);
    settings.script.answer::<calls::SettingsExport>(());
    settings
        .script
        .fail::<calls::SaveDesktopSettings>("The disk is full");
    settings.show(Section::Storage);
    settings.app.cx().update(|cx| {
        kchess_ui_app::settings::change(cx, |settings| settings.core.engine_path = "sf".into())
    });
    settings.click("data-back-up-settings");
    let chosen = file.clone();
    settings
        .app
        .cx()
        .simulate_new_path_selection(move |_| Some(chosen));
    settings.drawn(|_, _| ());
    assert_eq!(settings.script.count::<calls::SettingsExport>(), 0);
    let note = settings.app.cx().update({
        let page = settings.page.clone();
        move |cx| {
            page.read(cx)
                .exports
                .backup_note
                .as_ref()
                .map(kchess_ui::text::said)
        }
    });
    assert!(
        note.as_deref()
            .is_some_and(|note| note.contains("The disk is full")),
        "{note:?}"
    );
}

#[gpui_kit::test]
fn diagnostics_that_cannot_be_written_say_why(cx: &mut gpui_kit::TestAppContext) {
    let folder = Folder::new("unwritable");
    let mut settings = open(cx);
    settings.reveal(Section::Storage, "Diagnostics");
    settings.click("data-diagnostics");

    let chosen = folder.0.join("missing").join("diagnostics.json");
    settings
        .app
        .cx()
        .simulate_new_path_selection(move |_| Some(chosen));
    settings.drawn(|_, _| ());
    let note = diagnostics_note(&mut settings).unwrap_or_default();
    assert!(!note.is_empty() && note != "Diagnostics exported", "{note}");
}

#[gpui_kit::test]
fn the_voice_history_is_exported(cx: &mut gpui_kit::TestAppContext) {
    let folder = Folder::new("voice");
    let file = folder.0.join("voice.json");
    let mut settings = open_with(cx, |script| {
        script
            .answer::<calls::VoiceHistory>(super::voice::phrases(1))
            .answer::<calls::VoiceHistoryDocument>("[]".into());
    });
    settings.show(Section::Voice);
    let before = settings.notifications();
    settings.click("voice-history-export");
    let chosen = file.clone();
    settings
        .app
        .cx()
        .simulate_new_path_selection(move |_| Some(chosen));
    settings.drawn(|_, _| ());
    assert_eq!(std::fs::read_to_string(&file).expect("the file"), "[]");
    assert_eq!(
        settings.notifications(),
        before + 1,
        "Saved the voice history"
    );
}

#[gpui_kit::test]
fn a_chosen_file_that_is_no_engine_says_so(cx: &mut gpui_kit::TestAppContext) {
    let trusted = Arc::new(AtomicBool::new(false));
    let mut settings = open_with(cx, |script| {
        let (trust, read) = (trusted.clone(), trusted.clone());
        script
            .on::<calls::TrustEnginePath>(move |_| {
                trust.store(true, Ordering::SeqCst);
                Ok(())
            })
            .on::<calls::EngineStatus>(move |_| {
                Ok(if read.load(Ordering::SeqCst) {
                    EngineStatus {
                        ready: false,
                        ..engine_status(false)
                    }
                } else {
                    engine_status(true)
                })
            });
    });
    settings.show(Section::Engine);
    let before = settings.notifications();
    settings.click("engine-choose");
    assert!(settings.app.cx().did_prompt_for_paths());
    settings
        .app
        .cx()
        .simulate_path_prompt_response(|_| Some(vec![PathBuf::from("/home/me/notes.txt")]));
    settings.drawn(|_, _| ());
    let asked = settings.script.calls::<calls::TrustEnginePath>();
    assert_eq!(asked.len(), 1);
    assert_eq!(settings.settings().core.engine_path, "/home/me/notes.txt");
    assert_eq!(settings.notifications(), before + 1, "not a chess engine");
    assert!(settings.shows("engine-use-bundled"));
}

#[gpui_kit::test]
fn offline_nothing_can_be_downloaded(cx: &mut gpui_kit::TestAppContext) {
    let mut settings = open(cx);
    settings
        .app
        .with_window(|_, cx| kchess_ui_app::network::go_offline(cx));
    settings.show(Section::Storage);
    assert!(!settings.enabled("storage-voice-download"));
    assert!(!settings.enabled("storage-tablebases-download"));
}
