use std::rc::Rc;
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
