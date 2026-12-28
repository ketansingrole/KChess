use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use kchess_ui::direction::LogicalEdges as _;
use kchess_ui::direction::h_flex;
use kchess_ui::icon;
use kchess_ui::space;
use kchess_ui::theme::font;
use kchess_ui::theme::icon_size;

use crate::theme::{Palette, Tint, radii, tint};
use kchess_ui_data::player_search::player_link;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Standing {
    pub rank: u32,
    pub title: Option<SharedString>,
    pub name: String,
    pub rating: Option<i64>,
    pub detail: Option<SharedString>,
    pub score: SharedString,
    pub hot: bool,
    pub mine: bool,
    pub team: bool,
}

pub fn standings_rows<'a>(
    id: &'static str,
    rows: &'a [Standing],
    palette: &'a Palette,
) -> impl Iterator<Item = Div> + 'a {
    standings_rows_linked(id, rows, |_| true, palette)
}

pub fn standings_rows_linked<'a>(
    id: &'static str,
    rows: &'a [Standing],
    linked: impl Fn(&Standing) -> bool + 'a,
    palette: &'a Palette,
) -> impl Iterator<Item = Div> + 'a {
    rows.iter()
        .enumerate()
        .map(move |(index, row)| standing_row((id, index), row, linked(row), palette))
}

pub fn standing_row(
    id: (&'static str, usize),
    row: &Standing,
    linked: bool,
    palette: &Palette,
) -> Div {
    h_flex()
        .gap(space::S)
        .px(space::S)
        .py(space::S_NUDGE)
        .rounded(radii::BOX)
        .text_size(font::BODY)
        .when(row.mine, |line| line.bg(tint(palette.primary, Tint::Light)))
        .child(
            div()
                .w(px(32.))
                .text_color(palette.text_muted)
                .child(row.rank.to_string()),
        )
        .child(
            h_flex()
                .flex_1()
                .min_w_0()
                .gap(space::S)
                .children(row.title.clone().map(|title| {
                    div()
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(palette.primary)
                        .child(title)
                }))
                .child(if row.team {
                    div()
                        .id(id)
                        .aria_label(row.name.clone())
                        .min_w_0()
                        .truncate()
                        .font_weight(FontWeight::MEDIUM)
                        .child(row.name.clone())
                        .test_support()
                        .into_any_element()
                } else if linked {
                    player_link(id, row.name.clone(), palette.primary)
                        .test_support()
                        .into_any_element()
                } else {
                    div().truncate().child(row.name.clone()).into_any_element()
                })
                .children(row.rating.map(|rating| {
                    div()
                        .text_color(palette.text_muted)
                        .child(rating.to_string())
                })),
        )
        .children(row.detail.clone().map(|detail| {
            div()
                .max_w(px(160.))
                .truncate()
                .text_color(palette.text_muted)
                .child(detail)
        }))
        .child(
            h_flex()
                .w(px(48.))
                .justify_row_end()
                .gap(space::XXS)
                .font_weight(FontWeight::MEDIUM)
                .when(row.hot, |score| {
                    score
                        .text_color(palette.warning)
                        .child(icon("flame").size(icon_size::SMALL))
                })
                .child(row.score.clone()),
        )
}
