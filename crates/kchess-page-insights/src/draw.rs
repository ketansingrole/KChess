use super::*;
use crate::figures::{balance, best_and_weakest, columns, record, result_parts};
use crate::sections::{
    endgame_parts, openings_card, result_rows, section, structure_parts, tactic_parts, time_use,
};
use kchess_ui::space;
use kchess_ui::text;
use kchess_ui::theme::font;

pub(crate) fn figure(label: &str, value: String, sub: Option<String>, palette: &Palette) -> Div {
    widgets::stat_tile(
        label.to_string(),
        value,
        sub.map(IntoElement::into_any_element),
        widgets::StatSize::Figure,
        palette,
    )
    .flex_1()
    .min_w(px(140.))
}

pub(crate) fn streak_now(current: i64) -> String {
    if current > 0 {
        text::insights::in_a_row_now(text::insights::wins_count(text::Count::of(current as f64)))
    } else if current < 0 {
        text::insights::in_a_row_now(text::insights::losses_count(text::Count(
            current.unsigned_abs(),
        )))
    } else {
        text::insights::NO_STREAK_NOW.into()
    }
}

fn headline(report: &InsightsReport, palette: &Palette) -> Div {
    let total = report.total as f64;
    let (win, draw, loss) = record(&report.record);
    let score = if total > 0. {
        (100. * (win + draw / 2.) / total).round()
    } else {
        0.
    };
    let accuracy = report.accuracy.as_ref().map(|accuracy| {
        let games = accuracy.games as f64;
        let mut sub = kchess_ui::text::reviewed_games_count(kchess_ui::text::Count::of(games));
        if let Some(acpl) = accuracy.acpl {
            sub.push_str(&text::insights::acpl(&acpl.round()));
        }
        let average = accuracy.average.map_or("–".into(), |average| {
            format!("{}%", kchess_ui::locale::decimal(average, 1))
        });
        (average, sub)
    });
    widgets::card(palette).child(
        h_flex()
            .flex_wrap()
            .items_start()
            .gap(space::XXXL)
            .child(figure(
                text::GAMES.as_str(),
                widgets::format_count(total),
                Some(text::insights::won_drawn_lost(
                    widgets::format_count(win),
                    widgets::format_count(draw),
                    widgets::format_count(loss),
                )),
                palette,
            ))
            .child(figure(
                text::insights::SCORE.as_str(),
                format!("{score}%"),
                None,
                palette,
            ))
            .child(figure(
                text::insights::STREAKS.as_str(),
                format!(
                    "{} / {}",
                    report.streaks.longest_win, report.streaks.longest_loss
                ),
                Some(streak_now(report.streaks.current)),
                palette,
            ))
            .children(accuracy.map(|(average, sub)| {
                figure(
                    text::insights::ACCURACY.as_str(),
                    average,
                    Some(sub),
                    palette,
                )
            })),
    )
}

fn no_games(palette: &Palette) -> AnyElement {
    widgets::card(palette)
        .child(
            widgets::empty_state(
                icon("chart-pie"),
                text::insights::NO_SAVED_ONLINE_GAMES_TO_EXPLORE,
                text::insights::INSIGHTS_FINDS_PATTERNS_IN_YOUR_SYNCED,
                palette,
            )
            .child(
                h_flex()
                    .justify_center()
                    .gap(space::S)
                    .mt(space::S)
                    .child(
                        Button::new("insights-follow")
                            .primary()
                            .icon(icon("user-plus"))
                            .label(text::insights::FOLLOW_A_PLAYER)
                            .on_click(|_, window, cx| {
                                kchess_ui_nav::shell::open(Page::Friends, window, cx)
                            }),
                    )
                    .child(
                        Button::new("insights-analyse")
                            .outline()
                            .label(text::insights::ANALYSE_A_PGN)
                            .on_click(|_, window, cx| {
                                kchess_ui_nav::shell::open(Page::Analysis, window, cx)
                            }),
                    ),
            ),
        )
        .into_any_element()
}

fn no_match(palette: &Palette) -> AnyElement {
    widgets::card(palette)
        .child(
            widgets::empty_state(
                icon("chart-pie"),
                text::insights::NO_FINISHED_GAMES_MATCH,
                text::insights::SYNC_GAMES_FROM_HISTORY_OR_WIDEN,
                palette,
            )
            .child(
                h_flex().justify_center().mt(space::S).child(
                    Button::new("insights-history")
                        .outline()
                        .label(text::insights::OPEN_HISTORY)
                        .on_click(|_, window, cx| follow(Link::LichessGames, window, cx)),
                ),
            ),
        )
        .into_any_element()
}

