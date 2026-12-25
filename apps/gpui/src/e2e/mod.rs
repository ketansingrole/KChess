mod analysis;
mod audit;
mod books;
mod chesscom;
mod database;
mod fake_chesscom;
mod history;
mod launch;
mod live_game;
mod local;
mod memory;
mod openings;
mod palette;
mod perf;
mod practice;
mod puzzles;
mod review;
mod screens;
mod settings;
mod shell;
mod social;
mod studies;

use crate::pages::PageExt as _;
use std::path::{Path, PathBuf};
use std::sync::{Arc, OnceLock};
use std::time::{Duration, Instant};

use gpui_kit::test::{ElementSnapshot, TestQueryExt as _, TestWindowExt as _};
use gpui_kit::{
    AnyWindowHandle, App, AppContext as _, ElementId, InputEvent as _, Modifiers, MouseButton,
    MouseDownEvent, MouseUpEvent, Pixels, Point, TestAppContext, Window,
};
use kchess_standin::lichess as fake_lichess;
use kchess_ui_board::testing::square_center;

const TIMEOUT: Duration = Duration::from_secs(30);

thread_local! {
    static KEPT_APPS: std::cell::RefCell<Vec<TestAppContext>> = const { std::cell::RefCell::new(Vec::new()) };
}

const SIZES: [(f32, f32); 3] = [(640., 620.), (1024., 768.), (1320., 880.)];

fn draw(window: &mut Window, cx: &mut App) {
    crate::slow_calls::drawing(|| {
        window.simulate_next_frame(cx);
        window.draw(cx).clear(cx);
    });
}

pub(crate) fn started(cx: &mut TestAppContext) {
    waiting_for_other_threads_until_started(cx);
}

pub(crate) fn waiting_for_other_threads_until_started(cx: &mut TestAppContext) -> Duration {
    let began = Instant::now();
    let mut waited = Duration::ZERO;
    loop {
        cx.run_until_parked();
        let open =
            cx.update(|cx| cx.has_global::<crate::startup::Started>() && !cx.windows().is_empty());
        if open {
            return waited;
        }
        assert!(
            began.elapsed() < TIMEOUT,
            "the app started from the profile"
        );
        let asleep = Instant::now();
        std::thread::sleep(POLL);
        waited += asleep.elapsed();
    }
}

fn open_profile_once_free(cx: &mut TestAppContext, dir: &Path, owns_app: bool) {
    let started = Instant::now();
    loop {
        match cx.update(|cx| crate::core::start(dir.to_path_buf(), cx)) {
            Ok(()) => return,
            Err(cause)
                if owns_app && cause.contains("already running") && started.elapsed() < TIMEOUT =>
            {
                std::thread::sleep(POLL * 4)
            }
            Err(cause) => panic!("the core opens the profile: {cause:?}"),
        }
    }
}

fn sidebar_row(found: impl Fn(&crate::pages::Page) -> bool) -> Option<(usize, usize)> {
    crate::shell::nav_groups()
        .iter()
        .enumerate()
        .find_map(|(group, (_, pages))| Some((group, pages.iter().position(&found)?)))
}

const POLL: Duration = Duration::from_millis(5);

const ROOMY: u64 = 1024 * 1024 * 1024 * 1024;

pub(crate) struct Harness {
    pub cx: TestAppContext,
    pub window: AnyWindowHandle,
    profile: Option<tempfile::TempDir>,
    owns_app: bool,
    quit: bool,
}

impl Harness {
    pub(crate) fn start(cx: &mut TestAppContext) -> Harness {
        Self::start_with(cx, |_| {})
    }

    pub(crate) fn start_with(cx: &mut TestAppContext, prepare: impl FnOnce(&Path)) -> Harness {
        let profile = tempfile::tempdir().expect("a temporary profile");
        prepare(profile.path());
        Self::boot(cx.clone(), profile, stand_in(), false)
    }

    pub(crate) fn signed_in(
        cx: &mut TestAppContext,
        game: bool,
    ) -> (Harness, fake_lichess::Handle) {
        let mut app = Self::start(cx);
        let session = app.connect("Tester", game);
        (app.synced(), session)
    }

    pub(crate) fn connect(&mut self, username: &str, game: bool) -> fake_lichess::Handle {
        self.connect_with(username, game, |_| {})
    }

