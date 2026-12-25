use super::*;
use crate::draw::figure;
use crate::figures::{Rows, blunder_rate, record, seconds, spare_line};
use kchess_ui::space;
use kchess_ui::text;
use kchess_ui::theme::font;
use kchess_ui_data::game_db_list::structure_name;

pub(crate) fn time_use(
    time: Option<&TimeUseReport>,
    theirs: bool,
    palette: &Palette,
) -> Option<AnyElement> {
    let time = time?;
    let games = time.games as f64;
    let clock_at = time.clock_at.iter().map(|entry| {
        figure(
            &text::insights::clock_at_move(entry.at_move),
            text::insights::left(&entry.player.round()),
            Some(text::insights::opponent(&entry.opponent.round())),
            palette,
        )
    });
    let blunders = time.blunders.as_ref().and_then(|blunders| {
        let short = blunder_rate(&blunders.short);
        let spare = blunder_rate(&blunders.spare);
        let (value, sub) = match (short, spare) {
            (Some(short), spare) => (kchess_ui::locale::decimal(short, 1), spare.map(spare_line)),
            (None, Some(spare)) => ("–".into(), Some(spare_line(spare))),
            (None, None) => return None,
        };
        Some(figure(
            text::insights::BLUNDERS_PER_100_MOVES_SHORT_OF.as_str(),
            value,
            sub,
            palette,
        ))
    });
    let phases = time.phases.iter().map(|entry| {
        let name = match entry.phase {
            Phase::Opening => text::insights::OPENING,
            Phase::Middlegame => text::insights::MIDDLEGAME,
            Phase::Endgame => text::insights::ENDGAME,
        };
        let mut detail = text::insights::a_move(seconds(entry.seconds));
        if let Some(share) = entry.share {
            let whose = if theirs { "their" } else { "your" };
            detail.push_str(&text::insights::of_time(&share.round(), whose));
        }
        h_flex()
            .justify_between()
            .gap(space::M)
            .py(space::XS)
            .text_size(font::BODY)
            .child(div().child(name))
            .child(
                div()
                    .text_color(palette.text_muted)
                    .font_features(widgets::tabular())
                    .child(detail),
            )
    });
    Some(
        widgets::card(palette)
            .id("insights-time-use")
            .test_support()
            .gap(space::S)
            .child(widgets::heading(text::insights::TIME_USE, palette))
            .child(widgets::hint(
                text::insights::games_with_clocks(text::Count::of(games)),
                palette,
            ))
            .child(
                h_flex()
                    .flex_wrap()
                    .items_start()
                    .gap(space::XXXL)
                    .py(space::XS)
                    .children(clock_at)
                    .children(blunders),
            )
            .child(v_flex().max_w(px(480.)).children(phases))
            .into_any_element(),
    )
}

pub(crate) fn result_rows(rows: Rows, palette: &Palette) -> Vec<AnyElement> {
    rows.into_iter()
        .map(|(label, record)| widgets::result_row(label, None, record, palette).into_any_element())
        .collect()
}

pub(crate) fn section(title: text::Message, rows: Vec<AnyElement>, palette: &Palette) -> Div {
    widgets::card(palette)
        .w_full()
        .gap(space::S)
        .child(div().mb(space::XS).child(widgets::heading(title, palette)))
        .children(rows)
}

fn opening_row(
    id: impl Into<ElementId>,
    label: String,
    row: impl IntoElement,
    palette: &Palette,
    open: impl Fn(&mut Window, &mut App) + 'static,
) -> AnyElement {
    div()
        .id(id)
        .test_support()
        .role(Role::Button)
        .keyboard_focus(palette.primary)
        .aria_label(label)
        .px(space::S_NUDGE)
        .mx(-space::S_NUDGE)
        .rounded(theme::radii::BOX)
        .cursor_pointer()
        .pressable(palette)
        .child(row)
        .on_click(move |_, window, cx| open(window, cx))
        .into_any_element()
}

pub(crate) fn structure_parts(
    structures: Option<&StructureReport>,
    own: Option<&str>,
    player: &str,
    theirs: bool,
    palette: &Palette,
) -> Vec<(text::Message, Vec<AnyElement>)> {
    let Some(structures) = structures else {
        return Vec::new();
    };
    let rows = |lines: &[StructureRecord], id: &'static str| -> Vec<AnyElement> {
        lines
            .iter()
            .enumerate()
            .map(|(index, line)| {
                let name = structure_name(line.structure).text();
                let row =
                    widgets::result_row(name.to_string(), None, record(&line.record), palette);
                let Some(own) = own else {
                    return div().child(row).into_any_element();
                };
                let (own, player, structure) =
                    (own.to_string(), player.to_string(), line.structure);
                opening_row(
                    (id, index),
                    name.to_string(),
                    row,
                    palette,
                    move |window, cx| {
                        let link = Link::GamesWithStructure {
                            database: own.clone(),
                            player: player.clone(),
                            structure,
                        };
                        follow(link, window, cx)
                    },
                )
            })
            .collect()
    };
    let (mine, others) = if theirs {
        (
            text::insights::THEIR_PAWN_STRUCTURES,
            text::insights::OPPONENTS_PAWN_STRUCTURES,
        )
    } else {
        (
            text::insights::YOUR_PAWN_STRUCTURES,
            text::insights::THEIR_PAWN_STRUCTURES,
        )
    };
    [
        (mine, rows(&structures.yours, "insights-structure-yours")),
        (
            others,
            rows(&structures.theirs, "insights-structure-theirs"),
        ),
    ]
    .into_iter()
    .filter(|(_, rows)| !rows.is_empty())
    .collect()
}

