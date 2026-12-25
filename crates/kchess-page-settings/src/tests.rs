mod engine;
mod voice;
use super::appearance::theme_list;
use kchess_contracts::types::AppTheme;
use kchess_contracts::types::Appearance;
use kchess_contracts::types::DatabaseInfo;
use kchess_contracts::types::DatabaseSource;
use kchess_contracts::types::ProfileArea;
use kchess_contracts::types::PromotionMode;
use kchess_contracts::types::VoiceAttempt;
use kchess_contracts::types::VoiceOutcome;
use kchess_contracts::types::VoiceSource;
use kchess_contracts::types::VoiceWord;
use kchess_contracts::types::{VoiceAttemptInput, VoiceAttemptInputFields};
use serde_json::json;
use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::AtomicBool;
use std::sync::atomic::{AtomicUsize, Ordering};

use gpui_kit::test::{TestQueryExt as _, TestWindowExt as _};
use gpui_kit::{
    AppContext as _, ElementId, Entity, InputEvent as _, Modifiers, MouseButton, MouseDownEvent,
    MouseUpEvent, WindowHandle,
};
use kchess_contracts::calls;
use kchess_contracts::types::{EngineManaged, EngineStatus, LichessServer, TablebaseStatus};
use kchess_ui_app::scripted::Script;
use kchess_ui_board::testing::Started;
use kchess_ui_nav::testing::OnlyPage;

use super::{Section, SettingsPage};

mod accounts;
mod choices;
mod files;
mod storage;

const ROOM_FOR_ANY_DOWNLOAD: u64 = 500 * 1024 * 1024 * 1024;

const TABLEBASE_BYTES: u64 = 938 * 1024 * 1024;

fn engine_status(bundled: bool) -> EngineStatus {
    EngineStatus {
        ready: true,
        path: String::new(),
        bundled,
        managed: EngineManaged {
            installed: false,
            path: String::new(),
            version: None,
            bytes: 0,
        },
        can_download: false,
        identity: Some("stockfish".into()),
    }
}

fn tablebases(bytes: u64) -> TablebaseStatus {
    TablebaseStatus {
        installed: false,
        files: u32::from(bytes > 0) * 4,
        total_files: 290,
        bytes,
        total_bytes: TABLEBASE_BYTES,
        pieces: 5,
        busy: false,
    }
}

fn human_model(installed: bool) -> kchess_contracts::types::HumanModelStatus {
    kchess_contracts::types::HumanModelStatus {
        installed,
        bytes: 20_968_519,
        busy: false,
    }
}

fn voice_model(installed: bool) -> kchess_contracts::voice::Status {
    kchess_contracts::voice::Status {
        installed,
        bytes: 0,
        busy: false,
        progress: None,
    }
}

fn script_core(script: &Script) {
    script
        .answer::<calls::EngineStatus>(engine_status(true))
        .answer::<calls::FreeSpace>(Some(ROOM_FOR_ANY_DOWNLOAD))
        .answer::<calls::ProfileSize>(1024 * 1024)
        .answer::<calls::LeftoverSize>(0)
        .answer::<calls::TablebaseStatus>(tablebases(0))
        .answer::<calls::HumanModelStatus>(human_model(false))
        .answer::<calls::VoiceModelStatus>(voice_model(false))
        .answer::<calls::VoiceHistory>(Vec::new())
        .answer::<calls::AiStatus>(Default::default())
        .answer::<calls::LichessServer>(LichessServer {
            date: "2026-11-30T16:36:04Z".into(),
            commit: "090c812efcf2f14104c60b7655ce7140c32ede25".into(),
        })
        .answer::<calls::RecordNotification>(Vec::new())
        .answer::<calls::LoadData>(app_data(Vec::new()))
        .answer::<calls::Usage>(Default::default())
        .answer::<calls::AccountsStorage>(Default::default())
        .answer::<calls::ChesscomAccounts>(Vec::new())
        .answer::<calls::LoginChecks>(Vec::new());
}

fn account(username: &str, connected: bool) -> kchess_contracts::types::Account {
    kchess_contracts::types::Account {
        username: username.into(),
        connected,
        last_synced_at: None,
        synced_play_time: None,
        game_alerts: true,
    }
}

fn app_data(accounts: Vec<kchess_contracts::types::Account>) -> kchess_contracts::types::AppData {
    kchess_contracts::types::AppData {
        settings: kchess_contracts::defaults::default_settings().core(),
        accounts,
        game_count: 0,
    }
}