    pub(crate) fn connect_with(
        &mut self,
        username: &str,
        game: bool,
        prepare: impl FnOnce(&mut fake_lichess::Session),
    ) -> fake_lichess::Handle {
        let (code, session) = self.lichess().session(username, game);
        prepare(&mut session.lock());
        let opened = self
            .profile
            .as_ref()
            .expect("the profile")
            .path()
            .join("opened-urls.txt");
        let _ = std::fs::remove_file(&opened);
        self.wait_for("the accounts to be free for a sign-in", |_, cx| {
            !crate::accounts::handle(cx).read(cx).working()
        });
        self.cx
            .update_window(self.window, |_, window, cx| {
                crate::accounts::handle(cx).update(cx, |accounts, cx| accounts.connect(window, cx))
            })
            .expect("the main window is open");
        std::thread::spawn(move || {
            let started = Instant::now();
            while started.elapsed() < TIMEOUT {
                let url = std::fs::read_to_string(&opened).ok().and_then(|text| {
                    let line = text.lines().find(|line| line.contains("/oauth"))?;
                    Some(line.to_string())
                });
                if let Some(url) = url {
                    fake_lichess::return_from_login(&url, &code);
                    return;
                }
                std::thread::sleep(POLL);
            }
        });
        self.wait_for("the account to connect", |_, cx| {
            crate::accounts::handle(cx).read(cx).active(cx).as_deref() == Some(username)
        });
        session
    }

    fn synced(mut self) -> Self {
        self.wait_for("the sign-in's sync to end", |_, cx| {
            !crate::accounts::handle(cx).read(cx).working()
        });
        self
    }

    pub(crate) fn restart(mut self) -> Harness {
        let profile = self.profile.take().expect("the profile");
        let lichess = self.lichess();
        let cx = self.cx.new_app();
        drop(self);
        Self::boot(cx, profile, lichess, true)
    }

    pub(crate) fn lichess(&self) -> Arc<fake_lichess::Lichess> {
        self.cx.read(stand_in_of)
    }

    pub(crate) fn restart_while_quitting(
        mut self,
        meanwhile: impl FnOnce(&mut Harness),
    ) -> Harness {
        let quit = self.cx.update(crate::quit::quit);
        meanwhile(&mut self);
        self.cx.foreground_executor().block_test(quit);
        self.quit = true;
        self.restart()
    }

    fn boot(
        mut cx: TestAppContext,
        profile: tempfile::TempDir,
        lichess: Arc<fake_lichess::Lichess>,
        owns_app: bool,
    ) -> Harness {
        crate::profile::TEST_DATA_DIR.set(Some(profile.path().to_path_buf()));
        cx.executor().allow_parking();
        let dir = profile.path().to_path_buf();
        cx.update(|cx| {
            use_layout(cx, lichess);
            crate::startup::init(cx);
            cx.set_reduce_motion(true);
            cx.set_global(kchess_ui_data::room::PinnedFreeSpace(ROOMY));
        });
        open_profile_once_free(&mut cx, &dir, owns_app);
        cx.update(crate::startup::start);
        self::started(&mut cx);
        let window = cx
            .update(|cx| cx.windows().first().copied())
            .expect("the main window opened");
        cx.update_window(window, |_, window, _| window.activate_window())
            .expect("the main window is open");
        let mut harness = Harness {
            cx,
            window,
            profile: Some(profile),
            owns_app,
            quit: false,
        };
        harness.find("settings");
        harness
    }

    fn tick(&mut self) {
        std::thread::sleep(POLL);
        self.cx.executor().advance_clock(POLL);
        self.cx.run_until_parked();
    }

    fn settle_tick(&mut self) -> usize {
        let waiting = self
            .cx
            .read(|cx| cx.global::<crate::core::AppCore>().bridge.waiting());
        if waiting > 0 {
            std::thread::sleep(POLL);
        }
        self.cx.executor().advance_clock(POLL);
        self.cx.run_until_parked();
        waiting
    }

    pub(crate) fn core_game_at(&mut self, revision: u64, moves: &[&str]) {
        let facts = kchess_contracts::types::GameFacts {
            phase: kchess_domain::online_game::model::GamePhase::Playing,
            checking: false,
            id: "AbCd1234".into(),
            account: "Alice".into(),
            moves: moves.iter().map(|uci| (*uci).to_string()).collect(),
            ..kchess_contracts::types::GameFacts::starting()
        };
        self.with_window(|_, cx| {
            let events = cx.global::<kchess_ui_app::core::AppCore>().events.clone();
            events.update(cx, |_, cx| {
                cx.emit(kchess_ui_app::core::ClientEvent::Event(
                    kchess_contracts::events::CoreEvent::OnlineGameRevised(Box::new(
                        kchess_contracts::types::Revised {
                            revision,
                            value: facts,
                        },
                    )),
                ))
            });
        });
        self.cx.run_until_parked();
    }

