mod analysis_board;

pub use analysis_board::RecordingBoard;

use std::cell::Cell;
use std::rc::Rc;
use std::time::{Duration, Instant};

use gpui_kit::test::{TestQueryExt as _, TestWindowExt as _};
use gpui_kit::{
    AnyWindowHandle, App, AppContext as _, Bounds, Context, ElementId, Entity, InputEvent as _,
    IntoElement, Modifiers, MouseButton, MouseDownEvent, MouseUpEvent, Pixels, Point, Render, Size,
    Subscription, Task, Window, WindowBounds, WindowHandle, WindowOptions,
};
use kchess_contracts::calls;
use kchess_contracts::types::{Assistance, ConnectedLichess};
use kchess_ui_app::core::{AppCore, ClientEvent, CoreEvent};
use kchess_ui_nav::page::PageView;

pub fn square_center(board: Bounds<Pixels>, square: &str, white_at_bottom: bool) -> Point<Pixels> {
    let side = board.size.width / 8.;
    let file = f32::from(square.as_bytes()[0] - b'a');
    let rank = f32::from(square.as_bytes()[1] - b'1');
    let (column, row) = if white_at_bottom {
        (file, 7. - rank)
    } else {
        (7. - file, rank)
    };
    board.origin + gpui_kit::point(side * (column + 0.5), side * (row + 0.5))
}

pub struct Started {
    cx: gpui_kit::TestAppContext,
    window: AnyWindowHandle,
    real_core: Option<Box<dyn std::any::Any>>,
    _assistance: Option<(Subscription, Task<()>)>,
}

fn follow_assistance(cx: &mut App) -> (Subscription, Task<()>) {
    let core = cx.global::<AppCore>().clone();
    let reported = Rc::new(Cell::new(false));
    let tell = |assistance: Assistance, cx: &mut App| {
        crate::live_game::handle(cx).update(cx, |live, cx| {
            let pause = match assistance {
                Assistance::Allowed => None,
                Assistance::LiveGame => Some(crate::live_game::Pause::LiveGame),
                Assistance::Unverified => Some(crate::live_game::Pause::Unverified),
                Assistance::Arena => Some(crate::live_game::Pause::Arena),
            };
            live.set(pause, false, cx)
        });
    };
    let resume = core.request(calls::ResumeOnline {});
    let status = core.request(calls::AssistanceStatus {});
    let newer = Rc::clone(&reported);
    let answered = cx.spawn(async move |cx| {
        resume.await.expect("the check for a game in progress");
        let assistance = status.await.expect("the core's engine help");
        cx.update(|cx| {
            if !newer.get() {
                tell(assistance, cx);
            }
        });
    });
    let reports = cx.subscribe(&core.events, move |_, event: &ClientEvent, cx| {
        if let ClientEvent::Event(CoreEvent::Assistance(assistance)) = event {
            reported.set(true);
            tell(*assistance, cx);
        }
    });
    (reports, answered)
}

fn init_app(cx: &mut App) {
    kchess_ui_app::settings::init_for_tests(cx);
    kchess_ui_app::accounts::init(cx);
    crate::live_game::init(cx);
    kchess_ui_data::game_db::init(cx);
    let colors = kchess_ui::theme::colors("kchess", &[], false);
    cx.set_global(kchess_ui::theme::Palette::of(&colors, false));
    crate::voice::init(cx);
}

struct Blank;

impl Render for Blank {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        gpui_kit::div()
    }
}

impl Started {
    pub fn scripted(
        cx: &mut gpui_kit::TestAppContext,
    ) -> (Started, kchess_ui_app::scripted::Script) {
        let script = Started::scripted_core(cx);
        let mut started = Started::open(cx, None);
        started._assistance = Some(cx.update(follow_assistance));
        started.cx.run_until_parked();
        (started, script)
    }

    pub fn scripted_bare(
        cx: &mut gpui_kit::TestAppContext,
    ) -> (Started, kchess_ui_app::scripted::Script) {
        let script = Started::scripted_core(cx);
        let started = Started::open(cx, None);
        started.cx.run_until_parked();
        (started, script)
    }

    fn scripted_core(cx: &mut gpui_kit::TestAppContext) -> kchess_ui_app::scripted::Script {
        cx.update(|cx| {
            gpui_kit::init(cx);
            let script = kchess_ui_app::scripted::start(cx);
            script
                .answer::<calls::ResumeOnline>(None)
                .answer::<calls::AssistanceStatus>(Assistance::Allowed);
            init_app(cx);
            script
        })
    }