struct Settings {
    app: Started,
    script: Script,
    window: WindowHandle<gpui_kit::base::Root>,
    page: Entity<SettingsPage>,
    _shell: Rc<OnlyPage>,
}

impl Settings {
    fn notifications(&mut self) -> usize {
        self.drawn(|window, cx| {
            use gpui_kit::component::WindowExt as _;
            window.notifications(cx).len()
        })
    }

    fn drawn<R>(&mut self, read: impl FnOnce(&mut gpui_kit::Window, &mut gpui_kit::App) -> R) -> R {
        self.app.cx().run_until_parked();
        self.app
            .cx()
            .update_window(self.window.into(), |_, window, cx| {
                window.simulate_next_frame(cx);
                window.render_frame(cx);
                read(window, cx)
            })
            .expect("the window")
    }

    fn show(&mut self, section: Section) {
        let page = self.page.clone();
        self.app
            .cx()
            .update(|cx| page.update(cx, |page, cx| page.show(section, cx)));
        self.drawn(|_, _| ());
    }

    fn reveal(&mut self, section: Section, title: &'static str) {
        let page = self.page.clone();
        self.app
            .cx()
            .update(|cx| page.update(cx, |page, cx| page.reveal(section, title, cx)));
        self.drawn(|_, _| ());
        self.drawn(|_, _| ());
    }

    fn shows(&mut self, id: impl Into<ElementId>) -> bool {
        let id = id.into();
        self.drawn(|window, _| window.try_find(id).is_some())
    }

    fn enabled(&mut self, id: impl Into<ElementId>) -> bool {
        let id = id.into();
        self.drawn(|window, _| window.find(id).disabled() != Some(true))
    }

    fn label(&mut self, id: impl Into<ElementId>) -> Option<String> {
        let id = id.into();
        self.drawn(|window, _| window.find(id).label().map(str::to_string))
    }

    fn click(&mut self, id: impl Into<ElementId>) {
        let id = id.into();
        self.drawn(|window, cx| window.click(id, cx));
        self.app.cx().run_until_parked();
    }

    fn dialog(&mut self, id: &'static str, label: &str) {
        let id = ElementId::from(id);
        let at = self.drawn(|window, _| {
            window
                .find_all_by_label(label)
                .into_iter()
                .find(|element| element.path().contains(&id))
                .unwrap_or_else(|| panic!("a dialog's {label:?}"))
                .bounds()
                .center()
        });
        self.press_at(at);
    }

    fn confirm(&mut self, label: &str) {
        self.dialog("ok", label);
    }

    fn cancel(&mut self) {
        self.dialog("cancel", "Cancel");
    }

    fn asking(&mut self) -> bool {
        self.drawn(|window, cx| {
            use gpui_kit::component::WindowExt as _;
            window.has_active_dialog(cx)
        })
    }

    fn press_at(&mut self, at: gpui_kit::Point<gpui_kit::Pixels>) {
        self.drawn(|window, cx| {
            let down = MouseDownEvent {
                button: MouseButton::Left,
                position: at,
                modifiers: Modifiers::default(),
                click_count: 1,
                first_mouse: false,
            };
            let up = MouseUpEvent {
                button: MouseButton::Left,
                position: at,
                modifiers: Modifiers::default(),
                click_count: 1,
            };
            window.dispatch_event(down.to_platform_input(), cx);
            window.dispatch_event(up.to_platform_input(), cx);
        });
        self.app.cx().run_until_parked();
    }

    fn checked(&mut self, id: impl Into<ElementId>) -> Option<bool> {
        let id = id.into();
        self.drawn(|window, _| window.find(id).checked())
    }

    fn selected(&mut self, id: impl Into<ElementId>) -> Option<bool> {
        let id = id.into();
        self.drawn(|window, _| window.find(id).selected())
    }

    fn click_label(&mut self, label: &str) {
        let at = self.drawn(|window, _| {
            window
                .try_find_by_label(label)
                .unwrap_or_else(|| panic!("an element named {label:?}"))
                .bounds()
                .center()
        });
        self.press_at(at);
    }

    fn core_sends(&mut self, event: kchess_ui_app::core::CoreEvent) {
        self.app.cx().update(|cx| {
            let events = cx.global::<kchess_ui_app::core::AppCore>().events.clone();
            events.update(cx, |_, cx| {
                cx.emit(kchess_ui_app::core::ClientEvent::Event(event))
            });
        });
        self.drawn(|_, _| ());
    }

