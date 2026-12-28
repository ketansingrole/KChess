use std::cell::RefCell;

use gpui_kit::{AnyView, App, Entity, Window};

use crate::page::{Page, PageView};
use crate::sections::Section;
use crate::shell::Shell;
use crate::swipe::Direction;

pub fn load_again_when_lichess_answers<V: PageView>(
    page: Entity<V>,
    window: &mut Window,
    cx: &mut App,
) -> Box<dyn std::any::Any> {
    Box::new(crate::returns::Returns::of(
        std::rc::Rc::new(page),
        window,
        cx,
    ))
}

pub struct OnlyPage {
    page: Page,
    view: AnyView,
    follow: fn(AnyView, crate::link::Link, &mut Window, &mut App),
    pub opened: RefCell<Vec<String>>,
}

impl OnlyPage {
    pub fn of<V: PageView>(view: Entity<V>) -> OnlyPage {
        OnlyPage {
            page: V::PAGE,
            view: view.into(),
            follow: crate::page::follow_on::<V>,
            opened: RefCell::default(),
        }
    }
}

impl Shell for OnlyPage {
    fn open(&self, page: Page, _: &mut Window, _: &mut App) {
        self.opened.borrow_mut().push(format!("{page:?}"));
    }

    fn current(&self, _: &App) -> Option<Page> {
        Some(self.page)
    }

    fn view(&self, page: Page, _: &App) -> Option<AnyView> {
        (page == self.page).then(|| self.view.clone())
    }

    fn made(&self, page: Page, _: &mut Window, cx: &mut App) -> Option<AnyView> {
        self.view(page, cx)
    }

    fn go(&self, _: Direction, _: &mut Window, _: &mut App) {}

    fn follow(&self, link: crate::link::Link, window: &mut Window, cx: &mut App) {
        let page = link.page();
        self.opened.borrow_mut().push(format!("{page:?}:{link:?}"));
        if page == self.page {
            (self.follow)(self.view.clone(), link, window, cx);
        }
    }

    fn choose_section(&self, section: Section, _: Option<&'static str>, _: &mut App) {
        self.opened
            .borrow_mut()
            .push(format!("Settings:{section:?}"));
    }
}