    #[cfg(any(test, feature = "real-core"))]
    pub fn new(cx: &mut gpui_kit::TestAppContext) -> Started {
        Started::with_lichess(cx, None)
    }

    #[cfg(any(test, feature = "real-core"))]
    pub fn with_lichess(cx: &mut gpui_kit::TestAppContext, origin: Option<String>) -> Started {
        let mut started = Started::bare(cx, origin);
        started._assistance = Some(cx.update(follow_assistance));
        started
    }

    #[cfg(any(test, feature = "real-core"))]
    pub fn bare(cx: &mut gpui_kit::TestAppContext, origin: Option<String>) -> Started {
        cx.executor().allow_parking();
        let core = cx.update(|cx| {
            gpui_kit::init(cx);
            let core = kchess_ui_app::tests::start_core_delivering(cx, origin);
            init_app(cx);
            core
        });
        Started::open(cx, Some(Box::new(core)))
    }

    fn open(cx: &mut gpui_kit::TestAppContext, core: Option<Box<dyn std::any::Any>>) -> Started {
        let window =
            kchess_ui_app::tests::open_window(cx, Default::default(), |_, cx| cx.new(|_| Blank)).0;
        Started {
            cx: cx.clone(),
            window,
            real_core: core,
            _assistance: None,
        }
    }

    pub fn open_window<V: Render>(
        &mut self,
        options: WindowOptions,
        build: impl FnOnce(&mut Window, &mut App) -> Entity<V> + 'static,
    ) -> (gpui_kit::AnyWindowHandle, Entity<V>) {
        kchess_ui_app::tests::open_window(&mut self.cx, options, build)
    }

    pub fn with_window<R>(&mut self, work: impl FnOnce(&mut Window, &mut App) -> R) -> R {
        self.cx
            .update_window(self.window, |_, window, cx| work(window, cx))
            .expect("the window")
    }

    pub fn draw<V: Render, R>(
        &mut self,
        view: &gpui_kit::Entity<V>,
        read: impl FnOnce(&mut Window) -> R,
    ) -> R {
        let shown = view.clone();
        let window = self.open_window(Default::default(), move |_, _| shown).0;
        self.cx
            .update_window(window, |_, window, cx| {
                window.draw(cx).clear(cx);
                read(window)
            })
            .expect("the window")
    }

    pub fn with_account(&mut self, username: &str, connected: bool) {
        self.wait_for("the accounts read", |_, cx| {
            kchess_ui_app::accounts::handle(cx).read(cx).data.is_some()
        });
        let account = kchess_ui_app::fixtures::account(username, connected);
        let data = kchess_ui_app::fixtures::app_data(vec![account]);
        self.with_window(|_, cx| kchess_ui_app::fixtures::hold_accounts(data, cx));
    }

    pub fn wait_for(&mut self, what: &str, ready: impl FnMut(&mut Window, &mut App) -> bool) {
        self.wait_within(Duration::from_secs(30), what, ready);
    }

    pub fn wait_within(
        &mut self,
        limit: Duration,
        what: &str,
        mut ready: impl FnMut(&mut Window, &mut App) -> bool,
    ) {
        const POLL: Duration = Duration::from_millis(5);
        let started = Instant::now();
        while !self.with_window(&mut ready) {
            assert!(
                started.elapsed() < limit,
                "timed out after {limit:?} waiting for {what}"
            );
            if self.answers_in_real_time() {
                std::thread::sleep(POLL);
            }
            self.cx.executor().advance_clock(POLL);
            self.cx.run_until_parked();
        }
    }

    fn answers_in_real_time(&self) -> bool {
        self.real_core.is_some()
    }

    pub fn wait_for_engine_help(&mut self) {
        self.wait_within(
            Duration::from_secs(10),
            "the startup check to end",
            |_, cx| crate::live_game::handle(cx).read(cx).assistance_allowed(),
        );
    }

    pub fn cx(&mut self) -> &mut gpui_kit::TestAppContext {
        &mut self.cx
    }
}

pub struct PageWindow<V: 'static> {
    pub app: Started,
    pub script: kchess_ui_app::scripted::Script,
    pub window: WindowHandle<gpui_kit::base::Root>,
    pub page: Entity<V>,
    pub shell: Rc<kchess_ui_nav::testing::OnlyPage>,
    next_frame: bool,
    returns: Option<Box<dyn std::any::Any>>,
}