    pub(crate) fn settle(&mut self) {
        let layout = |app: &mut Harness| {
            app.with_window(|window, _| {
                window
                    .elements()
                    .iter()
                    .map(ElementSnapshot::bounds)
                    .collect::<Vec<_>>()
            })
        };
        for _ in 0..20 {
            self.settle_tick();
        }
        let started = Instant::now();
        let mut last = layout(self);
        let mut still = 0;
        while still < 10 && started.elapsed() < TIMEOUT {
            let waiting = self.settle_tick();
            let now = layout(self);
            still = if now == last && waiting == 0 {
                still + 1
            } else {
                0
            };
            last = now;
        }
    }

    pub(crate) fn with_window<R>(&mut self, f: impl FnOnce(&mut Window, &mut App) -> R) -> R {
        self.cx.run_until_parked();
        self.cx
            .update_window(self.window, |_, window, cx| {
                draw(window, cx);
                f(window, cx)
            })
            .expect("the main window is open")
    }

    pub(crate) fn wait_for(
        &mut self,
        what: &str,
        ready: impl FnMut(&mut Window, &mut App) -> bool,
    ) {
        self.wait(what, ready, |_, _| String::new());
    }

    fn wait(
        &mut self,
        what: &str,
        mut ready: impl FnMut(&mut Window, &mut App) -> bool,
        mut explain: impl FnMut(&mut Window, &mut App) -> String,
    ) {
        let started = Instant::now();
        loop {
            if self.with_window(&mut ready) {
                return;
            }
            if started.elapsed() > TIMEOUT {
                let state = self.with_window(&mut explain);
                let state = if state.is_empty() {
                    state
                } else {
                    format!(" ({state})")
                };
                let paths = self.paths();
                panic!(
                    "timed out after {TIMEOUT:?} waiting for {what}{state}. Registered: {paths}"
                );
            }
            self.tick();
        }
    }

    pub(crate) fn wait_for_save_dialog(&mut self) {
        self.wait_for_prompt("save dialog", |cx| cx.did_prompt_for_new_path());
    }

    pub(crate) fn wait_for_open_dialog(&mut self) {
        self.wait_for_prompt("open dialog", |cx| cx.did_prompt_for_paths());
    }

    fn wait_for_prompt(&mut self, what: &str, asked: impl Fn(&mut TestAppContext) -> bool) {
        let started = Instant::now();
        while !asked(&mut self.cx) {
            assert!(started.elapsed() < TIMEOUT, "no {what} opened");
            self.tick();
        }
    }

    pub(crate) fn fill_in_dialog(&mut self, label: &str, text: &str) {
        use gpui_kit::test::TestQueryExt as _;
        let mut last = None;
        self.wait_for(&format!("{label:?} to stop moving"), |window, _| {
            let bounds = window.try_find_by_label(label).map(|input| input.bounds());
            let still = bounds.is_some() && bounds == last;
            last = bounds;
            still
        });
        self.click_label(label);
        self.press("secondary-a");
        self.type_text(text);
    }

    pub(crate) fn wait_for_page(&mut self, page: crate::pages::Page) {
        self.wait_for(&format!("the {page:?} page"), |_, cx| {
            crate::shell::current_page(cx) == Some(page)
        });
    }

    pub(crate) fn wait_for_label(&mut self, id: impl Into<ElementId>, label: &str) {
        let id = id.into();
        self.wait_for(&format!("{id:?} to read {label:?}"), |window, _| {
            window
                .try_find(id.clone())
                .is_some_and(|element| element.label() == Some(label))
        });
    }

    pub(crate) fn tab_to(&mut self, id: impl Into<ElementId>, most: usize) {
        let id = id.into();
        let reached = (0..most).any(|_| {
            self.press("tab");
            self.with_window(|window, _| {
                window
                    .try_find(id.clone())
                    .and_then(|found| found.focused())
                    == Some(true)
            })
        });
        assert!(reached, "Tab never reached {id:?}");
    }

