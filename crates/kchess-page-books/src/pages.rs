use kchess_ui::direction::LogicalEdges as _;
use kchess_ui::space;
use kchess_ui::text;
use kchess_ui::theme::font;
use kchess_ui::theme::font::TextRole as _;
use std::path::PathBuf;

use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::{Disableable as _, Sizable as _};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use kchess_ui::direction::h_flex;
use kchess_ui::icon;
use kchess_ui_reader::book::{self, Cover, DrawnPage};
use kchess_ui_reader::picture::Area;
use shakmaty::Color;
use shakmaty::variant::VariantPosition;

use crate::board::BoardState;
use crate::prefs::ViewPreference;
use crate::shelf::{Listed, keep_listed, listed};
use crate::theme::{Palette, Tint, radii, tint};
use crate::widgets::KeyboardFocus as _;
use crate::{BooksPage, TOOLBAR, diagram_id};
use kchess_ui::theme::elevation::{Elevate as _, Elevation};

const BOOK_PADDING: Pixels = px(12.);
const DRAWN_BEFORE: usize = 1;
const DRAWN_AFTER: usize = 2;
const KEPT_AROUND: usize = 4;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Then {
    First,
    Last,
}

impl BooksPage {
    pub(super) fn close(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        crate::prefs::set(cx, ViewPreference::BookPath(Some(String::new())));
        self.book = None;
        self.page = 0;
        self.list.reset(0);
        self.release(|_| false, window, cx);
        self.opening = None;
        self.reading = None;
        self.reading_diagram = None;
        self.then = None;
        self.restore = None;
        self.last_chosen = None;
        self.study = None;
        self.unreadable_fen = None;
        self.problem = None;
        let start = BoardState::of(
            &VariantPosition::Chess(shakmaty::Chess::default()),
            Color::White,
            None,
            None,
        );
        self.board
            .update(cx, |board, cx| board.set_state(start, cx));
        self.engine_changed(cx);
        self.cover_books(window, cx);
    }

    pub(crate) fn open(
        &mut self,
        path: PathBuf,
        page: usize,
        diagram: Option<(usize, usize)>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.redo = None;
        let opened = cx.background_spawn({
            let path = path.clone();
            async move { book::open(&path) }
        });
        self.opening = Some(cx.spawn_in(window, async move |this, cx| {
            let opened = opened.await;
            this.update_in(cx, |this, window, cx| {
                this.opening = None;
                match opened {
                    Ok(book) => {
                        let key = path.to_string_lossy().into_owned();
                        crate::prefs::set(cx, ViewPreference::BookPath(Some(key.clone())));
                        let count = book.page_count();
                        let page = if page < count { page } else { 0 };
                        let mut books = listed(cx);
                        let left = books.iter().position(|book| book.path == key);
                        let diagram = left
                            .and_then(|at| books[at].diagram)
                            .or(diagram)
                            .filter(|(page, _)| *page < count);
                        if let Some(at) = left {
                            books.remove(at);
                        }
                        books.insert(
                            0,
                            Listed {
                                path: key.clone(),
                                page,
                                pages: count,
                                opened: kchess_games::now_ms() as f64,
                                diagram,
                            },
                        );
                        keep_listed(cx, books);
                        if !matches!(this.covers.get(&key), Some(Cover::Drawn(_))) {
                            this.covers.remove(&key);
                        }
                        this.covering = None;
                        this.list.reset(count);
                        this.release(|_| false, window, cx);
                        this.book = Some((path, book));
                        this.problem = None;
                        this.last_chosen = None;
                        this.study = None;
                        this.unreadable_fen = None;
                        this.then = None;
                        this.restore = diagram;
                        this.go_to(page, window, cx);
                    }
                    Err(problem) => {
                        crate::log::write(
                            kchess_contracts::Level::Info,
                            "books",
                            &format!("a book was not opened: {problem}"),
                        );
                        this.problem = Some(problem.into());
                        if this.book.is_none() {
                            crate::prefs::set(cx, ViewPreference::BookPath(Some(String::new())));
                            this.forget_cover(&path.to_string_lossy(), window, cx);
                            this.cover_books(window, cx);
                        }
                    }
                }
                cx.notify();
            })
            .ok();
        }));
        cx.notify();
    }

