use super::TABLEBASE_BYTES;
use super::tablebases;
use kchess_contracts::types::TablebasePhase;
use kchess_contracts::types::TablebaseProgress;
use kchess_contracts::voice::Phase;
use kchess_contracts::voice::Progress;
use kchess_ui_app::core::CoreEvent;
use std::sync::Arc;
use std::sync::atomic::AtomicBool;
use std::sync::atomic::Ordering;

use kchess_contracts::calls;

use super::{Section, engine_status, open, open_with, voice_model};
use kchess_contracts::types::EngineStatus;

#[gpui_kit::test]
fn clearing_local_scores_asks_first(cx: &mut gpui_kit::TestAppContext) {
    let mut settings = open_with(cx, |script| {
        script.answer::<calls::ClearRuns>(());
    });
    settings.show(Section::Storage);
    let page = settings.page.clone();
    let note = move |settings: &mut super::Settings| {
        settings
            .app
            .cx()
            .update(|cx| page.read(cx).runs_note.clone())
            .map(|note| kchess_ui::text::said(&note))
    };
    settings.click("data-clear-runs");
    settings.cancel();
    assert_eq!(settings.script.count::<calls::ClearRuns>(), 0);
    settings.click("data-clear-runs");
    settings.confirm("Clear");
    assert_eq!(settings.script.count::<calls::ClearRuns>(), 1);
    assert_eq!(
        note(&mut settings).as_deref(),
        Some("Local scores and progress cleared")
    );

    settings
        .script
        .fail::<calls::ClearRuns>("The profile is read-only.");
    settings.click("data-clear-runs");
    settings.confirm("Clear");
    assert_eq!(
        note(&mut settings).as_deref(),
        Some("The profile is read-only.")
    );
}

#[gpui_kit::test]
fn deleting_all_data_asks_first_return_never_confirms_and_then_quits(
    cx: &mut gpui_kit::TestAppContext,
) {
    use gpui_kit::test::TestWindowExt as _;
    use std::sync::atomic::AtomicUsize;
    static QUITS: AtomicUsize = AtomicUsize::new(0);
    let mut settings = open_with(cx, |script| {
        script.answer::<calls::DeleteAllData>(());
    });
    settings.app.with_window(|_, cx| {
        cx.set_global(crate::host::Host {
            quit: Some(|_| {
                QUITS.fetch_add(1, Ordering::SeqCst);
            }),
            ..Default::default()
        })
    });
    settings.show(Section::Storage);
    settings.click("data-delete-all");
    assert!(settings.asking());
    settings.cancel();
    assert_eq!(settings.script.count::<calls::DeleteAllData>(), 0);

    settings.click("data-delete-all");
    settings.drawn(|window, cx| window.press("enter", cx));
    settings.app.cx().run_until_parked();
    assert_eq!(settings.script.count::<calls::DeleteAllData>(), 0);
    assert_eq!(QUITS.load(Ordering::SeqCst), 0);

    if !settings.asking() {
        settings.click("data-delete-all");
    }
    settings.confirm("Delete all data");
    assert_eq!(settings.script.count::<calls::DeleteAllData>(), 1);
    assert_eq!(QUITS.load(Ordering::SeqCst), 1);
}

#[gpui_kit::test]
fn a_failed_delete_all_data_says_why_and_does_not_quit(cx: &mut gpui_kit::TestAppContext) {
    let mut settings = open_with(cx, |script| {
        script.fail::<calls::DeleteAllData>(
            "Could not remove KChess's key from the system keychain. Unlock it and try again.",
        );
    });
    settings.show(Section::Storage);
    settings.click("data-delete-all");
    settings.confirm("Delete all data");
    assert_eq!(settings.script.count::<calls::DeleteAllData>(), 1);
    assert_eq!(settings.notifications(), 1);
}