    fn wait(&mut self, time: std::time::Duration) {
        self.app.cx().executor().advance_clock(time);
        self.drawn(|_, _| ());
    }

    fn change(
        &mut self,
        change: impl FnOnce(&mut kchess_contracts::types::SettingsFields) + 'static,
    ) {
        self.app
            .cx()
            .update(|cx| crate::settings::change(cx, change));
        self.drawn(|_, _| ());
    }

    fn settings(&mut self) -> kchess_contracts::types::SettingsFields {
        self.app.cx().update(|cx| {
            cx.global::<crate::settings::SettingsHandle>()
                .0
                .read(cx)
                .settings
                .clone()
        })
    }

    fn engine_bundled(&mut self) -> Option<bool> {
        let page = self.page.clone();
        self.app
            .cx()
            .update(|cx| page.read(cx).engine.as_ref().map(|status| status.bundled))
    }
}

fn open(cx: &mut gpui_kit::TestAppContext) -> Settings {
    open_with(cx, |_| {})
}

fn open_with(cx: &mut gpui_kit::TestAppContext, change: impl FnOnce(&Script)) -> Settings {
    let (mut app, script) = Started::scripted(cx);
    script_core(&script);
    change(&script);
    let options = app.with_window(|_, cx| {
        start_what_the_page_reads_beside_it(cx);
        reread_what_was_read_before_the_script(cx);
        let bounds = gpui_kit::Bounds::centered(
            None,
            gpui_kit::size(gpui_kit::px(1000.), gpui_kit::px(4000.)),
            cx,
        );
        gpui_kit::WindowOptions {
            window_bounds: Some(gpui_kit::WindowBounds::Windowed(bounds)),
            ..Default::default()
        }
    });
    let (window, page) = app.open_window(options, |window, cx| {
        cx.new(|cx| SettingsPage::new(window, cx))
    });
    let window = window
        .downcast::<gpui_kit::base::Root>()
        .expect("the window's root");
    let shell = Rc::new(OnlyPage::of(page.clone()));
    app.with_window(|_, cx| cx.set_global(kchess_ui_nav::shell::Navigator(shell.clone())));
    app.cx()
        .update_window(window.into(), |_, window, cx| {
            <SettingsPage as kchess_ui_nav::page::PageView>::shown(&page, false, window, cx);
        })
        .expect("the window");
    app.cx().run_until_parked();
    let mut settings = Settings {
        app,
        script,
        window,
        page,
        _shell: shell,
    };
    settings.drawn(|_, _| ());
    settings
}

fn start_what_the_page_reads_beside_it(cx: &mut gpui_kit::App) {
    kchess_ui_app::jobs::init(cx);
    kchess_ui_app::reviews::init(cx);
    kchess_ui_app::lichess_engines::init(cx);
    kchess_ui_board::ai::init(cx);
    kchess_ui_data::puzzle_db::init(cx);
    cx.set_global(kchess_ui_data::room::PinnedFreeSpace(ROOM_FOR_ANY_DOWNLOAD));
}

fn reread_what_was_read_before_the_script(cx: &mut gpui_kit::App) {
    let databases = cx
        .global::<kchess_ui_data::game_db::GameDbHandle>()
        .0
        .clone();
    databases.update(cx, |databases, cx| databases.refresh(cx));
    kchess_ui_app::accounts::handle(cx).update(cx, |accounts, cx| accounts.refresh(cx));
}

#[gpui_kit::test]
fn about_opens_the_privacy_policy_in_kchess(cx: &mut gpui_kit::TestAppContext) {
    static OPENED: AtomicUsize = AtomicUsize::new(0);
    let mut settings = open(cx);
    settings.show(Section::Updates);
    assert!(!settings.shows("about-privacy"));
    settings.app.with_window(|_, cx| {
        cx.set_global(crate::host::Host {
            open_privacy: Some(|_, _| {
                OPENED.fetch_add(1, Ordering::SeqCst);
            }),
            ..Default::default()
        })
    });
    settings.show(Section::Updates);
    let (name, role) = settings.drawn(|window, _| {
        let link = window.find("about-privacy");
        (link.label().map(str::to_string), link.role())
    });
    assert_eq!(name.as_deref(), Some("Privacy"));
    assert_eq!(role, Some(gpui_kit::Role::Link));
    settings.click("about-privacy");
    assert_eq!(OPENED.load(Ordering::SeqCst), 1);
}