    pub(crate) fn page_count(&self) -> usize {
        self.book.as_ref().map_or(0, |(_, book)| book.page_count())
    }

    pub(crate) fn go_to(&mut self, page: usize, window: &mut Window, cx: &mut Context<Self>) {
        if page >= self.page_count() {
            return;
        }
        self.list.scroll_to(ListOffset {
            item_ix: page,
            offset_in_item: px(0.),
        });
        self.read_on(page, window, cx);
        self.arrived(page, window, cx);
    }

    pub(crate) fn scrolled(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let count = self.page_count();
        if count == 0 {
            return;
        }
        let top = self.list.logical_scroll_top();
        let middle = top.offset_in_item + self.list.viewport_bounds().size.height / 2.;
        let mut page = top.item_ix.min(count - 1);
        if let Some(last_layout) = self.list.bounds_for_item(page)
            && middle > last_layout.size.height
            && page + 1 < count
        {
            page += 1;
        }
        self.read_on(page, window, cx);
    }

    pub(crate) fn read_on(&mut self, page: usize, window: &mut Window, cx: &mut Context<Self>) {
        if page != self.page {
            self.page = page;
            self.left_at(cx, |book| book.page = page);
            cx.notify();
        }
        let last = self.page_count().saturating_sub(1);
        let wanted = page.saturating_sub(DRAWN_BEFORE)..=(page + DRAWN_AFTER).min(last);
        let awaited_by_diagram: Vec<usize> = self
            .then
            .map(|(target, _)| target)
            .into_iter()
            .chain(self.restore.map(|(target, _)| target))
            .collect();
        let kept = page.saturating_sub(KEPT_AROUND)..=page + KEPT_AROUND;
        self.release(
            |at| kept.contains(&at) || awaited_by_diagram.contains(&at),
            window,
            cx,
        );
        for at in std::iter::once(page)
            .chain(awaited_by_diagram)
            .chain(wanted)
        {
            self.draw(at, window, cx);
        }
        self.find_diagrams(window, cx);
    }

    fn release(&mut self, keep: impl Fn(usize) -> bool, window: &mut Window, cx: &mut App) {
        self.drawing.retain(|&at, _| keep(at));
        self.finding.take_if(|(at, _)| !keep(*at));
        let gone: Vec<usize> = self.drawn.keys().copied().filter(|&at| !keep(at)).collect();
        for at in gone {
            if let Some(page) = self.drawn.remove(&at) {
                cx.drop_image(page.image, Some(window));
            }
        }
    }

    fn draw(&mut self, page: usize, window: &mut Window, cx: &mut Context<Self>) {
        if self.drawn.contains_key(&page) || self.drawing.contains_key(&page) {
            return;
        }
        let Some((_, book)) = &self.book else {
            return;
        };
        let book = book.clone();
        let drawn = cx.background_spawn(async move { book::draw_page(&book, page) });
        let task = cx.spawn_in(window, async move |this, cx| {
            let drawn = drawn.await;
            this.update_in(cx, |this, window, cx| {
                this.drawing.remove(&page);
                match drawn {
                    Some(drawn) => {
                        if let Some(old) = this.drawn.insert(page, drawn) {
                            cx.drop_image(old.image, Some(window));
                        }
                    }
                    None => {
                        this.problem = Some(text::books::page_could_not_be_drawn(page + 1).into());
                    }
                }
                this.find_diagrams(window, cx);
                cx.notify();
            })
            .ok();
        });
        self.drawing.insert(page, task);
    }

    fn find_diagrams(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.finding.is_some() || self.drawing.contains_key(&self.page) {
            return;
        }
        let restored = self.restore.map(|(page, _)| page);
        let Some(drawn) = self
            .drawn
            .values()
            .filter(|drawn| drawn.diagrams.is_none())
            .min_by_key(|drawn| {
                (
                    drawn.index != self.page,
                    Some(drawn.index) != restored,
                    drawn.index.abs_diff(self.page),
                    drawn.index < self.page,
                )
            })
            .cloned()
        else {
            return;
        };
        let page = drawn.index;
        let found = cx.background_spawn(async move { book::find_diagrams(&drawn) });
        let task = cx.spawn_in(window, async move |this, cx| {
            let found = found.await;
            this.update_in(cx, |this, window, cx| {
                this.finding = None;
                if let Some(drawn) = this.drawn.get_mut(&page) {
                    drawn.diagrams = Some(found);
                }
                this.arrived(page, window, cx);
                this.find_diagrams(window, cx);
                cx.notify();
            })
            .ok();
        });
        self.finding = Some((page, task));
    }