#[gpui_kit::test]
fn the_speech_model_row_follows_a_download_from_any_window(cx: &mut gpui_kit::TestAppContext) {
    use kchess_contracts::events::CoreEvent;
    use kchess_contracts::types::ProfileArea;
    use kchess_contracts::voice::{Phase, Progress};
    use kchess_ui_app::core::{AppCore, ClientEvent};
    let mut settings = open_with(cx, |_| {});
    settings.show(Section::Storage);
    let asked = settings.script.count::<calls::VoiceModelStatus>();
    let progress = Progress {
        phase: Phase::Downloading,
        received: 5,
        total: Some(10),
    };
    settings.app.cx().update(|cx| {
        let events = cx.global::<AppCore>().events.clone();
        events.update(cx, |_, cx| {
            cx.emit(ClientEvent::Event(CoreEvent::VoiceModelProgress(
                progress.clone(),
            )))
        });
    });
    settings.drawn(|_, _| ());
    let page = settings.page.clone();
    let shown = settings
        .app
        .cx()
        .update(|cx| page.read(cx).voice_model.clone())
        .expect("the model's status");
    assert!(shown.busy);
    assert_eq!(shown.progress, Some(progress));

    settings
        .app
        .cx()
        .executor()
        .advance_clock(std::time::Duration::from_secs(30));
    settings.drawn(|_, _| ());
    assert_eq!(
        settings.script.count::<calls::VoiceModelStatus>(),
        asked,
        "nothing asks again while the download goes on"
    );

    settings
        .script
        .answer::<calls::VoiceModelStatus>(kchess_contracts::voice::Status {
            installed: true,
            bytes: 200,
            busy: false,
            progress: None,
        });
    let script = settings.script.clone();
    settings
        .app
        .cx()
        .update(|cx| script.changed_elsewhere(cx, vec![ProfileArea::VoiceModel]));
    settings.drawn(|_, _| ());
    let installed = settings
        .app
        .cx()
        .update(|cx| page.read(cx).voice_model.clone())
        .expect("the model's status");
    assert!(installed.installed && !installed.busy);
}

#[gpui_kit::test]
fn the_speech_row_follows_a_job_even_without_a_progress_event(cx: &mut gpui_kit::TestAppContext) {
    use kchess_contracts::types::{Job, JobDetail, JobId, JobKind, JobOwner, JobPhase, Revised};
    use kchess_contracts::voice::{Phase, Progress};
    use kchess_ui_app::core::CoreEvent;
    let mut settings = open_with(cx, |script| {
        script.answer::<calls::WatchJobs>(Revised {
            revision: 1,
            value: Vec::new(),
        });
    });
    settings.show(Section::Storage);
    let script = settings.script.clone();
    let progress = Progress {
        phase: Phase::Downloading,
        received: 5,
        total: Some(10),
    };
    let page = settings.page.clone();
    let job = Job {
        id: JobId(9),
        kind: JobKind::VoiceModel,
        owner: JobOwner::Profile,
        phase: JobPhase::Running,
        cancellable: true,
        done: 5,
        total: Some(10),
        detail: Some(JobDetail::VoiceModel(progress.clone())),
    };
    settings.app.cx().update(|cx| {
        script.emit(
            cx,
            CoreEvent::JobsRevised(Revised {
                revision: 2,
                value: vec![job],
            }),
        );
    });
    settings.drawn(|_, _| ());
    let shown = settings
        .app
        .cx()
        .update(|cx| page.read(cx).voice_model.clone())
        .unwrap();
    assert_eq!(shown.progress, Some(progress));
    script.answer::<calls::VoiceModelStatus>(voice_model(true));
    settings.app.cx().update(|cx| {
        script.emit(
            cx,
            CoreEvent::JobsRevised(Revised {
                revision: 3,
                value: Vec::new(),
            }),
        );
    });
    settings.drawn(|_, _| ());
    let shown = settings
        .app
        .cx()
        .update(|cx| page.read(cx).voice_model.clone())
        .unwrap();
    assert!(shown.installed && !shown.busy);
}