    pub(crate) fn find(&mut self, id: impl Into<ElementId>) -> ElementSnapshot {
        let id = id.into();
        let mut found = None;
        self.wait_for(&format!("{id:?}"), |window, _| {
            found = window.try_find(id.clone()).filter(ElementSnapshot::visible);
            found.is_some()
        });
        found.expect("found")
    }

    fn settled(&mut self, id: &ElementId) -> ElementSnapshot {
        let mut last = None;
        let mut found = None;
        self.wait_for(
            &format!("{id:?} to stop moving and take clicks"),
            |window, _| {
                found = window.try_find(id.clone()).filter(ElementSnapshot::visible);
                let bounds = found.as_ref().map(ElementSnapshot::bounds);
                let still = bounds.is_some() && bounds == last;
                last = bounds;
                still
                    && found
                        .as_ref()
                        .is_some_and(|found| found.disabled() != Some(true))
            },
        );
        found.expect("found")
    }

    pub(crate) fn enabled(&mut self, id: impl Into<ElementId>) -> bool {
        self.find(id).disabled() != Some(true)
    }

    pub(crate) fn shows(&mut self, id: impl Into<ElementId>) -> bool {
        let id = id.into();
        self.with_window(|window, _| window.try_find(id).is_some_and(|e| e.visible()))
    }

    pub(crate) fn wait_gone(&mut self, id: impl Into<ElementId>) {
        let id = id.into();
        self.wait_for(&format!("{id:?} to go"), |window, _| {
            !window.try_find(id.clone()).is_some_and(|e| e.visible())
        });
    }

    pub(crate) fn click(&mut self, id: impl Into<ElementId>) {
        let id = id.into();
        self.settled(&id);
        self.with_window(|window, cx| window.click(id, cx));
        self.cx.run_until_parked();
    }

    pub(crate) fn open(&mut self, label: &str) {
        self.wait_for("the dialog to close", |window, cx| {
            use gpui_kit::component::WindowExt as _;
            !window.has_active_dialog(cx)
        });
        let (group, row) = sidebar_row(|page| page.info().label.text() == label)
            .unwrap_or_else(|| panic!("no sidebar page {label:?}"));
        self.click(format!("{group}-{row}"));
    }

    pub(crate) fn click_label(&mut self, label: &str) {
        let mut target = None;
        self.wait_for(&format!("an element named {label:?}"), |window, _| {
            target = window
                .try_find_by_label(label)
                .filter(ElementSnapshot::visible);
            target.is_some()
        });
        self.click_point(target.expect("found").bounds().center());
    }

    pub(crate) fn right_click(&mut self, id: impl Into<ElementId>) {
        let center = self.find(id).bounds().center();
        self.press_at(center, MouseButton::Right);
    }

    pub(crate) fn click_point(&mut self, position: Point<Pixels>) {
        self.press_at(position, MouseButton::Left);
    }

    fn press_at(&mut self, position: Point<Pixels>, button: MouseButton) {
        self.with_window(|window, cx| {
            for event in [
                MouseDownEvent {
                    button,
                    position,
                    modifiers: Modifiers::default(),
                    click_count: 1,
                    first_mouse: false,
                }
                .to_platform_input(),
                MouseUpEvent {
                    button,
                    position,
                    modifiers: Modifiers::default(),
                    click_count: 1,
                }
                .to_platform_input(),
            ] {
                window.dispatch_event(event, cx);
                draw(window, cx);
            }
        });
        self.cx.run_until_parked();
    }

    fn square(&mut self, square: &str, white_at_bottom: bool) -> Point<Pixels> {
        let board = self.find("chess-board").bounds();
        square_center(board, square, white_at_bottom)
    }

    pub(crate) fn click_square(&mut self, square: &str, white_at_bottom: bool) {
        let offset =
            self.square(square, white_at_bottom) - self.find("chess-board").bounds().origin;
        self.with_window(|window, cx| window.click_at("chess-board", offset, cx));
        self.cx.run_until_parked();
    }

    pub(crate) fn drag_square(&mut self, from: &str, to: &str, white_at_bottom: bool) {
        let (from, to) = (
            self.square(from, white_at_bottom),
            self.square(to, white_at_bottom),
        );
        self.with_window(|window, cx| window.drag(from, to, cx));
        self.cx.run_until_parked();
    }