    pub(crate) fn diagrams(&self, page: usize) -> Option<&[Area]> {
        self.drawn.get(&page)?.diagrams.as_deref()
    }

    fn arrived(&mut self, page: usize, window: &mut Window, cx: &mut Context<Self>) {
        if let Some((at, index)) = self.restore
            && at == page
            && let Some(diagrams) = self.diagrams(page)
        {
            let found = index < diagrams.len();
            self.restore = None;
            if found {
                self.choose(page, index, window, cx);
            }
        }
        let Some((target, then)) = self.then else {
            return;
        };
        let Some(count) = self
            .diagrams(page)
            .filter(|_| target == page)
            .map(<[Area]>::len)
        else {
            return;
        };
        self.then = None;
        if count > 0 {
            let index = match then {
                Then::First => 0,
                Then::Last => count - 1,
            };
            self.reveal(page, index);
            return self.choose(page, index, window, cx);
        }
        let next = match then {
            Then::First => Some(page + 1).filter(|&next| next < self.page_count()),
            Then::Last => page.checked_sub(1),
        };
        if let Some(next) = next {
            self.then = Some((next, then));
            self.go_to(next, window, cx);
        }
    }

    pub(crate) fn reveal(&self, page: usize, index: usize) {
        let Some(drawn) = self.drawn.get(&page) else {
            return;
        };
        let Some(area) = self.diagrams(page).and_then(|diagrams| diagrams.get(index)) else {
            return;
        };
        let viewport = self.list.viewport_bounds();
        let width = viewport.size.width - BOOK_PADDING * 2.;
        if width <= px(0.) {
            return;
        }
        let scale = width / px(drawn.width.max(1) as f32);
        let top = px(area.y as f32) * scale;
        let bottom = px((area.y + area.height) as f32) * scale;
        if let Some(item) = self.list.bounds_for_item(page)
            && item.top() + top >= viewport.top()
            && item.top() + bottom <= viewport.bottom()
        {
            return;
        }
        self.list.scroll_to(ListOffset {
            item_ix: page,
            offset_in_item: (top - BOOK_PADDING * 2.).max(px(0.)),
        });
    }

    pub(crate) fn render_toolbar(&self, palette: &Palette) -> impl IntoElement {
        let title = self
            .book
            .as_ref()
            .and_then(|(path, _)| path.file_stem())
            .map(|name| SharedString::from(name.to_string_lossy().into_owned()));
        h_flex()
            .h(TOOLBAR)
            .flex_none()
            .px(space::M)
            .gap(space::S)
            .border_b_1()
            .border_color(palette.border)
            .children(title.map(|title| {
                div()
                    .min_w_0()
                    .truncate()
                    .text_label()
                    .text_color(palette.highlighted)
                    .child(title)
            }))
    }

    fn render_pager(&self, palette: &Palette, cx: &mut Context<Self>) -> impl IntoElement {
        let count = self.page_count();
        h_flex()
            .absolute()
            .bottom(px(16.))
            .inset_start_0()
            .inset_end_0()
            .justify_center()
            .child(
                h_flex()
                    .id("books-pager")
                    .test_support()
                    .occlude()
                    .gap(space::XS)
                    .p(space::XS)
                    .rounded(radii::BOX)
                    .border_1()
                    .border_color(palette.border)
                    .bg(palette.elevated)
                    .elevate(Elevation::Raised, palette)
                    .child(
                        Button::new("books-previous-page")
                            .small()
                            .size(kchess_ui::widgets::ICON_TARGET)
                            .ghost()
                            .icon(icon("chevron-left"))
                            .accessibility_label(text::PREVIOUS_PAGE)
                            .disabled(self.page == 0)
                            .on_click(cx.listener(|this, _, window, cx| {
                                if let Some(page) = this.page.checked_sub(1) {
                                    this.go_to(page, window, cx);
                                }
                            })),
                    )
                    .child(
                        div()
                            .px(space::XS)
                            .text_size(font::BODY)
                            .text_color(palette.text_muted)
                            .child(text::books::page_of(self.page + 1, count)),
                    )
                    .child(
                        Button::new("books-next-page")
                            .small()
                            .size(kchess_ui::widgets::ICON_TARGET)
                            .ghost()
                            .icon(icon("chevron-right"))
                            .accessibility_label(text::NEXT_PAGE)
                            .disabled(self.page + 1 >= count)
                            .on_click(cx.listener(|this, _, window, cx| {
                                let page = this.page + 1;
                                this.go_to(page, window, cx);
                            })),
                    ),
            )
    }