#[gpui_kit::test]
fn a_tablebase_download_from_another_window_shows_here_and_app_wide(
    cx: &mut gpui_kit::TestAppContext,
) {
    use kchess_contracts::types::{
        Job, JobDetail, JobId, JobKind, JobOwner, JobPhase, Revised, TablebasePhase,
        TablebaseProgress,
    };
    let mut settings = open_with(cx, |script| {
        script.answer::<calls::WatchJobs>(Revised {
            revision: 1,
            value: Vec::new(),
        });
    });
    settings.show(Section::Storage);
    assert!(!settings.shows("storage-tablebases-cancel"));
    let report = |revision, phase, state| {
        kchess_ui_app::core::CoreEvent::JobsRevised(Revised {
            revision,
            value: vec![Job {
                id: JobId(1),
                kind: JobKind::TablebaseDownload,
                owner: JobOwner::Profile,
                phase: state,
                cancellable: true,
                done: 500_000_000,
                total: Some(1_000_000_000),
                detail: Some(JobDetail::Tablebases(TablebaseProgress {
                    phase,
                    received: 500_000_000,
                    total: 1_000_000_000,
                    message: None,
                })),
            }],
        })
    };
    let script = settings.script.clone();
    settings.app.cx().update(|cx| {
        script.emit(
            cx,
            report(2, TablebasePhase::Downloading, JobPhase::Running),
        )
    });
    assert!(settings.shows("storage-tablebases-cancel"));
    let line = |settings: &mut super::Settings| {
        settings.app.cx().update(|cx| {
            kchess_ui_data::downloads::handle(cx)
                .read(cx)
                .tablebases_line()
        })
    };
    let (share, _) = line(&mut settings).expect("the download, app-wide");
    assert_eq!(share, Some(0.5));
    let asked = script.count::<calls::TablebaseStatus>();
    settings
        .app
        .cx()
        .update(|cx| script.emit(cx, report(3, TablebasePhase::Done, JobPhase::Finished)));
    assert_eq!(line(&mut settings), None);
    assert!(
        script.count::<calls::TablebaseStatus>() > asked,
        "what is now installed is read again"
    );
}

fn downloads<R>(
    settings: &mut super::Settings,
    read: impl FnOnce(&kchess_ui_data::downloads::Downloads) -> R,
) -> R {
    settings
        .app
        .cx()
        .update(|cx| read(kchess_ui_data::downloads::handle(cx).read(cx)))
}

#[gpui_kit::test]
fn a_stockfish_download_shows_app_wide_until_it_ends(cx: &mut gpui_kit::TestAppContext) {
    let mut settings = open_with(cx, |script| {
        script.answer::<calls::EngineStatus>(EngineStatus {
            can_download: true,
            ..engine_status(true)
        });
    });
    settings.show(Section::Storage);
    let install = settings.script.hold::<calls::InstallEngine>();
    settings
        .script
        .fail::<calls::InstallEngine>("Lichess is down");
    settings.click("storage-engine-download");
    assert!(downloads(&mut settings, |downloads| downloads.stockfish()));
    install.release();
    settings.drawn(|_, _| ());
    assert!(!downloads(&mut settings, |downloads| downloads.stockfish()));
}

#[gpui_kit::test]
fn a_speech_model_download_from_voice_input_shows_app_wide_until_the_model_is_ready(
    cx: &mut gpui_kit::TestAppContext,
) {
    use kchess_contracts::types::ProfileArea;
    use kchess_contracts::voice::{Phase, Progress};
    let mut settings = open(cx);
    settings.show(Section::Storage);
    let script = settings.script.clone();
    settings.app.cx().update(|cx| {
        script.emit(
            cx,
            kchess_ui_app::core::CoreEvent::VoiceModelProgress(Progress {
                phase: Phase::Downloading,
                received: 25 * 1024 * 1024,
                total: Some(50 * 1024 * 1024),
            }),
        )
    });
    let line = downloads(&mut settings, |downloads| downloads.speech_line());
    let (share, text) = line.expect("the speech model's download, app-wide");
    assert_eq!(share, Some(0.5));
    assert!(text.starts_with("Downloading… "), "{text}");
    let asked = script.count::<calls::VoiceModelStatus>();
    settings
        .app
        .cx()
        .executor()
        .advance_clock(std::time::Duration::from_secs(30));
    settings.drawn(|_, _| ());
    assert!(downloads(&mut settings, |downloads| downloads
        .speech()
        .is_some()));
    assert_eq!(
        script.count::<calls::VoiceModelStatus>(),
        asked,
        "nothing asks again while the download goes on"
    );
    script.answer::<calls::VoiceModelStatus>(voice_model(true));
    settings
        .app
        .cx()
        .update(|cx| script.changed_elsewhere(cx, vec![ProfileArea::VoiceModel]));
    settings.drawn(|_, _| ());
    assert!(downloads(&mut settings, |downloads| downloads
        .speech()
        .is_none()));
}

const MB: u64 = 1024 * 1024;