fn page_window<V: Render>(
    app: &mut Started,
    size: Option<Size<Pixels>>,
    make: impl FnOnce(&mut Window, &mut Context<V>) -> V + 'static,
) -> (WindowHandle<gpui_kit::base::Root>, Entity<V>) {
    let options = app.with_window(|_, cx| WindowOptions {
        window_bounds: size
            .map(|size| WindowBounds::Windowed(gpui_kit::Bounds::centered(None, size, cx))),
        ..Default::default()
    });
    let (window, page) = app.open_window(options, |window, cx| cx.new(|cx| make(window, cx)));
    let window = window
        .downcast::<gpui_kit::base::Root>()
        .expect("the window's root");
    (window, page)
}

impl<V: PageView> PageWindow<V> {
    pub fn step_back(&mut self) {
        self.on_page(|page, window, cx| page.step(-1, window, cx));
    }

    pub fn open(
        mut app: Started,
        script: kchess_ui_app::scripted::Script,
        size: Size<Pixels>,
        make: impl FnOnce(&mut Window, &mut Context<V>) -> V + 'static,
    ) -> PageWindow<V> {
        let (window, page) = page_window(&mut app, Some(size), make);
        let mut opened = PageWindow {
            app,
            script,
            window,
            page: page.clone(),
            shell: Rc::new(kchess_ui_nav::testing::OnlyPage::of(page)),
            next_frame: false,
            returns: None,
        };
        opened.set_shell();
        opened
    }

    pub fn reopen(
        &mut self,
        size: Option<Size<Pixels>>,
        make: impl FnOnce(&mut Window, &mut Context<V>) -> V + 'static,
    ) {
        let (window, page) = page_window(&mut self.app, size, make);
        self.window = window;
        self.page = page.clone();
        self.shell = Rc::new(kchess_ui_nav::testing::OnlyPage::of(page));
        self.set_shell();
    }

    fn set_shell(&mut self) {
        let shell = self.shell.clone();
        self.app
            .with_window(|_, cx| cx.set_global(kchess_ui_nav::shell::Navigator(shell)));
    }

    pub fn waits_for_lichess(&mut self) -> bool {
        self.script.answer::<calls::UntilLichessAnswers>(());
        let held = self.script.hold::<calls::UntilLichessAnswers>();
        let page = self.page.clone();
        self.returns = Some(self.in_window(|window, cx| {
            kchess_ui_nav::testing::load_again_when_lichess_answers(page, window, cx)
        }));
        self.settle();
        let waits = held.waiting() > 0;
        self.returns = None;
        self.settle();
        waits
    }

    pub fn when_lichess_answers_again(
        &mut self,
        answers: impl FnOnce(&kchess_ui_app::scripted::Script),
    ) {
        self.script.answer::<calls::UntilLichessAnswers>(());
        let held = self.script.hold::<calls::UntilLichessAnswers>();
        let page = self.page.clone();
        self.returns = Some(self.in_window(|window, cx| {
            kchess_ui_nav::testing::load_again_when_lichess_answers(page, window, cx)
        }));
        self.settle();
        assert_eq!(held.waiting(), 1, "the page waits for Lichess to answer");
        answers(&self.script);
        held.release_one(0);
        self.settle();
        assert_eq!(held.waiting(), 0, "nothing is left to load again");
    }

    pub fn show(&mut self) {
        let page = self.page.clone();
        self.in_window(move |window, cx| V::shown(&page, false, window, cx));
    }
}