    pub(crate) fn render_book(&self, palette: &Palette, cx: &mut Context<Self>) -> AnyElement {
        if self.book.is_none() {
            return self.render_shelf(palette, cx);
        }
        let this = cx.entity().downgrade();
        div()
            .id("book-pages")
            .test_support()
            .relative()
            .size_full()
            .bg(palette.bg)
            .child(
                list(self.list.clone(), move |page, _, cx| {
                    this.upgrade().map_or_else(
                        || div().into_any_element(),
                        |view| view.read(cx).render_page(page, this.clone(), cx),
                    )
                })
                .size_full()
                .p(BOOK_PADDING),
            )
            .child(self.render_pager(palette, cx))
            .into_any_element()
    }

    fn render_page(&self, page: usize, this: WeakEntity<Self>, cx: &App) -> AnyElement {
        let palette = *cx.global::<Palette>();
        let (width, height) = self
            .book
            .as_ref()
            .and_then(|(_, book)| book.page_size(page))
            .filter(|(width, height)| *width > 0. && *height > 0.)
            .unwrap_or((1., 1.4));
        let on_board = self
            .study
            .as_ref()
            .filter(|study| study.page == page)
            .map(|study| study.diagram);
        let reading = self
            .reading_diagram
            .filter(|(at, _)| *at == page)
            .map(|(_, diagram)| diagram);
        let drawn = self.drawn.get(&page);
        let outline = |drawn: &DrawnPage, index: usize, area: Area| {
            let part = |value: u32, of: u32| relative(value as f32 / of.max(1) as f32);
            let chosen = on_board == Some(index);
            let this = this.clone();
            div()
                .absolute()
                .inset_start(part(area.x, drawn.width))
                .top(part(area.y, drawn.height))
                .w(part(area.width, drawn.width))
                .h(part(area.height, drawn.height))
                .child(
                    div()
                        .id(diagram_id(page, index))
                        .test_support()
                        .role(Role::Button)
                        .keyboard_focus(palette.primary)
                        .absolute()
                        .inset(px(-3.))
                        .rounded(radii::SMALL)
                        .border_2()
                        .border_color(if chosen {
                            palette.primary
                        } else {
                            tint(palette.primary, Tint::Heavy)
                        })
                        .when(reading == Some(index), |outline| {
                            outline.bg(tint(palette.primary, Tint::Light))
                        })
                        .cursor_pointer()
                        .hover(|style| {
                            style
                                .border_color(palette.primary)
                                .bg(tint(palette.primary, Tint::Faint))
                        })
                        .aria_label(SharedString::from(text::books::diagram_on_page(
                            index + 1,
                            page + 1,
                        )))
                        .on_click(move |_, window, cx| {
                            this.update(cx, |this, cx| this.choose(page, index, window, cx))
                                .ok();
                        }),
                )
        };
        div()
            .pb(BOOK_PADDING)
            .child(
                div()
                    .id(("book-page", page))
                    .test_support()
                    .relative()
                    .w_full()
                    .aspect_ratio(width / height)
                    .bg(kchess_ui::theme::paper())
                    .border_1()
                    .border_color(palette.border)
                    .when_some(drawn, |sheet, drawn| {
                        sheet.child(img(drawn.image.clone()).size_full()).children(
                            drawn
                                .diagrams
                                .iter()
                                .flatten()
                                .enumerate()
                                .map(|(index, &area)| outline(drawn, index, area)),
                        )
                    }),
            )
            .into_any_element()
    }
}
