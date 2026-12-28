use std::cell::Cell;
use std::rc::Rc;
use std::time::Duration;

use gpui_kit::{
    AnyWindowHandle, App, AppContext as _, Context, Entity, FocusHandle, Focusable, IntoElement,
    Render, TestAppContext, Window, div,
};
use kchess_contracts::calls::UntilLichessAnswers;
use kchess_ui_app::scripted::{Hold, Script};

use super::{LONGEST_PAUSE, MOST_IN_A_ROW, Returns, pause_after};
use crate::page::{LoadAgain, Page, PageView};

struct Shown {
    unanswered: bool,
    fails: Rc<Cell<bool>>,
    loads: u32,
    focus: FocusHandle,
}

impl Shown {
    fn load(&mut self, cx: &mut Context<Self>) {
        self.loads += 1;
        self.unanswered = self.fails.get();
        cx.notify();
    }
}

impl Focusable for Shown {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl Render for Shown {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
    }
}

impl PageView for Shown {
    const PAGE: Page = Page::Teams;

    type Action = std::convert::Infallible;

    fn create(_: &mut Window, cx: &mut Context<Self>) -> Self {
        Shown {
            unanswered: false,
            fails: Rc::default(),
            loads: 0,
            focus: cx.focus_handle(),
        }
    }

    fn unanswered(&self, _: &App) -> Vec<LoadAgain<Self>> {
        if self.unanswered {
            vec![|this, _, cx| this.load(cx)]
        } else {
            Vec::new()
        }
    }
}

struct Pages {
    cx: TestAppContext,
    window: AnyWindowHandle,
    script: Script,
    held: Hold,
    pages: [Entity<Shown>; 2],
    returns: Entity<Returns>,
}

impl Pages {
    fn open(cx: &mut TestAppContext) -> Pages {
        let script = cx.update(|cx| {
            gpui_kit::init(cx);
            kchess_ui_app::scripted::start(cx)
        });
        script.answer::<UntilLichessAnswers>(());
        let held = script.hold::<UntilLichessAnswers>();
        let (window, first) =
            kchess_ui_app::tests::open_window(cx, Default::default(), |window, cx| {
                cx.new(|cx| Shown::create(window, cx))
            });
        let (second, returns) = cx
            .update_window(window, |_, window, cx| {
                (
                    cx.new(|cx| Shown::create(window, cx)),
                    Returns::of(Rc::new(first.clone()), window, cx),
                )
            })
            .expect("the window");
        Pages {
            cx: cx.clone(),
            window,
            script,
            held,
            pages: [first, second],
            returns,
        }
    }

    fn load(&mut self, page: usize, fails: bool) {
        let page = self.pages[page].clone();
        self.cx.update(|cx| {
            page.update(cx, |page, cx| {
                page.fails.set(fails);
                page.load(cx);
            })
        });
        self.cx.run_until_parked();
    }

    fn show(&mut self, page: usize) {
        let (page, returns) = (self.pages[page].clone(), self.returns.clone());
        self.cx
            .update_window(self.window, |_, _, cx| {
                returns.update(cx, |returns, cx| returns.follow(Rc::new(page), cx))
            })
            .expect("the window");
        self.cx.run_until_parked();
    }

    fn lichess_answers(&mut self) {
        self.held.release_one(self.held.held() - 1);
        self.cx.run_until_parked();
    }

    fn pass(&mut self, time: Duration) {
        self.cx.executor().advance_clock(time);
        self.cx.run_until_parked();
    }

    fn loads(&mut self, page: usize) -> u32 {
        let page = self.pages[page].clone();
        self.cx.update(|cx| page.read(cx).loads)
    }

    fn asked(&self) -> usize {
        self.script.count::<UntilLichessAnswers>()
    }
}

#[gpui_kit::test]
fn a_page_showing_what_it_loaded_waits_for_nothing(cx: &mut TestAppContext) {
    let mut pages = Pages::open(cx);
    pages.load(0, false);
    pages.pass(Duration::from_secs(600));
    assert_eq!((pages.asked(), pages.loads(0)), (0, 1));
}