#[test]
fn the_theme_list_puts_the_default_first_and_custom_themes_over_presets() {
    let presets = theme_list(&[]);
    assert_eq!(presets[0].id, "kchess");
    let id = presets[1].id.clone();
    let nord: AppTheme = serde_json::from_value(json!({ "id": id, "name": "Mine" })).unwrap();
    let themes = theme_list(&[nord]);
    assert_eq!(themes.len(), presets.len());
    assert_eq!(themes[1].name, "Mine");
    assert_eq!(themes[1].custom, Some(true));
}

#[gpui_kit::test]
fn a_switch_changes_its_setting(cx: &mut gpui_kit::TestAppContext) {
    let mut settings = open(cx);
    settings.show(Section::Sound);
    assert_eq!(settings.checked("sound"), Some(true));
    settings.click("sound");
    assert_eq!(settings.checked("sound"), Some(false));
    assert!(!settings.settings().frontend.sound_enabled);
}

#[gpui_kit::test]
fn a_chosen_board_is_marked_and_set(cx: &mut gpui_kit::TestAppContext) {
    let mut settings = open(cx);
    settings.show(Section::Appearance);
    let now = settings.settings().frontend.board_theme;
    let other = crate::board::looks::boards()
        .iter()
        .map(|board| board.id.clone())
        .find(|id| *id != now)
        .expect("another board");
    let option = format!("board-{other}");
    assert_eq!(settings.selected(option.clone()), Some(false));
    settings.click(option.clone());
    assert_eq!(settings.selected(option), Some(true));
    assert_eq!(settings.settings().frontend.board_theme, other);
}

#[gpui_kit::test]
fn the_theme_choice_is_set(cx: &mut gpui_kit::TestAppContext) {
    let mut settings = open(cx);
    settings.show(Section::Appearance);
    let dark = ("appearance", 2usize);
    assert_eq!(settings.label(dark).as_deref(), Some("Dark"));
    settings.click(dark);
    assert_eq!(settings.selected(dark), Some(true));
    assert_eq!(settings.settings().frontend.appearance, Appearance::Dark);
}

#[gpui_kit::test]
fn a_switch_resets_to_its_default(cx: &mut gpui_kit::TestAppContext) {
    let mut settings = open(cx);
    settings.show(Section::Notifications);
    settings.click("notify-sound");
    assert_eq!(
        settings.label("reset-notifySound").as_deref(),
        Some("Reset System sound to default: Off")
    );
    assert!(!settings.shows("reset-notificationsEnabled"));
    settings.click("reset-notifySound");
    assert_eq!(settings.checked("notify-sound"), Some(false));
    assert!(!settings.settings().frontend.notify_sound);
    assert!(!settings.shows("reset-notifySound"));
}

#[gpui_kit::test]
fn a_row_resets_its_choice_to_the_default(cx: &mut gpui_kit::TestAppContext) {
    let mut settings = open(cx);
    settings.show(Section::Gameplay);
    assert!(
        !settings.shows("reset-promotion"),
        "a new profile is at its defaults"
    );
    settings.click(("promotion", 0usize));
    assert_eq!(settings.settings().frontend.promotion, PromotionMode::Ask);
    assert_eq!(
        settings.label("reset-promotion").as_deref(),
        Some("Reset Pawn promotion to default: Queen when premoving")
    );
    assert!(!settings.shows("reset-premove"));
    settings.click("reset-promotion");
    assert_eq!(settings.selected(("promotion", 2usize)), Some(true));
    assert_eq!(
        settings.settings().frontend.promotion,
        PromotionMode::Premove
    );
    assert!(!settings.shows("reset-promotion"));
}

#[gpui_kit::test]
fn ai_settings_offer_a_chatgpt_plan(cx: &mut gpui_kit::TestAppContext) {
    let mut settings = open(cx);
    settings.show(Section::Ai);
    assert_eq!(
        settings.label("ai-connect").as_deref(),
        Some("Continue with ChatGPT")
    );
}