#[gpui_kit::test]
fn cancelling_a_tablebase_download_offers_to_resume(cx: &mut gpui_kit::TestAppContext) {
    let stopped = Arc::new(AtomicBool::new(false));
    let mut settings = open_with(cx, |script| {
        let (read, cancel) = (stopped.clone(), stopped.clone());
        script
            .on::<calls::TablebaseStatus>(move |_| {
                Ok(tablebases(if read.load(Ordering::SeqCst) {
                    100 * MB
                } else {
                    0
                }))
            })
            .on::<calls::TablebaseCancel>(move |_| {
                cancel.store(true, Ordering::SeqCst);
                Ok(())
            })
            .answer::<calls::TablebaseInstall>(tablebases(100 * MB));
    });
    settings.show(Section::Storage);
    let held = settings.script.hold::<calls::TablebaseInstall>();
    settings.click("storage-tablebases-download");
    settings.click("storage-tablebases-cancel");
    assert_eq!(settings.script.count::<calls::TablebaseCancel>(), 1);
    settings.core_sends(CoreEvent::TablebaseProgress(TablebaseProgress {
        phase: TablebasePhase::Cancelled,
        received: 100 * MB,
        total: TABLEBASE_BYTES,
        message: None,
    }));
    held.release();
    settings.drawn(|_, _| ());
    assert!(!settings.shows("storage-tablebases-cancel"));
    assert_eq!(
        settings.label("storage-tablebases-download").as_deref(),
        Some("Resume")
    );
    assert!(
        !settings.shows("storage-tablebases-error"),
        "cancelling is no failure"
    );
}

#[gpui_kit::test]
fn a_failed_tablebase_download_says_why(cx: &mut gpui_kit::TestAppContext) {
    let mut settings = open_with(cx, |script| {
        script.fail::<calls::TablebaseInstall>("The server stopped sending.");
    });
    settings.show(Section::Storage);
    settings.click("storage-tablebases-download");
    assert!(settings.shows("storage-tablebases-error"));
    assert!(!settings.shows("storage-tablebases-cancel"));
    assert_eq!(
        settings.label("storage-tablebases-download").as_deref(),
        Some("Download")
    );

    settings.show(Section::Sound);
    settings.show(Section::Storage);
    assert!(!settings.shows("storage-tablebases-error"));
}

#[gpui_kit::test]
fn a_download_on_a_full_disk_asks_first(cx: &mut gpui_kit::TestAppContext) {
    let mut settings = open_with(cx, |script| {
        script.answer::<calls::TablebaseInstall>(tablebases(0));
    });
    settings
        .app
        .with_window(|_, cx| cx.set_global(kchess_ui_data::room::PinnedFreeSpace(100 * MB)));
    settings.show(Section::Storage);
    settings.click("storage-tablebases-download");
    assert!(settings.asking(), "Your disk is almost full");
    settings.cancel();
    assert_eq!(settings.script.count::<calls::TablebaseInstall>(), 0);
    settings.click("storage-tablebases-download");
    settings.confirm("Download anyway");
    assert_eq!(settings.script.count::<calls::TablebaseInstall>(), 1);
}

#[gpui_kit::test]
fn the_voice_model_downloads_with_its_progress_and_deletes(cx: &mut gpui_kit::TestAppContext) {
    let installed = Arc::new(AtomicBool::new(false));
    let mut settings = open_with(cx, |script| {
        let (read, install, delete) = (installed.clone(), installed.clone(), installed.clone());
        script
            .on::<calls::VoiceModelStatus>(move |_| {
                let mut status = voice_model(read.load(Ordering::SeqCst));
                status.bytes = if status.installed { 48 * MB } else { 0 };
                Ok(status)
            })
            .on::<calls::VoiceModelInstall>(move |_| {
                install.store(true, Ordering::SeqCst);
                Ok(())
            })
            .on::<calls::VoiceModelDelete>(move |_| {
                delete.store(false, Ordering::SeqCst);
                Ok(())
            });
    });
    settings.show(Section::Storage);
    let held = settings.script.hold::<calls::VoiceModelInstall>();
    settings.click("storage-voice-download");
    settings.core_sends(CoreEvent::VoiceModelProgress(Progress {
        phase: Phase::Downloading,
        received: 10 * MB,
        total: Some(50 * MB),
    }));
    assert_eq!(
        settings.label("storage-voice").as_deref(),
        Some("Voice input, Downloading… 10.0 MB of 50.0 MB")
    );
    assert!(!settings.shows("storage-voice-download"), "downloading");
    held.release();
    settings.drawn(|_, _| ());
    assert_eq!(
        settings.label("storage-voice").as_deref(),
        Some("Voice input, English speech model · 48.0 MB")
    );
    settings.click("storage-voice-delete");
    settings.cancel();
    assert_eq!(settings.script.count::<calls::VoiceModelDelete>(), 0);
    settings.click("storage-voice-delete");
    settings.confirm("Delete");
    assert_eq!(settings.script.count::<calls::VoiceModelDelete>(), 1);
    assert!(settings.shows("storage-voice-download"));
}

