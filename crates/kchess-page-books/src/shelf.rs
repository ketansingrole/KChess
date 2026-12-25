use kchess_ui::space;
use kchess_ui::text;
use std::path::{Path, PathBuf};

use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::menu::{DropdownMenu as _, PopupMenuItem};
use gpui_kit::component::{Sizable as _, v_flex};
use gpui_kit::*;
use kchess_ui::direction::h_flex;
use kchess_ui::icon;
use kchess_ui_reader::book::{self, Cover};

use crate::prefs::ViewPreference;
use crate::theme::Palette;
use crate::{BooksPage, widgets};

const KEPT_BOOKS: usize = 24;
const COVER_WIDTH: u32 = 360;
const CARD_WIDTH: Pixels = px(176.);

pub(crate) use kchess_contracts::types::OpenedBook as Listed;

pub(crate) fn listed(cx: &App) -> Vec<Listed> {
    let prefs = crate::prefs::get(cx);
    let books = prefs.books.clone().unwrap_or_default();
    if !books.is_empty() {
        return books;
    }
    let path = prefs.book_path.clone().unwrap_or_default();
    if path.is_empty() {
        return books;
    }
    vec![Listed {
        path,
        page: prefs.book_page.unwrap_or(0),
        pages: 0,
        opened: 0.,
        diagram: None,
    }]
}

pub(crate) fn keep_listed(cx: &mut App, mut books: Vec<Listed>) {
    books.truncate(KEPT_BOOKS);
    crate::prefs::set(cx, ViewPreference::Books(Some(books)));
}

fn title(path: &str) -> SharedString {
    Path::new(path)
        .file_stem()
        .map_or_else(
            || path.to_string(),
            |name| name.to_string_lossy().into_owned(),
        )
        .into()
}

impl BooksPage {
    fn choose_book(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let chosen = kchess_ui_app::file_prompt::choose_file(text::DROP_TO_OPEN, window, cx);
        cx.spawn_in(window, async move |this, cx| {
            let Some(path) = chosen.await else {
                return;
            };
            this.update_in(cx, |this, window, cx| this.open_listed(path, window, cx))
                .ok();
        })
        .detach();
    }

    fn locate(&mut self, path: String, window: &mut Window, cx: &mut Context<Self>) {
        let chosen = kchess_ui_app::file_prompt::choose_file(text::DROP_TO_OPEN, window, cx);
        cx.spawn_in(window, async move |this, cx| {
            let Some(found) = chosen.await else {
                return;
            };
            this.update_in(cx, |this, window, cx| {
                let moved = found.to_string_lossy().into_owned();
                let mut books = listed(cx);
                books.retain(|book| book.path != moved);
                if let Some(book) = books.iter_mut().find(|book| book.path == path) {
                    book.path = moved;
                }
                keep_listed(cx, books);
                this.forget_cover(&path, window, cx);
                this.open_listed(found, window, cx);
            })
            .ok();
        })
        .detach();
    }

    pub(crate) fn open_listed(
        &mut self,
        path: PathBuf,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let key = path.to_string_lossy();
        let left = listed(cx).into_iter().find(|book| book.path == key);
        let (page, diagram) = left.map_or((0, None), |book| (book.page, book.diagram));
        self.open(path, page, diagram, window, cx);
    }

    fn forget(&mut self, path: &str, window: &mut Window, cx: &mut Context<Self>) {
        if self.redo.as_deref() == Some(Path::new(path)) {
            self.redo = None;
        }
        let mut books = listed(cx);
        books.retain(|book| book.path != path);
        keep_listed(cx, books);
        self.forget_cover(path, window, cx);
        cx.notify();
    }

    pub(crate) fn forget_cover(&mut self, path: &str, window: &mut Window, cx: &mut App) {
        if let Some(Cover::Drawn(image)) = self.covers.remove(path) {
            cx.drop_image(image, Some(window));
        }
    }

    pub(crate) fn cover_books(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.book.is_some() || self.covering.is_some() {
            return;
        }
        let (drawn, wanted): (Vec<String>, Vec<String>) = listed(cx)
            .into_iter()
            .map(|book| book.path)
            .partition(|path| matches!(self.covers.get(path), Some(Cover::Drawn(_))));
        self.covering = Some(cx.spawn_in(window, async move |this, cx| {
            let gone = cx
                .background_spawn(async move {
                    drawn
                        .into_iter()
                        .filter(|path| !Path::new(path).is_file())
                        .collect::<Vec<_>>()
                })
                .await;
            let kept = this.update_in(cx, |this, window, cx| {
                for path in gone {
                    this.forget_cover(&path, window, cx);
                    this.covers.insert(path, Cover::Missing);
                }
                cx.notify();
            });
            if kept.is_err() {
                return;
            }
            for path in wanted {
                let drawing = path.clone();
                let cover = cx
                    .background_spawn(async move { book::cover(Path::new(&drawing), COVER_WIDTH) })
                    .await;
                let kept = this.update_in(cx, |this, window, cx| {
                    this.forget_cover(&path, window, cx);
                    this.covers.insert(path, cover);
                    cx.notify();
                });
                if kept.is_err() {
                    return;
                }
            }
            this.update_in(cx, |this, window, cx| {
                this.covering = None;
                let listed_since = listed(cx)
                    .iter()
                    .any(|book| !this.covers.contains_key(&book.path));
                if listed_since {
                    this.cover_books(window, cx);
                }
            })
            .ok();
        }));
    }

    pub(crate) fn left_at(&self, cx: &mut App, change: impl FnOnce(&mut Listed)) {
        let Some((path, _)) = &self.book else {
            return;
        };
        let path = path.to_string_lossy();
        let mut books = listed(cx);
        if let Some(book) = books.iter_mut().find(|book| book.path == path) {
            change(book);
            keep_listed(cx, books);
        }
    }