#[gpui_kit::test]
fn updates_links_to_the_website_source_and_issues_and_names_the_lichess_server(
    cx: &mut gpui_kit::TestAppContext,
) {
    let mut settings = open(cx);
    settings.show(Section::Updates);
    for (id, label) in [
        ("about-website", "Website"),
        ("about-source", "Source code"),
        ("about-issues", "Report a problem…"),
    ] {
        let (name, role) = settings.drawn(|window, _| {
            let link = window.find(id);
            (link.label().map(str::to_string), link.role())
        });
        assert_eq!(name.as_deref(), Some(label));
        assert_eq!(role, Some(gpui_kit::Role::Link));
    }
    assert_eq!(
        settings.label("about-lichess-server").as_deref(),
        Some("Lichess server Nov 30, 2026 · 090c812")
    );
    assert_eq!(settings.script.count::<calls::LichessServer>(), 1);
}

#[gpui_kit::test]
fn without_the_apps_updater_updates_shows_about_alone(cx: &mut gpui_kit::TestAppContext) {
    let mut settings = open(cx);
    settings.show(Section::Updates);
    assert!(settings.shows("update-show-notes"));
    for id in [
        "update-auto-check",
        "update-check",
        "update-badge",
        "whats-new-open",
    ] {
        assert!(!settings.shows(id), "{id}");
    }
}

#[gpui_kit::test]
fn the_apps_updater_draws_its_card_and_switches(cx: &mut gpui_kit::TestAppContext) {
    use gpui_kit::ParentElement as _;
    let mut settings = open(cx);
    settings.app.with_window(|_, cx| {
        cx.set_global(crate::host::Host {
            updater: Some(crate::host::Updater {
                card: |about, _, _, _| {
                    gpui_kit::div()
                        .child(
                            gpui_kit::component::button::Button::new("the-apps-card")
                                .label("The app's card"),
                        )
                        .child(about)
                },
                can_check: |_| true,
            }),
            ..Default::default()
        })
    });
    settings.show(Section::Updates);
    assert!(settings.shows("the-apps-card"));
    assert!(settings.shows("about-website"));
    assert!(settings.shows("update-auto-check"));
}

#[gpui_kit::test]
fn the_core_downloads_the_voice_model_from_storage(cx: &mut gpui_kit::TestAppContext) {
    let mut settings = open_with(cx, |script| {
        script.fail::<calls::VoiceModelInstall>("The voice model could not be downloaded.");
    });
    settings.show(Section::Storage);
    assert!(settings.enabled("storage-voice-download"));
    settings.click("storage-voice-download");
    assert!(settings.shows("storage-voice-error"));
    assert!(settings.enabled("storage-voice-download"));
    assert_eq!(settings.script.count::<calls::VoiceModelInstall>(), 1);
}

#[gpui_kit::test]
fn storage_lists_every_download_and_opens_the_databases(cx: &mut gpui_kit::TestAppContext) {
    let mut settings = open(cx);
    settings.show(Section::Storage);
    for row in [
        "storage-databases",
        "storage-puzzles",
        "storage-voice",
        "storage-tablebases",
    ] {
        assert!(settings.shows(row), "{row}");
    }
    let free = settings.label("storage-free").unwrap_or_default();
    assert_eq!(free, "500 GB free on this disk");
    settings.click("storage-databases-open");
    assert_eq!(settings._shell.opened.borrow().as_slice(), ["Database"]);

    let mut settings = open_with(&mut settings.app.cx().clone(), |script| {
        script.answer::<calls::GameDbStatus>(kchess_contracts::types::GameDbStatus {
            databases: vec![DatabaseInfo {
                id: "own".into(),
                name: "Your games".into(),
                source: DatabaseSource::Own,
                games: 12,
                bytes: 2 * 1024 * 1024,
                updated_at: 0,
                index_depth: 0,
                attribution: None,
                player: None,
                lichess_rating: None,
            }],
            busy: false,
        });
    });
    settings.show(Section::Storage);
    let row = settings.label("storage-databases").unwrap_or_default();
    assert!(row.contains("1 database · 2.0 MB"), "{row}");
    settings.click("storage-databases-manage");
    assert_eq!(
        settings._shell.opened.borrow().as_slice(),
        ["Database:ManageDatabases"]
    );
}

