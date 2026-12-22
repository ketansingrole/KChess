use super::*;

#[derive(Debug, PartialEq)]
pub(super) struct CrossRow {
    pub(super) title: Option<String>,
    pub(super) name: String,
    pub(super) current: Option<f64>,
    pub(super) all_time: f64,
}

#[derive(Debug, PartialEq)]
pub(super) struct CrossRows {
    pub(super) rows: [CrossRow; 2],
    pub(super) games: i64,
    pub(super) current_games: Option<i64>,
}

pub(super) fn head_to_head(table: &CrossRows, palette: &Palette) -> impl IntoElement + use<> {
    let games = |count: i64| text::games_count(text::Count::of(count as f64));
    let current_tip: Option<SharedString> = table
        .current_games
        .map(|count| text::watch::this_match(games(count)).into());
    let all_tip: SharedString = text::watch::all_time(games(table.games)).into();
    let [top, bottom] = &table.rows;
    let rows =
        [(top, bottom), (bottom, top)]
            .into_iter()
            .enumerate()
            .map(|(index, (row, other))| {
                h2h_row(index, (row, other), (&current_tip, &all_tip), palette)
            });
    v_flex()
        .id("watch-h2h")
        .test_support()
        .rounded(radii::BOX)
        .overflow_hidden()
        .border_1()
        .border_color(palette.border)
        .bg(palette.bg)
        .text_size(font::BODY)
        .font_features(widgets::tabular())
        .children(rows.collect::<Vec<_>>())
}

pub(super) fn h2h_row(
    index: usize,
    (row, other): (&CrossRow, &CrossRow),
    (current_tip, all_tip): (&Option<SharedString>, &SharedString),
    palette: &Palette,
) -> impl IntoElement + use<> {
    let lead = |mine: f64, theirs: f64| {
        if mine > theirs {
            palette.win
        } else if mine < theirs {
            palette.loss
        } else {
            palette.text
        }
    };
    h_flex()
        .id(("watch-h2h-row", index))
        .test_support()
        .aria_label({
            let player = match row.title.as_deref() {
                Some(title) => format!("{title} {}", row.name),
                None => row.name.clone(),
            };
            match row.current {
                Some(current) => {
                    text::watch::head_to_head_match(&player, points(current), points(row.all_time))
                }
                None => text::watch::head_to_head(&player, points(row.all_time)),
            }
        })
        .h(px(28.))
        .gap(space::S_NUDGE)
        .child(
            h_flex()
                .flex_1()
                .min_w_0()
                .gap(space::XS)
                .px(space::M_NUDGE)
                .children(row.title.clone().map(|title| {
                    div()
                        .flex_none()
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(palette.warning)
                        .child(title)
                }))
                .child(div().min_w_0().truncate().child(row.name.clone())),
        )
        .children(row.current.zip(other.current).map(|(mine, theirs)| {
            div()
                .id(("watch-h2h-current", index))
                .w(px(40.))
                .h_full()
                .flex()
                .items_center()
                .justify_center()
                .bg(crate::theme::tint(
                    palette.info,
                    kchess_ui::theme::Tint::Light,
                ))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(lead(mine, theirs))
                .when_some(current_tip.clone(), |cell, tip| {
                    cell.tooltip(move |window, cx| {
                        gpui_kit::component::tooltip::Tooltip::new(tip.clone()).build(window, cx)
                    })
                })
                .child(points(mine))
        }))
        .child({
            let tip = all_tip.clone();
            div()
                .id(("watch-h2h-all", index))
                .w(px(48.))
                .pad_end(space::M_NUDGE)
                .text_align_end()
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(lead(row.all_time, other.all_time))
                .tooltip(move |window, cx| {
                    gpui_kit::component::tooltip::Tooltip::new(tip.clone()).build(window, cx)
                })
                .child(points(row.all_time))
        })
}

pub(super) fn past_score(entry: &TvPastGame, side: Color) -> &'static str {
    let status = entry.status.as_ref().map(Named::known);
    match (entry.winner, status) {
        (Some(winner), _) if winner == side => "1",
        (Some(_), _) => "0",
        (None, None) => "",
        (None, Some(Some(status))) if status.in_progress() || status.aborted() => "",
        (None, Some(_)) => "½",
    }
}

pub(super) fn past_result(entry: &TvPastGame) -> &'static str {
    let status = entry.status.as_ref().map(Named::known);
    match (entry.winner, status) {
        (Some(Color::White), _) => "1–0",
        (Some(_), _) => "0–1",
        (None, None) => text::watch::RESULT_PENDING.as_str(),
        (None, Some(Some(status))) if status.in_progress() => text::watch::RESULT_PENDING.as_str(),
        (None, Some(Some(status))) if status.aborted() => text::watch::ABORTED.as_str(),
        (None, Some(_)) => "½–½",
    }
}
