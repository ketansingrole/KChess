use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::input::Input;
use gpui_kit::component::menu::{DropdownMenu as _, PopupMenuItem};
use gpui_kit::component::select::Select;
use gpui_kit::component::{Sizable as _, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use kchess_ui::direction::h_flex;
use kchess_ui::space;
use kchess_ui::text;
use kchess_ui::theme::font;
use kchess_ui::theme::font::TextRole as _;

use super::{STUDY_BAR, StudyBar};
use crate::studies::MAX_CHAPTERS;
use crate::theme::Palette;
use crate::widgets::time_since;
use kchess_contracts::types::Study;
use kchess_ui::icon;
use kchess_ui_nav::page::Page;

impl Render for StudyBar {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let palette = *cx.global::<Palette>();
        let open = self.open(cx);
        let error = self
            .analysis
            .upgrade()
            .and_then(|analysis| analysis.read(cx).study_error());
        let row = self.render_row(
            open.as_ref().map(|(study, _)| study),
            error.as_deref(),
            &palette,
            cx,
        );
        v_flex()
            .h(STUDY_BAR)
            .child(row)
            .children(
                self.chapter_error
                    .as_ref()
                    .map(|error| error_line(text::said(error), &palette)),
            )
            .when(open.is_none() && error.is_some(), |bar| {
                bar.child(error_line(error.clone().unwrap_or_default(), &palette))
            })
    }
}

impl StudyBar {
    fn render_row(
        &self,
        open: Option<&Study>,
        error: Option<&str>,
        palette: &Palette,
        cx: &Context<Self>,
    ) -> Div {
        let bar = cx.entity().downgrade();
        let has_study = open.is_some();
        let cloud = self.cloud(cx);
        let changes = self.source(cx).map(|(_, name)| name);
        let menu = study_menu(bar, changes, has_study, cloud);
        let left = match open {
            Some(study) => self.render_study(study, error, palette, cx),
            None => unsaved_analysis(palette, cx),
        };
        h_flex()
            .min_h(px(36.))
            .gap(space::S)
            .child(
                if has_study {
                    icon("book-open")
                } else {
                    icon("book-dashed")
                }
                .size(px(18.))
                .flex_none()
                .text_color(palette.text_muted),
            )
            .child(div().flex_1().min_w_0().child(left))
            .child(
                Button::new("all-studies")
                    .ghost()
                    .small()
                    .icon(icon("library-big"))
                    .label(text::analysis::ALL_STUDIES)
                    .on_click(|_, window, cx| {
                        kchess_ui_nav::shell::open(Page::Studies, window, cx)
                    }),
            )
            .child(menu)
    }

    fn render_study(
        &self,
        study: &Study,
        error: Option<&str>,
        palette: &Palette,
        cx: &Context<Self>,
    ) -> AnyElement {
        let count = study.chapters.len();
        let bar = cx.entity().downgrade();
        let (before, after) = self.neighbours(cx);
        let movable = (before.is_some(), after.is_some());
        let chapter_menu = chapter_menu(bar, count, movable);
        let saved = study.updated_at_ms();
        h_flex()
            .gap(space::S)
            .flex_wrap()
            .child(
                div()
                    .w(px(280.))
                    .text_label()
                    .text_color(palette.highlighted)
                    .child(
                        Input::new(&self.name)
                            .appearance(false)
                            .small()
                            .aria_label(text::analysis::STUDY_NAME),
                    ),
            )
            .child(
                h_flex()
                    .w(px(260.))
                    .gap(space::XS)
                    .child(
                        div().flex_1().min_w_0().child(
                            Select::new(&self.chapters)
                                .small()
                                .accessibility_label(text::analysis::STUDY_CHAPTER),
                        ),
                    )
                    .child(chapter_menu),
            )
            .child(
                h_flex()
                    .gap(space::XS)
                    .text_size(font::SMALL)
                    .text_color(if error.is_some() {
                        palette.error
                    } else {
                        palette.dimmed
                    })
                    .child(
                        if error.is_some() {
                            icon("triangle-alert")
                        } else {
                            icon("check")
                        }
                        .size(px(14.)),
                    )
                    .child(
                        error
                            .map(str::to_string)
                            .unwrap_or_else(|| text::analysis::saved(time_since(saved))),
                    ),
            )
            .into_any_element()
    }
}

fn error_line(error: String, palette: &Palette) -> Div {
    div()
        .text_size(font::SMALL)
        .text_color(palette.error)
        .child(error)
}