#[gpui_kit::test]
fn an_earlier_size_read_does_not_bring_cleaned_up_files_back(cx: &mut gpui_kit::TestAppContext) {
    let removed = Arc::new(AtomicBool::new(false));
    let mut settings = open_with(cx, |script| {
        let left = removed.clone();
        let remove = removed.clone();
        script
            .on::<calls::LeftoverSize>(move |_| {
                Ok(if left.load(Ordering::SeqCst) {
                    0
                } else {
                    3 << 20
                })
            })
            .on::<calls::RemoveLeftovers>(move |_| {
                remove.store(true, Ordering::SeqCst);
                Ok(())
            });
    });
    settings.show(Section::Storage);
    assert!(settings.shows("storage-leftovers"));
    let held = settings.script.hold::<calls::LeftoverSize>();

    settings.show(Section::Sound);
    settings.show(Section::Storage);
    settings.click("storage-leftovers-remove");
    settings.click_label("Clean up");

    assert!(held.held() >= 2, "the early read and Clean up's");
    held.release_one(held.held() - 1);
    assert!(!settings.shows("storage-leftovers"));
    held.release();
    assert!(!settings.shows("storage-leftovers"));
}

#[gpui_kit::test]
fn storage_resumes_or_deletes_the_endgame_tablebases(cx: &mut gpui_kit::TestAppContext) {
    let deleted = Arc::new(AtomicBool::new(false));
    let mut settings = open_with(cx, |script| {
        let read = deleted.clone();
        let delete = deleted.clone();
        script
            .on::<calls::TablebaseStatus>(move |_| {
                Ok(tablebases(if read.load(Ordering::SeqCst) {
                    0
                } else {
                    13_517
                }))
            })
            .on::<calls::TablebaseDelete>(move |_| {
                delete.store(true, Ordering::SeqCst);
                Ok(tablebases(0))
            });
    });
    settings.show(Section::Storage);
    assert_eq!(
        settings.label("storage-tablebases").as_deref(),
        Some("Endgame tablebases, Up to 5 pieces · 13.2 KB of 938 MB")
    );
    assert_eq!(
        settings.label("storage-tablebases-download").as_deref(),
        Some("Resume")
    );
    settings.click("storage-tablebases-delete");
    settings.click_label("Delete");
    assert!(!settings.shows("storage-tablebases-delete"));
    assert_eq!(
        settings.label("storage-tablebases").as_deref(),
        Some("Endgame tablebases, Up to 5 pieces · 938 MB")
    );
    assert_eq!(
        settings.label("storage-tablebases-download").as_deref(),
        Some("Download")
    );
    assert_eq!(settings.script.count::<calls::TablebaseDelete>(), 1);
}

#[gpui_kit::test]
fn an_earlier_tablebase_read_does_not_bring_deleted_ones_back(cx: &mut gpui_kit::TestAppContext) {
    let deleted = Arc::new(AtomicBool::new(false));
    let mut settings = open_with(cx, |script| {
        let read = deleted.clone();
        let delete = deleted.clone();
        script
            .on::<calls::TablebaseStatus>(move |_| {
                Ok(tablebases(if read.load(Ordering::SeqCst) {
                    0
                } else {
                    TABLEBASE_BYTES
                }))
            })
            .on::<calls::TablebaseDelete>(move |_| {
                delete.store(true, Ordering::SeqCst);
                Ok(tablebases(0))
            });
    });
    settings.show(Section::Storage);
    assert!(settings.shows("storage-tablebases-delete"));
    let held = settings.script.hold::<calls::TablebaseStatus>();
    settings.show(Section::Sound);
    settings.show(Section::Storage);
    settings.click("storage-tablebases-delete");
    settings.click_label("Delete");
    assert!(!settings.shows("storage-tablebases-delete"));
    held.release();
    assert!(!settings.shows("storage-tablebases-delete"));
}

#[gpui_kit::test]
fn voice_practice_in_another_window_shows_in_the_history(cx: &mut gpui_kit::TestAppContext) {
    let logged = Arc::new(AtomicBool::new(false));
    let mut settings = open_with(cx, |script| {
        let logged = logged.clone();
        script.on::<calls::VoiceHistory>(move |_| {
            Ok(if logged.load(Ordering::SeqCst) {
                vec![VoiceAttempt {
                    id: 1,
                    at: 0,
                    input: VoiceAttemptInput::new(VoiceAttemptInputFields {
                        source: VoiceSource::Coordinates,
                        heard: "e four".into(),
                        confidence: 0.9,
                        words: vec![VoiceWord {
                            word: "e".into(),
                            conf: 0.9,
                        }],
                        outcome: VoiceOutcome::Correct,
                        parsed: Some("e4".into()),
                        expected: Some("e4".into()),
                        fen: None,
                        retry_of: None,
                    })
                    .expect("an attempt"),
                }]
            } else {
                Vec::new()
            })
        });
    });
    settings.show(Section::Voice);
    assert!(
        !settings.enabled("voice-history-clear"),
        "nothing logged yet"
    );
    logged.store(true, Ordering::SeqCst);
    let script = settings.script.clone();
    settings
        .app
        .cx()
        .update(|cx| script.changed_elsewhere(cx, vec![ProfileArea::VoiceHistory]));
    assert!(settings.enabled("voice-history-clear"));
}