#[gpui_kit::test]
fn resetting_the_counters_asks_first(cx: &mut gpui_kit::TestAppContext) {
    let reset = Arc::new(AtomicBool::new(false));
    let mut settings = open_with(cx, |script| {
        let (read, write) = (reset.clone(), reset.clone());
        script
            .on::<calls::Usage>(move |_| {
                let requests = if read.load(Ordering::SeqCst) { 0 } else { 12 };
                Ok(serde_json::from_value(serde_json::json!({
                    "accounts": {
                        "": { "total": { "bytesIn": 4096, "requests": requests }, "byKind": {} }
                    },
                    "dbBytes": 0,
                }))
                .expect("a usage report"))
            })
            .on::<calls::ResetUsage>(move |_| {
                write.store(true, Ordering::SeqCst);
                Ok(())
            });
    });
    settings.show(Section::Storage);
    let downloaded = settings.label("storage-downloaded").unwrap_or_default();
    assert!(downloaded.contains("12 requests"), "{downloaded}");
    assert!(settings.enabled("data-reset-usage"));
    settings.click("data-reset-usage");
    settings.cancel();
    assert_eq!(settings.script.count::<calls::ResetUsage>(), 0);
    settings.click("data-reset-usage");
    settings.confirm("Reset");
    assert_eq!(settings.script.count::<calls::ResetUsage>(), 1);
    assert!(!settings.enabled("data-reset-usage"), "nothing counted now");
}

#[gpui_kit::test]
fn a_failed_clean_up_says_why(cx: &mut gpui_kit::TestAppContext) {
    let mut settings = open_with(cx, |script| {
        script
            .answer::<calls::LeftoverSize>(3 * MB)
            .fail::<calls::RemoveLeftovers>("A file is in use.");
    });
    settings.show(Section::Storage);
    settings.click("storage-leftovers-remove");
    settings.confirm("Clean up");
    assert!(settings.shows("storage-leftovers-error"));
    assert!(settings.enabled("storage-leftovers-remove"));
}

#[gpui_kit::test]
fn storage_adds_up_what_kchess_keeps(cx: &mut gpui_kit::TestAppContext) {
    let mut settings = open_with(cx, |script| {
        script
            .answer::<calls::ProfileSize>(300 * MB)
            .answer::<calls::LeftoverSize>(100 * MB)
            .answer::<calls::TablebaseStatus>(tablebases(TABLEBASE_BYTES / 2));
    });
    settings.show(Section::Storage);
    let total = settings.label("storage-total").unwrap_or_default();

    assert_eq!(total, "KChess uses 569 MB");
    let mut parts = Vec::new();
    for index in 0..3usize {
        if settings.shows(("storage-segment", index)) {
            parts.extend(settings.label(("storage-segment", index)));
        }
    }
    assert_eq!(
        parts,
        ["Endgame tablebases", "Files from earlier versions"],
        "the profile's other files are not more than what has a row"
    );
}

#[gpui_kit::test]
fn the_human_play_model_is_downloaded_and_deleted_from_storage(cx: &mut gpui_kit::TestAppContext) {
    let mut settings = open_with(cx, |script| {
        script
            .answer::<calls::HumanModelInstall>(super::human_model(true))
            .answer::<calls::HumanModelDelete>(super::human_model(false));
    });
    settings.show(Section::Storage);
    assert_eq!(
        settings.label("storage-human-model").as_deref(),
        Some("Human-like play (Maia), Moves people of a rating play · 20.0 MB")
    );
    settings.click("storage-human-model-download");
    assert!(!settings.shows("storage-human-model-download"));
    settings.click("storage-human-model-delete");
    settings.click_label("Delete");
    assert!(settings.shows("storage-human-model-download"));
    assert!(!settings.shows("storage-human-model-error"));
}