    pub(crate) fn wait_for_moves(&mut self, expected: &[&str]) {
        let started = Instant::now();
        loop {
            let shown = self.moves();
            if shown == expected {
                return;
            }
            if started.elapsed() >= TIMEOUT {
                let paths = self.paths();
                panic!("the moves stayed {shown:?}, expected {expected:?}. Registered: {paths}");
            }
            self.tick();
        }
    }

    pub(crate) fn side_to_move(&mut self) -> &'static str {
        let description = self
            .find("chess-board")
            .description()
            .unwrap_or_default()
            .to_string();
        if description.ends_with("Black to move") {
            "Black"
        } else {
            assert!(description.ends_with("White to move"), "{description:?}");
            "White"
        }
    }

    pub(crate) fn moves(&mut self) -> Vec<String> {
        self.with_window(|window, _| {
            (0usize..)
                .map_while(|index| window.try_find(("move", index)))
                .filter_map(|cell| cell.label().map(str::to_string))
                .collect()
        })
    }

    pub(crate) fn press(&mut self, key: &str) {
        self.with_window(|window, cx| window.press(key, cx));
        self.cx.run_until_parked();
    }

    pub(crate) fn square_name(&mut self, square: &str) -> String {
        let square: shakmaty::Square = square.parse().expect("a square");
        self.find(("square", usize::from(square)))
            .label()
            .unwrap_or_default()
            .to_string()
    }

    pub(crate) fn type_text(&mut self, text: &str) {
        self.with_window(|window, cx| window.input(text, cx));
        self.cx.run_until_parked();
    }

    pub(crate) fn paths(&mut self) -> String {
        self.cx
            .update_window(self.window, |_, window, _| {
                gpui_kit::base::test_support::registered_paths(window)
            })
            .unwrap_or_default()
    }

    pub(crate) fn request<C: kchess_contracts::calls::CoreCall + Send + 'static>(
        &mut self,
        call: C,
    ) -> C::Answer
    where
        C::Answer: Send,
    {
        let core = self
            .cx
            .update(|cx| cx.global::<crate::core::AppCore>().bridge.clone());
        core.request_now(call)
            .unwrap_or_else(|cause| panic!("{}: {}", C::METHOD, cause.message))
    }

    pub(crate) fn holds_for_a_while(
        &mut self,
        what: &str,
        mut holds: impl FnMut(&mut Window, &mut App) -> bool,
    ) {
        let mut frames = 0;
        let mut broke = false;
        self.wait_for(what, |window, cx| {
            broke |= !holds(window, cx);
            frames += 1;
            broke || frames > 120
        });
        assert!(
            !broke,
            "{what}: an earlier answer was shown over a later one"
        );
    }

    pub(crate) fn hold_answers<C: kchess_contracts::calls::CoreCall>(
        &mut self,
    ) -> kchess_ui_app::core::HeldAnswers {
        self.cx
            .update(|cx| cx.global::<crate::core::AppCore>().bridge.hold(C::METHOD))
    }

    pub(crate) fn answer_late<C: kchess_contracts::calls::CoreCall>(&mut self, after: Duration) {
        let held = self.hold_answers::<C>();
        self.cx.update(|cx| {
            let later = cx.background_executor().timer(after);
            cx.spawn(async move |_| {
                later.await;
                held.release();
            })
            .detach();
        });
    }

    pub(crate) fn changed_elsewhere(&mut self, areas: &[kchess_contracts::types::ProfileArea]) {
        use crate::core::{AppCore, ClientEvent, CoreEvent};
        let areas = areas.to_vec();
        self.cx.update(|cx| {
            let core = cx.global::<AppCore>().clone();
            let change = kchess_contracts::types::ProfileChange {
                areas,
                origin: core.bridge.connection() + 1,
            };
            core.events.update(cx, |_, cx| {
                cx.emit(ClientEvent::Event(CoreEvent::ProfileChanged(change)))
            });
        });
    }

    pub(crate) fn wait_for_view_preference(&mut self, expected: crate::prefs::ViewPreference) {
        let started = Instant::now();
        loop {
            self.cx.run_until_parked();
            let saved = self.request(kchess_contracts::calls::ViewPreferences {});
            let kept = expected.current(&saved);
            if kept == expected {
                return;
            }
            assert!(
                started.elapsed() < TIMEOUT,
                "{} stayed {kept:?} instead of {expected:?}",
                expected.key()
            );
            self.tick();
        }
    }

    pub(crate) fn wait_for_app(&mut self, what: &str, mut ready: impl FnMut(&mut App) -> bool) {
        let started = Instant::now();
        loop {
            self.cx.run_until_parked();
            if self.cx.update(&mut ready) {
                return;
            }
            assert!(
                started.elapsed() < TIMEOUT,
                "timed out after {TIMEOUT:?} waiting for {what}"
            );
            self.tick();
        }
    }

    pub(crate) fn open_settings(&mut self, label: &str) {
        if !self.shows(SETTINGS_SHOWN) {
            self.click("settings");
        }
        if self.shows("settings-categories") {
            self.click("settings-categories");
        }
        use crate::pages::settings::{Section, SectionExt as _, SectionGroup};
        let section = Section::ALL
            .iter()
            .copied()
            .find(|section| section.label() == label)
            .unwrap_or_else(|| panic!("no Settings category {label:?}"));
        let group = section.group();
        let block = 1 + SectionGroup::ALL
            .iter()
            .position(|shown| *shown == group)
            .expect("its group");
        let row = group
            .sections()
            .position(|shown| shown == section)
            .expect("its row");
        self.click(format!("s{block}-{row}"));
    }
}