pub(crate) fn tactic_parts(
    tactics: Option<&TacticsReport>,
    query: Option<&InsightsQueryFields>,
    palette: &Palette,
) -> Vec<(text::Message, Vec<AnyElement>)> {
    let Some(tactics) = tactics.filter(|tactics| !tactics.kinds.is_empty()) else {
        return Vec::new();
    };
    let rows = tactics
        .kinds
        .iter()
        .enumerate()
        .map(|(index, kind)| {
            let label = text::said(&kind.tactic.label());
            let times = match kind.moves {
                1 => "once".to_string(),
                moves => text::insights::times(moves),
            };
            let row = widgets::result_row(
                label.clone(),
                Some(times.clone()),
                record(&kind.record),
                palette,
            );
            let Some(query) = query else {
                return div().child(row).into_any_element();
            };
            let (query, tactic) = (query.clone(), kind.tactic);
            opening_row(
                ("insights-tactic", index),
                format!("{label}: {times}"),
                row,
                palette,
                move |window, cx| {
                    let query = query.clone();
                    follow(Link::PractiseTactic { query, tactic }, window, cx)
                },
            )
        })
        .collect();
    vec![(text::insights::TACTICS_YOU_MISS, rows)]
}

pub(crate) fn endgame_parts(
    endgames: Option<&EndgameReport>,
    theirs: bool,
    palette: &Palette,
) -> Vec<(text::Message, Vec<AnyElement>)> {
    let Some(endgames) = endgames else {
        return Vec::new();
    };
    if !endgames.tables {
        let get = Button::new("insights-endgame-tablebases")
            .small()
            .outline()
            .label(text::insights::GET_THE_TABLEBASES)
            .on_click(|_, window, cx| {
                kchess_ui_nav::shell::open_settings(
                    kchess_ui_nav::sections::Section::Storage,
                    window,
                    cx,
                )
            });
        return vec![(
            text::insights::ENDGAMES,
            vec![h_flex().child(get).into_any_element()],
        )];
    }
    let rows = |lines: &[EndgameRecord], id: &'static str| -> Vec<AnyElement> {
        lines
            .iter()
            .enumerate()
            .map(|(index, line)| {
                let let_go = line.let_go.len();
                let row = widgets::result_row(
                    line.material.clone(),
                    (let_go > 0).then(|| text::insights::let_go(let_go)),
                    record(&line.record),
                    palette,
                );
                if let_go == 0 || theirs {
                    return div().child(row).into_any_element();
                }
                let positions = line.let_go.clone();
                opening_row(
                    (id, index),
                    text::insights::let_go_2(&line.material, let_go),
                    row,
                    palette,
                    move |window, cx| follow(Link::YourEndgames(positions.clone()), window, cx),
                )
            })
            .collect()
    };
    [
        (
            text::insights::WON_ENDGAMES,
            rows(&endgames.won, "insights-endgame-won"),
        ),
        (
            text::insights::DRAWN_ENDGAMES,
            rows(&endgames.drawn, "insights-endgame-drawn"),
        ),
    ]
    .into_iter()
    .filter(|(_, rows)| !rows.is_empty())
    .collect()
}

pub(crate) fn openings_card(
    openings: &[OpeningRecord],
    best: Option<(String, String)>,
    palette: &Palette,
) -> Div {
    widgets::card(palette)
        .gap(space::S)
        .child(widgets::heading(text::PAGE_OPENINGS, palette))
        .children(best.map(|(top, bottom)| {
            widgets::hint(
                text::insights::best_weakest_at_least_5_games(&top, &bottom),
                palette,
            )
        }))
        .when(openings.is_empty(), |list| {
            list.child(widgets::hint(
                text::insights::NO_OPENING_HAS_TWO_SYNCED_GAMES,
                palette,
            ))
        })
        .child(
            h_flex()
                .flex_wrap()
                .gap_x(space::XXXXL)
                .children(openings.iter().map(|entry| {
                    div().flex_1().min_w(px(360.)).child(widgets::result_row(
                        entry.name.clone(),
                        Some(text::insights::as_white(entry.as_white)),
                        record(&entry.record),
                        palette,
                    ))
                })),
        )
}