fn kept(games: i64) -> kchess_contracts::types::Keyed<kchess_contracts::types::AccountStorage> {
    kchess_contracts::types::Keyed(vec![(
        "alice".into(),
        kchess_contracts::types::AccountStorage {
            games,
            bytes: games * 1000,
            cache_bytes: 0,
        },
    )])
}

fn account_line(settings: &mut super::Settings) -> (String, String) {
    settings
        .drawn(|_, cx| crate::accounts::kept(kchess_ui_app::accounts::handle(cx).read(cx), "alice"))
}

#[gpui_kit::test]
fn stored_sizes_are_read_only_while_settings_shows_them(cx: &mut gpui_kit::TestAppContext) {
    let data = super::app_data(vec![super::account("alice", true)]);
    let mut settings = open_with(cx, |script| {
        script
            .answer::<calls::LoadData>(data.clone())
            .answer::<calls::SyncGames>(data.clone())
            .answer::<calls::AccountsStorage>(kept(7));
    });
    let sync = |settings: &mut super::Settings| {
        settings.drawn(|window, cx| {
            kchess_ui_app::accounts::handle(cx)
                .update(cx, |accounts, cx| accounts.sync(None, window, cx));
        });
        settings.drawn(|_, _| ());
    };
    let measured = |settings: &super::Settings| settings.script.count::<calls::AccountsStorage>();
    settings.show(Section::Sound);
    assert_eq!(measured(&settings), 0, "no section showing sizes is open");

    let hold = settings.script.hold::<calls::AccountsStorage>();
    settings.show(Section::Accounts);
    assert_eq!(measured(&settings), 1);
    assert_eq!(account_line(&mut settings), ("…".into(), "…".into()));
    hold.release();
    assert_eq!(
        account_line(&mut settings),
        ("7".into(), kchess_ui::widgets::format_bytes(7000.))
    );

    let counted = settings.script.count::<calls::Usage>();
    sync(&mut settings);
    assert_eq!(settings.script.count::<calls::Usage>(), counted + 1);
    assert_eq!(measured(&settings), 2, "a sync while they show");
    settings.show(Section::Storage);
    let shown = measured(&settings);
    assert!(shown > 2);
    let page = settings.page.clone();
    settings.app.with_window(|window, cx| {
        <super::SettingsPage as kchess_ui_nav::page::PageView>::hidden(&page, window, cx);
    });
    sync(&mut settings);
    assert_eq!(measured(&settings), shown, "closed");
    let page = settings.page.clone();
    settings.app.with_window(|window, cx| {
        <super::SettingsPage as kchess_ui_nav::page::PageView>::shown(&page, false, window, cx);
    });
    settings.drawn(|_, _| ());
    assert_eq!(measured(&settings), shown + 1, "opened again");
}

#[gpui_kit::test]
fn a_delete_updates_the_sizes_settings_shows(cx: &mut gpui_kit::TestAppContext) {
    let accounts = super::app_data(vec![
        super::account("alice", true),
        super::account("bob", false),
    ]);
    let mut settings = open_with(cx, |script| {
        script
            .answer::<calls::LoadData>(accounts.clone())
            .answer::<calls::ClearAccountData>(accounts.clone())
            .answer::<calls::AccountsStorage>(kept(7));
    });
    settings.show(Section::Accounts);
    assert_eq!(account_line(&mut settings).0, "7");
    settings
        .script
        .answer::<calls::AccountsStorage>(kchess_contracts::types::Keyed(Vec::new()));
    let measured = settings.script.count::<calls::AccountsStorage>();
    settings.drawn(|window, cx| {
        kchess_ui_app::accounts::handle(cx).update(cx, |accounts, cx| {
            accounts.clear_data("alice".into(), window, cx)
        });
    });
    settings.drawn(|_, _| ());
    assert!(settings.script.count::<calls::AccountsStorage>() > measured);
    assert_eq!(
        account_line(&mut settings),
        ("0".into(), kchess_ui::widgets::format_bytes(0.))
    );
}