impl<V: 'static> PageWindow<V> {
    pub fn with_next_frame(mut self) -> PageWindow<V> {
        self.next_frame = true;
        self
    }

    pub fn settle(&mut self) {
        self.app.cx().run_until_parked();
    }

    pub fn wait(&mut self, time: Duration) {
        self.app.cx().executor().advance_clock(time);
        self.settle();
    }

    pub fn drawn<R>(&mut self, read: impl FnOnce(&mut Window, &mut App) -> R) -> R {
        self.settle();
        let next_frame = self.next_frame;
        self.app
            .cx()
            .update_window(self.window.into(), |_, window, cx| {
                if next_frame {
                    window.simulate_next_frame(cx);
                }
                window.render_frame(cx);
                read(window, cx)
            })
            .expect("the window")
    }

    pub fn in_window<R>(&mut self, work: impl FnOnce(&mut Window, &mut App) -> R) -> R {
        let result = self
            .app
            .cx()
            .update_window(self.window.into(), |_, window, cx| work(window, cx))
            .expect("the window");
        self.settle();
        result
    }

    pub fn update<R>(&mut self, work: impl FnOnce(&mut V, &mut Window, &mut Context<V>) -> R) -> R {
        let page = self.page.clone();
        self.app
            .cx()
            .update_window(self.window.into(), |_, window, cx| {
                page.update(cx, |page, cx| work(page, window, cx))
            })
            .expect("the window")
    }

    pub fn on_page<R>(
        &mut self,
        work: impl FnOnce(&mut V, &mut Window, &mut Context<V>) -> R,
    ) -> R {
        let result = self.update(work);
        self.settle();
        result
    }

    pub fn read<R>(&mut self, read: impl FnOnce(&V) -> R) -> R {
        self.read_with(|page, _| read(page))
    }

    pub fn read_with<R>(&mut self, read: impl FnOnce(&V, &App) -> R) -> R {
        let page = self.page.clone();
        self.app.cx().update(|cx| read(page.read(cx), cx))
    }

    pub fn shows(&mut self, id: impl Into<ElementId>) -> bool {
        let id = id.into();
        self.drawn(|window, _| window.try_find(id).is_some())
    }

    pub fn visible(&mut self, id: impl Into<ElementId>) -> bool {
        let id = id.into();
        self.drawn(|window, _| window.try_find(id).is_some_and(|element| element.visible()))
    }

    pub fn shows_label(&mut self, label: &str) -> bool {
        self.drawn(|window, _| window.try_find_by_label(label).is_some())
    }

    pub fn label(&mut self, id: impl Into<ElementId>) -> Option<String> {
        let id = id.into();
        self.drawn(|window, _| {
            window
                .try_find(id)
                .and_then(|element| element.label().map(str::to_string))
        })
    }

    pub fn selected(&mut self, id: impl Into<ElementId>) -> Option<bool> {
        let id = id.into();
        self.drawn(|window, _| window.try_find(id).and_then(|element| element.selected()))
    }

    pub fn checked(&mut self, id: impl Into<ElementId>) -> Option<bool> {
        let id = id.into();
        self.drawn(|window, _| window.try_find(id).and_then(|element| element.checked()))
    }

    pub fn disabled(&mut self, id: impl Into<ElementId>) -> Option<bool> {
        let id = id.into();
        self.drawn(|window, _| window.find(id).disabled())
    }

    pub fn enabled(&mut self, id: impl Into<ElementId>) -> bool {
        self.disabled(id) != Some(true)
    }

    pub fn click(&mut self, id: impl Into<ElementId>) {
        let id = id.into();
        self.drawn(|window, cx| window.click(id, cx));
        self.settle();
    }

    pub fn sign_in_again(&mut self, button: impl Into<ElementId>) {
        let (data, username) = self.read_with(|_, cx| {
            let accounts = kchess_ui_app::accounts::handle(cx).read(cx);
            (accounts.data.clone(), accounts.active(cx))
        });
        self.script
            .answer::<calls::ConnectLichess>(ConnectedLichess {
                data: data.expect("the accounts"),
                username: username.expect("an account"),
            });
        self.click(button);
        self.settle();
    }

    pub fn click_label(&mut self, label: &str) {
        let at = self.drawn(|window, _| {
            window
                .try_find_by_label(label)
                .unwrap_or_else(|| panic!("an element named {label:?}"))
                .bounds()
                .center()
        });
        self.press_at(at);
    }

    pub fn press_at(&mut self, at: Point<Pixels>) {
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
        self.settle();
    }

    pub fn press(&mut self, key: &str) {
        self.drawn(|window, cx| window.press(key, cx));
        self.settle();
    }

    pub fn type_text(&mut self, text: &str) {
        self.drawn(|window, cx| window.input(text, cx));
        self.settle();
    }

    pub(crate) fn square(&mut self, square: &str, white_at_bottom: bool) -> Point<Pixels> {
        let board = self.drawn(|window, _| window.find("chess-board").bounds());
        square_center(board, square, white_at_bottom)
    }

    pub fn click_square(&mut self, square: &str, white_at_bottom: bool) {
        let at = self.square(square, white_at_bottom);
        let origin = self.drawn(|window, _| window.find("chess-board").bounds().origin);
        self.drawn(|window, cx| window.click_at("chess-board", at - origin, cx));
        self.settle();
    }

    pub fn drag_square(&mut self, from: &str, to: &str, white_at_bottom: bool) {
        let (from, to) = (
            self.square(from, white_at_bottom),
            self.square(to, white_at_bottom),
        );
        self.drawn(|window, cx| window.drag(from, to, cx));
        self.settle();
    }

    pub fn pause(&mut self, pause: Option<crate::live_game::Pause>) {
        self.app.cx().update(|cx| {
            crate::live_game::handle(cx).update(cx, |live, cx| live.set(pause, false, cx))
        });
        self.settle();
    }

    pub fn opened(&self) -> Vec<String> {
        self.shell.opened.borrow().clone()
    }
}