impl Render for InsightsPage {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let palette = *cx.global::<Palette>();
        let offered = self.offered.len();
        let filters = self.render_filters(offered);
        let report = self.report.clone();
        let total = report.as_ref().map_or(0., |report| report.total as f64);
        let header = v_flex()
            .gap(space::L)
            .when(offered > 0, |header| header.child(filters))
            .children(
                report
                    .as_ref()
                    .filter(|_| total > 0. && self.loading.error().is_none())
                    .map(|report| headline(report, &palette)),
            );
        let body: AnyElement = if offered == 0 {
            no_games(&palette)
        } else if let Some(error) = self.loading.error() {
            widgets::card(&palette)
                .gap(space::M)
                .child(
                    div()
                        .text_size(font::BODY)
                        .text_color(palette.error)
                        .child(error),
                )
                .child(
                    h_flex().child(
                        widgets::try_again("insights-retry")
                            .on_click(cx.listener(|this, _, _, cx| this.load(cx))),
                    ),
                )
                .into_any_element()
        } else if self.loading.busy() && report.is_none() {
            widgets::loading_cards(
                "insights-loading",
                text::insights::LOADING_INSIGHTS,
                columns(self.area.size_in(window).width),
                &palette,
            )
            .into_any_element()
        } else if report.is_some() && total <= 0. && self.player_database().is_some() {
            widgets::card(&palette)
                .child(widgets::empty_state(
                    icon("chart-pie"),
                    text::insights::NO_FINISHED_GAMES_MATCH,
                    text::insights::WIDEN_THE_FILTERS_TO_INCLUDE_MORE,
                    &palette,
                ))
                .into_any_element()
        } else if report.is_some() && total <= 0. {
            no_match(&palette)
        } else if let Some(report) = self.report.clone() {
            let own = match self.player_database() {
                Some(database) => Some(database.to_string()),
                None => cx
                    .global::<GameDbHandle>()
                    .0
                    .read(cx)
                    .databases(cx)
                    .iter()
                    .find(|database| database.source == DatabaseSource::Own)
                    .map(|database| database.id.clone()),
            };
            let query = self.query(cx);
            self.breakdowns(
                &report,
                &query,
                own.as_deref(),
                self.area.size_in(window).width,
                &palette,
            )
            .into_any_element()
        } else {
            div().into_any_element()
        };
        div()
            .id("insights-page")
            .track_focus(&self.focus)
            .size_full()
            .overflow_y_scroll()
            .child(
                v_flex()
                    .gap(space::L)
                    .px(side_padding(window))
                    .pt(PAGE_TOP)
                    .pb(PAGE_BOTTOM)
                    .child(header)
                    .child(div().relative().child(self.area.probe(cx)).child(body)),
            )
    }
}

impl InsightsPage {
    fn render_filters(&self, offered: usize) -> Div {
        h_flex()
            .gap(space::S)
            .flex_wrap()
            .when(offered > 1, |row| {
                row.child(div().w(px(180.)).child(
                    Select::new(&self.account_select).accessibility_label(text::insights::ACCOUNT),
                ))
            })
            .child(
                div()
                    .w(px(170.))
                    .child(Select::new(&self.speed).accessibility_label(text::insights::SPEED)),
            )
            .child(
                div()
                    .w(px(150.))
                    .child(Select::new(&self.period).accessibility_label(text::insights::PERIOD)),
            )
            .child(div().w(px(170.)).child(
                Select::new(&self.rated).accessibility_label(text::insights::RATED_OR_CASUAL),
            ))
            .when(self.variant_keys.len() > 1, |row| {
                row.child(
                    div().w(px(160.)).child(
                        Select::new(&self.variant).accessibility_label(text::insights::VARIANT),
                    ),
                )
            })
    }

    fn breakdowns(
        &self,
        report: &InsightsReport,
        query: &InsightsQueryFields,
        own: Option<&str>,
        width: Pixels,
        palette: &Palette,
    ) -> Div {
        let theirs = self.player_database().is_some();
        let parts = result_parts(report);
        let parts: Vec<(text::Message, Vec<AnyElement>)> = parts
            .into_iter()
            .filter(|(title, rows)| *title != text::insights::BY_CLOCK || !rows.is_empty())
            .map(|(title, rows)| (title, result_rows(rows, palette)))
            .chain(tactic_parts(
                report.tactics.as_ref(),
                (!theirs).then_some(query),
                palette,
            ))
            .chain(endgame_parts(report.endgames.as_ref(), theirs, palette))
            .chain(structure_parts(
                report.structures.as_ref(),
                own,
                kchess_domain::chesscom::username_of(&report.account).unwrap_or(&report.account),
                theirs,
                palette,
            ))
            .collect();
        let openings = &report.by_opening;
        let best = best_and_weakest(openings);
        let heights: Vec<f32> = parts
            .iter()
            .map(|(_, rows)| 70. + rows.len() as f32 * 34. + 16.)
            .collect();
        let columns = columns(width);
        let mut starts = balance(&heights, columns);
        starts.push(parts.len());
        let mut parts = parts.into_iter();
        let column_list: Vec<Div> = starts
            .windows(2)
            .map(|range| {
                v_flex().flex_1().min_w_0().gap(space::L).children(
                    parts
                        .by_ref()
                        .take(range[1] - range[0])
                        .map(|(title, rows)| section(title, rows, palette)),
                )
            })
            .collect();
        v_flex()
            .gap(space::L)
            .child(h_flex().items_start().gap(space::L).children(column_list))
            .children(time_use(report.time_use.as_ref(), theirs, palette))
            .child(openings_card(openings, best, palette))
    }
}
