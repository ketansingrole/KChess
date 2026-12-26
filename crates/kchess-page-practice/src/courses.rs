use gpui_kit::base::TestSupportExt as _;
use gpui_kit::component::{Icon, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use kchess_contracts::types::RunSummary;
use kchess_ui::direction::h_flex;
use kchess_ui::space;
use kchess_ui::text;
use kchess_ui::theme::font;
use kchess_ui::theme::font::TextRole as _;
use kchess_ui::theme::icon_size;
use kchess_ui_nav::play_layout::{Measured, PAGE_BOTTOM, PAGE_TOP, column_width, side_padding};

use crate::theme::{Palette, Tint, radii, tint};
use crate::widgets;
use crate::widgets::KeyboardFocus as _;
use crate::widgets::Pressable as _;
use kchess_ui::icon;

pub(crate) use kchess_domain::training::lessons::{Chapter, Course, Step};

const CARD_MIN: Pixels = px(300.);
const CARD_GAP: Pixels = kchess_ui::space::CARD_GAP;

pub(crate) fn courses() -> &'static [Course] {
    &kchess_domain::training::lessons::data().courses
}

pub(crate) fn in_groups(groups: &[&str]) -> Vec<&'static Course> {
    groups
        .iter()
        .flat_map(|group| {
            courses()
                .iter()
                .filter(move |course| course.group == *group)
        })
        .collect()
}

pub(crate) fn finished(summary: Option<&RunSummary>, id: &str) -> bool {
    super::run::best(summary, id).unwrap_or(0.) > 0.
}

pub(crate) enum TrainerEvent {
    Back,
    Saved(RunSummary),
}

fn course_icon(id: &str) -> Icon {
    match id {
        "the-pieces" => icon("chess-knight"),
        "the-rules" => icon("scale"),
        "tactics-1" => icon("swords"),
        "tactics-2" => icon("zap"),
        "advanced-tactics" => icon("crosshair"),
        "advanced-tactics-2" => icon("flame"),
        "piece-checkmates-1" => icon("chess-queen"),
        "checkmate-patterns-1" => icon("target"),
        "checkmate-patterns-2" => icon("crosshair"),
        "checkmate-patterns-3" => icon("focus"),
        "checkmate-patterns-4" => icon("puzzle"),
        "piece-checkmates-2" => icon("chess-king"),
        "knight-bishop-mate" => icon("chess-knight"),
        "key-squares" => icon("key-round"),
        "opposition" => icon("arrow-left-right"),
        "rook-pawn-vs-queen" => icon("chess-pawn"),
        "rook-pawn-vs-rook" => icon("chess-rook"),
        "basic-rook-endgames" => icon("castle"),
        "intermediate-rook-endings" => icon("tower-control"),
        "practical-rook-endings" => icon("brick-wall"),
        _ => icon("graduation-cap"),
    }
}

#[derive(Clone, Copy)]
pub(crate) struct Columns {
    count: usize,
    pub(crate) card_width: Pixels,
}

#[allow(clippy::too_many_arguments, reason = "a card's parts, each drawn")]
pub(crate) fn card(
    view: &str,
    glyph: Icon,
    title: String,
    subtitle: String,
    progress: Option<(usize, usize)>,
    width: Pixels,
    open: fn(&str, &mut App),
    palette: &Palette,
) -> impl IntoElement {
    let view = view.to_string();
    h_flex()
        .id(SharedString::from(format!("card-{view}")))
        .test_support()
        .role(Role::Button)
        .keyboard_focus(palette.primary)
        .aria_label(title.clone())
        .w(width)
        .gap(space::M)
        .p(space::L)
        .border_1()
        .border_color(palette.border)
        .rounded(radii::BOX)
        .bg(palette.elevated)
        .cursor_pointer()
        .pressable_card(palette)
        .on_click(move |_, window, cx| {
            open(&view, cx);
            window.refresh();
        })
        .child(
            div()
                .flex_none()
                .size(px(40.))
                .p(space::S)
                .rounded(radii::BOX)
                .bg(palette.accented)
                .child(glyph.size(icon_size::XL).text_color(palette.toned)),
        )
        .child(
            v_flex()
                .flex_1()
                .min_w_0()
                .child(div().text_label().child(title))
                .child(
                    div()
                        .text_size(font::BODY)
                        .text_color(palette.text_muted)
                        .child(subtitle),
                ),
        )
        .children(progress.map(|(done, total)| {
            let complete = done == total;
            div()
                .flex_none()
                .px(space::S)
                .py(space::XXS)
                .rounded_full()
                .text_size(font::SMALL)
                .font_features(widgets::tabular())
                .when(!complete, |badge| badge.text_color(palette.text_muted))
                .when(complete, |badge| {
                    badge
                        .bg(tint(palette.success, Tint::Light))
                        .text_color(palette.success)
                        .font_weight(FontWeight::MEDIUM)
                })
                .child(if complete {
                    text::practice::DONE.to_string()
                } else {
                    format!("{done} / {total}")
                })
        }))
}

pub(crate) fn group(
    title: impl Into<SharedString>,
    cards: Vec<AnyElement>,
    columns: Columns,
    palette: &Palette,
) -> AnyElement {
    let rows = widgets::rows(cards, columns.count, CARD_GAP)
        .into_iter()
        .map(|row| row.items_stretch());
    v_flex()
        .gap(space::S)
        .child(widgets::heading(title, palette))
        .child(v_flex().gap(CARD_GAP).children(rows))
        .into_any_element()
}

pub(crate) fn course_groups(
    groups: &[&'static str],
    summary: Option<&RunSummary>,
    columns: Columns,
    open: fn(&str, &mut App),
    palette: &Palette,
) -> Vec<AnyElement> {
    groups
        .iter()
        .map(|name| {
            let cards = courses()
                .iter()
                .filter(|course| course.group == *name)
                .map(|course| {
                    let done = course
                        .chapters
                        .iter()
                        .filter(|chapter| finished(summary, &chapter.id))
                        .count();
                    card(
                        &course.id,
                        course_icon(&course.id),
                        course.title.clone(),
                        course.subtitle.clone(),
                        Some((done, course.chapters.len())),
                        columns.card_width,
                        open,
                        palette,
                    )
                    .into_any_element()
                })
                .collect();
            group(
                text::said(&kchess_domain::training::lessons::group_title(name)),
                cards,
                columns,
                palette,
            )
        })
        .collect()
}

pub(crate) fn page<V: 'static>(
    id: &'static str,
    area: &Measured,
    window: &Window,
    cx: &mut Context<V>,
    sections: impl FnOnce(Columns) -> Vec<AnyElement>,
) -> AnyElement {
    let width = column_width(window, Pixels::MAX, area.size().width);
    let (count, card_width) = widgets::columns(width, CARD_MIN, CARD_GAP);
    let sections = sections(Columns { count, card_width });
    div()
        .id(id)
        .test_support()
        .size_full()
        .overflow_y_scroll()
        .child(
            div()
                .px(side_padding(window))
                .pt(PAGE_TOP)
                .pb(PAGE_BOTTOM)
                .child(
                    div()
                        .relative()
                        .child(area.probe(cx))
                        .child(v_flex().gap(space::XXL).children(sections)),
                ),
        )
        .into_any_element()
}