pub(crate) fn tab<V, T: crate::pages::PageTab<V>>(
    tabs: &'static str,
    tab: T,
) -> (&'static str, usize) {
    (tabs, tab.index())
}

pub(crate) const SETTINGS_SHOWN: &str = "settings-dialog";

impl Drop for Harness {
    fn drop(&mut self) {
        if !self.quit {
            let quit = self.cx.update(crate::quit::quit);
            self.cx.foreground_executor().block_test(quit);
        }
        if self.owns_app {
            KEPT_APPS.with_borrow_mut(|kept| kept.push(self.cx.clone()));
        }
        crate::profile::TEST_DATA_DIR.set(None);
    }
}

pub(crate) struct StandIn(pub Arc<fake_lichess::Lichess>);

impl gpui_kit::Global for StandIn {}

pub(crate) fn stand_in() -> Arc<fake_lichess::Lichess> {
    let scopes = kchess_core_lichess::lichess::oauth::every_scope();
    Arc::new(fake_lichess::Lichess::start(&scopes).expect("a port for the stand-in Lichess"))
}

pub(crate) fn stand_in_of(cx: &App) -> Arc<fake_lichess::Lichess> {
    Arc::clone(&cx.global::<StandIn>().0)
}

pub(crate) fn use_layout(cx: &mut App, lichess: Arc<fake_lichess::Lichess>) {
    let base = kchess_host::env::var("KCHESS_E2E_LICHESS").unwrap_or_else(|| lichess.base().into());
    cx.set_global(crate::core::AppLayout(Arc::new(layout(&base))));
    cx.set_global(StandIn(lichess));
    kchess_ui::text::fix_system_language(kchess_ui::text::Language::English);
}

fn layout(lichess: &str) -> kchess_client::Layout {
    let engine = engine();
    kchess_client::Layout::current()
        .with("KCHESS_CORE_MODE", "embedded")
        .with("KCHESS_ENGINE_PATH", engine)
        .with("KCHESS_VARIANT_ENGINE_PATH", engine)
        .with("KCHESS_STORE_DEBUG", "1")
        .with("KCHESS_TEST_LICHESS_BASE", lichess)
        .with("KCHESS_TEST_CHESSCOM_BASE", fake_chesscom::base())
        .with("KCHESS_TEST_VOICE_ARCHIVE", "/nonexistent/voice-model.zip")
        .with("KCHESS_TEST_VOICE_NAME", "no-model")
        .with("KCHESS_TEST_VOICE_SHA256", "0")
        .without("KCHESS_UPDATE_FEED")
}

fn engine() -> &'static Path {
    static ENGINE: OnceLock<PathBuf> = OnceLock::new();
    ENGINE.get_or_init(copy_engine)
}

fn copy_engine() -> PathBuf {
    let fake = kchess_testkit::build::workspace_binary("kchess-core", "kchess-fake-uci")
        .expect("the scripted engine builds");
    let copy = fake
        .path()
        .with_file_name(format!("engine-search{}", std::env::consts::EXE_SUFFIX));
    fake.copy_to(&copy).expect("copy the scripted engine");
    copy
}