#[gpui_kit::test]
fn an_unanswered_page_loads_once_when_lichess_answers(cx: &mut TestAppContext) {
    let mut pages = Pages::open(cx);
    pages.load(0, true);
    pages.pages[0]
        .clone()
        .update(&mut pages.cx, |_, cx| cx.notify());
    pages.cx.run_until_parked();
    assert_eq!(
        (pages.asked(), pages.loads(0)),
        (1, 1),
        "one wait however often it draws"
    );
    pages
        .cx
        .update(|cx| pages.pages[0].read(cx).fails.set(false));
    pages.lichess_answers();
    pages.pass(Duration::from_secs(600));
    assert_eq!((pages.asked(), pages.loads(0)), (1, 2));
}

#[gpui_kit::test]
fn a_hidden_page_is_left_alone(cx: &mut TestAppContext) {
    let mut pages = Pages::open(cx);
    pages.load(0, true);
    pages.show(1);
    assert_eq!(pages.held.waiting(), 0, "the wait ends with the page");
    pages.load(0, true);
    assert_eq!(pages.asked(), 1, "a hidden page's failure asks nothing");
    pages.show(0);
    assert_eq!(pages.held.waiting(), 1, "shown again, it waits again");
}

#[gpui_kit::test]
fn a_player_who_presses_first_ends_the_wait(cx: &mut TestAppContext) {
    let mut pages = Pages::open(cx);
    pages.load(0, true);
    pages.load(0, false);
    assert_eq!(pages.held.waiting(), 0);
    pages.pass(Duration::from_secs(600));
    assert_eq!((pages.asked(), pages.loads(0)), (1, 2));
}

#[gpui_kit::test]
fn a_connection_that_comes_and_goes_is_followed_ever_less_often(cx: &mut TestAppContext) {
    let mut pages = Pages::open(cx);
    pages.load(0, true);
    for _ in 0..600 {
        if pages.held.waiting() > 0 {
            pages.lichess_answers();
        }
        pages.pass(Duration::from_secs(1));
    }
    assert_eq!(
        pages.loads(0),
        1 + MOST_IN_A_ROW,
        "ten minutes of answers that never last"
    );
    pages.pass(Duration::from_secs(3600));
    assert_eq!(pages.held.waiting(), 0, "then it is left to the player");
    pages.load(0, false);
    pages.load(0, true);
    assert_eq!(pages.held.waiting(), 1, "loaded since, it waits again");
}

#[gpui_kit::test]
fn a_page_given_up_waits_again_once_shown_again(cx: &mut TestAppContext) {
    let mut pages = Pages::open(cx);
    pages.load(0, true);
    for _ in 0..MOST_IN_A_ROW {
        pages.pass(LONGEST_PAUSE);
        pages.lichess_answers();
    }
    pages.pass(Duration::from_secs(3600));
    pages.pages[0]
        .clone()
        .update(&mut pages.cx, |_, cx| cx.notify());
    pages.cx.run_until_parked();
    assert_eq!(pages.held.waiting(), 0, "drawing again is not asking again");
    pages.show(1);
    pages.show(0);
    assert_eq!(pages.held.waiting(), 1);
}

#[gpui_kit::test]
fn another_page_does_not_wait_out_the_last_ones_pause(cx: &mut TestAppContext) {
    let mut pages = Pages::open(cx);
    pages.load(0, true);
    pages.lichess_answers();
    assert_eq!(pages.held.waiting(), 0, "the first page pauses");
    pages.load(1, true);
    pages.show(1);
    assert_eq!(pages.held.waiting(), 1);
}

#[test]
fn the_pause_doubles_to_a_minute() {
    let pauses = [0, 1, 2, 3, 4, 5, 6, 90].map(|returns| pause_after(returns).as_secs());
    assert_eq!(pauses, [0, 5, 10, 20, 40, 60, 60, 60]);
}