    pub(crate) fn render_shelf(&self, palette: &Palette, cx: &mut Context<Self>) -> AnyElement {
        let open = Button::new("books-open-empty")
            .primary()
            .icon(icon("folder-open"))
            .label(text::books::OPEN_BOOK)
            .on_click(cx.listener(|this, _, window, cx| this.choose_book(window, cx)));
        if self.opening.is_some() {
            return v_flex()
                .size_full()
                .items_center()
                .justify_center()
                .child(widgets::hint(text::books::OPENING, palette))
                .into_any_element();
        }
        let books = listed(cx);
        if books.is_empty() {
            return v_flex()
                .size_full()
                .items_center()
                .justify_center()
                .gap(space::M)
                .p(space::XXL)
                .child(widgets::empty_state(
                    icon("book-open"),
                    text::books::OPEN_A_CHESS_BOOK,
                    text::books::OPEN_A_PDF_BOOK_ITS_DIAGRAMS,
                    palette,
                ))
                .child(open)
                .into_any_element();
        }
        let now = kchess_games::now_ms() as f64;
        let add = widgets::add_card(
            "books-add",
            text::books::OPEN_BOOK.as_str(),
            CARD_WIDTH,
            palette,
            cx.listener(|this, _, window, cx| this.choose_book(window, cx)),
        );
        let cards: Vec<AnyElement> = books
            .into_iter()
            .enumerate()
            .map(|(index, listed)| self.render_card(index, listed, now, cx))
            .collect();
        v_flex()
            .id("books-shelf")
            .size_full()
            .overflow_y_scroll()
            .p(space::XXL)
            .gap(space::L)
            .child(widgets::heading(text::books::YOUR_BOOKS, palette))
            .child(
                h_flex()
                    .flex_wrap()
                    .items_stretch()
                    .gap(space::M)
                    .children(cards)
                    .child(add),
            )
            .into_any_element()
    }

    fn render_card(
        &self,
        index: usize,
        listed: Listed,
        now: f64,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let name = title(&listed.path);
        let cover = self.covers.get(&listed.path);
        let lost = matches!(cover, Some(Cover::Missing | Cover::Unreadable));
        let location = match cover {
            Some(Cover::Missing) => text::books::FILE_NOT_FOUND.to_string(),
            Some(Cover::Unreadable) => text::books::COULD_NOT_BE_READ.to_string(),
            _ if listed.pages > 0 => text::books::page_of_2(listed.page + 1, listed.pages),
            _ => text::books::page(listed.page + 1),
        };
        let page = cx.entity().downgrade();
        let path = listed.path.clone();
        let action = if lost {
            let (page, path) = (page.clone(), path.clone());
            Button::new(("books-locate", index))
                .outline()
                .small()
                .w_full()
                .icon(icon("search"))
                .label(text::books::LOCATE)
                .accessibility_label(text::books::locate_2(&name))
                .on_click(move |_, window, cx| {
                    page.update(cx, |page, cx| page.locate(path.clone(), window, cx))
                        .ok();
                })
        } else {
            let (page, path) = (page.clone(), path.clone());
            Button::new(("books-continue", index))
                .outline()
                .small()
                .w_full()
                .icon(icon("book-open"))
                .label(text::CONTINUE)
                .accessibility_label(text::books::continue_text(&name))
                .on_click(move |_, window, cx| {
                    page.update(cx, |page, cx| {
                        page.open_listed(PathBuf::from(&path), window, cx)
                    })
                    .ok();
                })
        };
        let menu = {
            let (page, path) = (page.clone(), path.clone());
            Button::new(("books-card-menu", index))
                .ghost()
                .small()
                .size(kchess_ui::widgets::ICON_TARGET)
                .icon(icon("ellipsis-vertical"))
                .accessibility_label(text::books::actions_for(&name))
                .dropdown_menu_with_anchor(Anchor::TopRight, move |menu, _, _| {
                    let (page, path) = (page.clone(), path.clone());
                    menu.item(
                        PopupMenuItem::new(text::books::REMOVE_FROM_LIST)
                            .icon(icon("x"))
                            .on_click(move |_, window, cx| {
                                page.update(cx, |page, cx| page.forget(&path, window, cx))
                                    .ok();
                            }),
                    )
                })
        };
        widgets::StudyCard {
            id: format!("book-{index}"),
            name: name.to_string(),
            picture: match cover {
                Some(Cover::Drawn(image)) => Some(widgets::CardPicture::Image(image.clone())),
                _ => None,
            },
            location,
            description: (listed.opened > 0.)
                .then(|| text::books::opened(widgets::time_ago(listed.opened, now))),
            edited: None,
            rows: 2,
            menu: Some(menu.into_any_element()),
            action: action.into_any_element(),
            width: CARD_WIDTH,
            on_open: std::rc::Rc::new(move |window, cx| {
                page.update(cx, |page, cx| {
                    page.open_listed(PathBuf::from(&path), window, cx)
                })
                .ok();
            }),
            found: Vec::new(),
        }
        .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::Listed;

    #[test]
    fn a_book_without_a_diagram_is_kept_without_null() {
        let book = Listed {
            path: "/books/Tactics.pdf".into(),
            page: 3,
            pages: 120,
            opened: 1.,
            diagram: None,
        };
        let kept = serde_json::to_value(vec![book.clone()]).expect("serialised");
        assert_eq!(
            kept,
            serde_json::json!([{"path": "/books/Tactics.pdf", "page": 3, "pages": 120, "opened": 1.0}])
        );
        assert_eq!(
            serde_json::from_value::<Vec<Listed>>(kept).expect("read back"),
            vec![book]
        );
    }
}