#[gpui_kit::test]
fn an_engine_changed_in_another_window_is_read_again(cx: &mut gpui_kit::TestAppContext) {
    let reads = Arc::new(AtomicUsize::new(0));
    let mut settings = open_with(cx, |script| {
        let reads = reads.clone();
        script.on::<calls::EngineStatus>(move |_| {
            Ok(engine_status(reads.fetch_add(1, Ordering::SeqCst) == 0))
        });
    });
    settings.show(Section::Engine);
    assert_eq!(settings.engine_bundled(), Some(true));
    let page = settings.page.clone();
    settings
        .app
        .cx()
        .update(|cx| page.update(cx, |page, _| page.engine = None));
    let script = settings.script.clone();
    settings
        .app
        .cx()
        .update(|cx| script.changed_elsewhere(cx, vec![ProfileArea::Engine]));
    settings.drawn(|_, _| ());
    assert_eq!(settings.engine_bundled(), Some(false));
}

#[gpui_kit::test]
fn an_earlier_engine_read_does_not_undo_a_new_engine(cx: &mut gpui_kit::TestAppContext) {
    let reads = Arc::new(AtomicUsize::new(0));
    let mut settings = open_with(cx, |script| {
        let reads = reads.clone();
        script.on::<calls::EngineStatus>(move |_| {
            Ok(engine_status(reads.fetch_add(1, Ordering::SeqCst) == 0))
        });
    });
    let held = settings.script.hold::<calls::EngineStatus>();
    settings.show(Section::Engine);
    let page = settings.page.clone();
    settings.app.with_window(|window, cx| {
        page.update(cx, |page, cx| {
            page.set_engine_path("/engines/stockfish".into(), false, window, cx)
        })
    });
    settings.drawn(|_, _| ());
    assert!(held.held() >= 2, "the section's read and the new engine's");
    assert_eq!(settings.settings().core.engine_path, "/engines/stockfish");
    held.release_one(held.held() - 1);
    settings.drawn(|_, _| ());
    assert_eq!(settings.engine_bundled(), Some(false));
    held.release();
    settings.drawn(|_, _| ());
    assert_eq!(
        settings.engine_bundled(),
        Some(false),
        "the new engine stays"
    );
}

#[gpui_kit::test]
fn try_it_counts_down_then_says_how_the_alert_went(cx: &mut gpui_kit::TestAppContext) {
    let mut settings = open(cx);
    settings.show(Section::Notifications);
    let page = settings.page.clone();
    let note = move |settings: &mut Settings| {
        settings
            .app
            .cx()
            .update(|cx| page.read(cx).test_note.clone())
            .map(|note| note.to_string())
    };
    settings.click("notify-test");
    assert_eq!(
        note(&mut settings).as_deref(),
        Some("Switch to another app now… sending in 5s")
    );
    assert!(!settings.enabled("notify-test"), "counting down");
    settings
        .app
        .cx()
        .executor()
        .advance_clock(std::time::Duration::from_secs(5));
    settings.drawn(|_, _| ());
    assert_eq!(
        note(&mut settings).as_deref(),
        Some("Notifications are turned off")
    );
    assert!(settings.enabled("notify-test"));
    assert_eq!(settings.script.count::<calls::RecordNotification>(), 1);
}

#[gpui_kit::test]
fn the_category_shown_is_kept(cx: &mut gpui_kit::TestAppContext) {
    let mut settings = open(cx);
    settings.show(Section::Sound);
    let kept = settings.app.cx().update(|cx| super::kept_section(cx));
    assert_eq!(kept, Some(Section::Sound));
    settings.show(Section::Appearance);
    let kept = settings.app.cx().update(|cx| super::kept_section(cx));
    assert_eq!(kept, None);
}