fn study_menu(
    bar: WeakEntity<StudyBar>,
    changes: Option<String>,
    has_study: bool,
    cloud: bool,
) -> impl IntoElement + use<> {
    Button::new("study-actions")
        .ghost()
        .small()
        .size(kchess_ui::widgets::ICON_TARGET)
        .icon(icon("ellipsis"))
        .accessibility_label(text::analysis::STUDY_ACTIONS)
        .dropdown_menu_with_anchor(Anchor::TopRight, move |menu, _, _| {
            let menu = menu
                .item(
                    PopupMenuItem::new(text::analysis::GAME_DETAILS_2)
                        .icon(icon("file-pen-line"))
                        .on_click(menu_action(&bar, StudyBar::open_details)),
                )
                .separator()
                .when_some(changes.clone(), |menu, name| {
                    menu.item(
                        PopupMenuItem::new(text::analysis::save_changes_to(&name))
                            .icon(icon("save"))
                            .on_click(menu_action(&bar, StudyBar::save_changes)),
                    )
                })
                .item(
                    PopupMenuItem::new(text::analysis::SAVE_TO_DATABASE)
                        .icon(icon("database"))
                        .on_click(menu_action(&bar, StudyBar::save_to_database)),
                );
            if !has_study {
                return menu;
            }
            menu.separator()
                .item(
                    PopupMenuItem::new(text::analysis::SAVE_A_COPY)
                        .icon(icon("copy"))
                        .on_click(menu_action(&bar, StudyBar::save_copy)),
                )
                .item(
                    PopupMenuItem::new(text::analysis::CLOSE_STUDY)
                        .icon(icon("book-x"))
                        .on_click(menu_action(&bar, |bar, _, cx| bar.close(cx))),
                )
                .separator()
                .item(
                    PopupMenuItem::new(if cloud {
                        text::analysis::REMOVE_OFFLINE_COPY
                    } else {
                        text::analysis::DELETE_STUDY
                    })
                    .icon(icon("trash-2"))
                    .on_click(menu_action(&bar, StudyBar::remove)),
                )
        })
}

fn chapter_menu(
    bar: WeakEntity<StudyBar>,
    count: usize,
    movable: (bool, bool),
) -> impl IntoElement + use<> {
    Button::new("chapter-actions")
        .ghost()
        .small()
        .size(kchess_ui::widgets::ICON_TARGET)
        .icon(icon("ellipsis"))
        .accessibility_label(text::analysis::CHAPTER_ACTIONS)
        .dropdown_menu(move |menu, _, _| {
            menu.item(
                PopupMenuItem::new(text::analysis::ADD_CHAPTER)
                    .icon(icon("plus"))
                    .disabled(count >= MAX_CHAPTERS)
                    .on_click(menu_action(&bar, StudyBar::add_chapter)),
            )
            .item(
                PopupMenuItem::new(text::analysis::RENAME_CHAPTER)
                    .icon(icon("pencil"))
                    .on_click(menu_action(&bar, StudyBar::rename_chapter)),
            )
            .item(
                PopupMenuItem::new(text::analysis::DUPLICATE_CHAPTER)
                    .icon(icon("copy"))
                    .disabled(count >= MAX_CHAPTERS)
                    .on_click(menu_action(&bar, StudyBar::duplicate_chapter)),
            )
            .item(
                PopupMenuItem::new(text::analysis::MOVE_UP)
                    .icon(icon("chevron-up"))
                    .disabled(!movable.0)
                    .on_click(menu_action(&bar, |bar, window, cx| {
                        bar.move_chapter(-1, window, cx)
                    })),
            )
            .item(
                PopupMenuItem::new(text::analysis::MOVE_DOWN)
                    .icon(icon("chevron-down"))
                    .disabled(!movable.1)
                    .on_click(menu_action(&bar, |bar, window, cx| {
                        bar.move_chapter(1, window, cx)
                    })),
            )
            .separator()
            .item(
                PopupMenuItem::new(text::analysis::DELETE_CHAPTER)
                    .icon(icon("trash-2"))
                    .disabled(count <= 1)
                    .on_click(menu_action(&bar, StudyBar::remove_chapter)),
            )
        })
}

fn menu_action(
    bar: &WeakEntity<StudyBar>,
    run: fn(&mut StudyBar, &mut Window, &mut Context<StudyBar>),
) -> impl Fn(&ClickEvent, &mut Window, &mut App) + 'static {
    let bar = bar.clone();
    move |_: &ClickEvent, window: &mut Window, cx: &mut App| {
        bar.update(cx, |bar, cx| run(bar, window, cx)).ok();
    }
}

fn unsaved_analysis(palette: &Palette, cx: &Context<StudyBar>) -> AnyElement {
    h_flex()
        .gap(space::S)
        .child(
            div()
                .min_w_0()
                .truncate()
                .text_size(font::LARGE)
                .text_color(palette.text_muted)
                .child(text::analysis::UNSAVED_ANALYSIS_2),
        )
        .child(
            Button::new("save-as-study")
                .flex_none()
                .ghost()
                .small()
                .icon(icon("book-plus"))
                .label(text::analysis::SAVE_AS_STUDY)
                .on_click(cx.listener(|this, _, window, cx| this.save_new(window, cx))),
        )
        .into_any_element()
}
