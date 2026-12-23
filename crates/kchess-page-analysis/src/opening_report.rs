use super::*;
use gpui_kit::component::WindowExt as _;
use kchess_contracts::check::Fen;
use kchess_contracts::types::{
    GameDbFoundGame, GameDbOpeningLine, GameDbOpeningReport, GameDbOpeningTrends, GameDbPlan,
    GameDbRatingBand, GameDbTally, GameDbYear, LookupMove,
};
use kchess_domain::tree::pv_san;
use kchess_domain::variant::Variant;
use kchess_ui::chart::{ChartPoint, LineChart};
use kchess_ui::dialog_size::DialogSize;
use kchess_ui::direction::LogicalEdges as _;
use kchess_ui::space;
use kchess_ui::text;
use kchess_ui::theme::font;

fn results(white: u64, draws: u64, black: u64) -> LookupMove {
    let count = |n: u64| Some(i64::try_from(n).unwrap_or(i64::MAX));
    LookupMove {
        white: count(white),
        draws: count(draws),
        black: count(black),
        ..LookupMove::default()
    }
}

fn games_in(tally: &GameDbTally) -> u64 {
    tally.white + tally.draws + tally.black
}

fn every_year(years: &[GameDbYear]) -> Vec<(i32, u64)> {
    let (Some(first), Some(last)) = (years.first(), years.last()) else {
        return Vec::new();
    };
    let mut known = years.iter().peekable();
    (first.year..=last.year)
        .map(|year| {
            let found = known.next_if(|found| found.year == year);
            (year, found.map_or(0, |found| games_in(&found.tally)))
        })
        .collect()
}

fn band_name(band: &GameDbRatingBand) -> String {
    match (band.from, band.to) {
        (Some(from), Some(to)) => text::analysis::rated_between(from, to),
        (Some(from), None) => text::analysis::rated_over(from),
        (None, Some(to)) => text::analysis::rated_under(to + 1),
        (None, None) => String::new(),
    }
}

fn share(games: u64, all: u64) -> String {
    widgets::format_percent(games as f64 * 100. / all.max(1) as f64)
}

pub(super) fn line_text(fen: &str, line: &GameDbOpeningLine) -> String {
    let ucis: Vec<&str> = line.moves.iter().map(|m| m.uci.as_str()).collect();
    pv_san(fen, &ucis, ucis.len(), Variant::Standard)
        .into_iter()
        .map(|m| m.label)
        .collect::<Vec<_>>()
        .join(" ")
}

impl AnalysisPage {
    pub(super) fn open_opening_report(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let fen = self.node().fen.clone();
        let page = cx.entity().downgrade();
        let report = cx.new(|cx| OpeningReport::new(page, fen, cx));
        widgets::open_dialog(window, cx, move |dialog, _, _| {
            dialog
                .title(text::analysis::OPENING_REPORT)
                .w(DialogSize::Large)
                .child(report.clone())
        });
    }
}

pub(super) struct OpeningReport {
    page: WeakEntity<AnalysisPage>,
    fen: String,
    report: Option<GameDbOpeningReport>,
    loading: crate::loading::Loading,
    trends: Option<GameDbOpeningTrends>,
    following: crate::loading::Loading,
    chart: Entity<LineChart>,
}

impl OpeningReport {
    fn new(page: WeakEntity<AnalysisPage>, fen: String, cx: &mut Context<Self>) -> Self {
        let mut this = OpeningReport {
            page,
            fen: fen.clone(),
            report: None,
            loading: crate::loading::Loading::default(),
            trends: None,
            following: crate::loading::Loading::default(),
            chart: cx.new(|_| LineChart::new(px(120.), widgets::format_count)),
        };
        let asked = fen.clone();
        let request = cx.global::<AppCore>().lookup(calls::build(|| {
            Ok(calls::GameDbOpeningReport {
                fen: Fen::new(fen)?,
            })
        }));
        this.loading.load(
            cx,
            "analysis",
            |this| &mut this.loading,
            request,
            |this, answer, cx| {
                this.report = answer.ok();
                let reached = this
                    .report
                    .as_ref()
                    .is_some_and(|report| report.white + report.draws + report.black > 0);
                if reached {
                    this.follow_the_games(asked, cx);
                }
            },
        );
        this
    }

    fn follow_the_games(&mut self, fen: String, cx: &mut Context<Self>) {
        let request = cx.global::<AppCore>().lookup(calls::build(|| {
            Ok(calls::GameDbOpeningTrends {
                fen: Fen::new(fen)?,
            })
        }));
        self.following.load(
            cx,
            "analysis",
            |this| &mut this.following,
            request,
            |this, answer, cx| {
                this.trends = answer.ok();
                this.chart_years(cx);
            },
        );
    }

    fn chart_years(&self, cx: &mut Context<Self>) {
        let years = self
            .trends
            .as_ref()
            .map(|trends| every_year(&trends.years))
            .unwrap_or_default();
        let (Some((first, _)), Some((last, _))) = (years.first(), years.last()) else {
            return;
        };
        let games: u64 = years.iter().map(|(_, games)| games).sum();
        let summary = text::analysis::games_from_to(
            text::games_count(text::Count::of(games as f64)),
            first.to_string(),
            last.to_string(),
        );
        let most = years.iter().map(|(_, games)| *games).max().unwrap_or(1);
        let points = years
            .iter()
            .map(|(year, games)| ChartPoint {
                value: *games as f64,
                short: year.to_string().into(),
                long: year.to_string().into(),
            })
            .collect();
        self.chart.update(cx, |chart, cx| {
            chart.set(points, (0., most as f64), summary, cx)
        });
    }

    fn band_row(
        index: usize,
        band: &GameDbRatingBand,
        palette: &Palette,
    ) -> impl IntoElement + use<> {
        let games = games_in(&band.tally);
        let name = band_name(band);
        h_flex()
            .id(("opening-rating", index))
            .test_support()
            .aria_label(format!(
                "{name}: {}",
                text::games_count(text::Count::of(games as f64))
            ))
            .gap(space::M)
            .px(space::S)
            .text_size(font::SMALL)
            .child(div().flex_1().min_w_0().child(name))
            .child(
                div()
                    .w(px(56.))
                    .flex_none()
                    .text_align_end()
                    .text_color(palette.text_muted)
                    .child(widgets::format_count(games as f64)),
            )
            .child(
                div()
                    .w(px(140.))
                    .flex_none()
                    .flex()
                    .child(kchess_ui_explorer::result_bar(
                        &results(band.tally.white, band.tally.draws, band.tally.black),
                        20,
                        palette,
                    )),
            )
    }

    fn shares(
        id: &'static str,
        title: impl Into<SharedString>,
        rows: impl Iterator<Item = (String, u64)>,
        followed: u64,
        palette: &Palette,
    ) -> Div {
        let muted = palette.text_muted;
        v_flex()
            .flex_1()
            .min_w(px(180.))
            .gap(space::XXS)
            .child(widgets::caption(title.into(), palette))
            .children(rows.enumerate().map(move |(index, (what, games))| {
                let percent = share(games, followed);
                h_flex()
                    .id((id, index))
                    .test_support()
                    .aria_label(text::analysis::in_of_games(&what, &percent))
                    .gap(space::S)
                    .text_size(font::SMALL)
                    .child(div().flex_1().min_w_0().truncate().child(what))
                    .child(
                        div()
                            .w(px(44.))
                            .flex_none()
                            .text_align_end()
                            .text_color(muted)
                            .child(percent),
                    )
            }))
    }

    fn plans_section(trends: &GameDbOpeningTrends, palette: &Palette) -> Option<AnyElement> {
        if trends.plans.is_empty() {
            return None;
        }
        let side = |white: bool| {
            trends
                .plans
                .iter()
                .filter(move |plan| plan.side.is_white() == white)
                .map(|plan: &GameDbPlan| (plan.san.clone(), plan.games))
        };
        Some(
            v_flex()
                .gap(space::S)
                .child(widgets::heading(
                    text::analysis::WHERE_THE_PIECES_GO,
                    palette,
                ))
                .child(
                    h_flex()
                        .flex_wrap()
                        .items_start()
                        .gap(space::XXL)
                        .child(Self::shares(
                            "opening-white-plan",
                            text::SIDE_WHITE,
                            side(true),
                            trends.followed,
                            palette,
                        ))
                        .child(Self::shares(
                            "opening-black-plan",
                            text::SIDE_BLACK,
                            side(false),
                            trends.followed,
                            palette,
                        )),
                )
                .into_any_element(),
        )
    }

    fn themes_section(trends: &GameDbOpeningTrends, palette: &Palette) -> Option<AnyElement> {
        if trends.themes.is_empty() {
            return None;
        }
        let themes = trends.themes.iter().map(|found| {
            (
                kchess_ui_data::game_db_list::theme_name(found.theme)
                    .text()
                    .to_string(),
                found.games,
            )
        });
        Some(
            v_flex()
                .gap(space::S)
                .child(widgets::heading(
                    text::analysis::WHAT_THE_GAMES_BECOME,
                    palette,
                ))
                .child(Self::shares(
                    "opening-theme",
                    SharedString::default(),
                    themes,
                    trends.followed,
                    palette,
                ))
                .into_any_element(),
        )
    }

    fn trend_sections(&self, palette: &Palette) -> Vec<AnyElement> {
        let Some(trends) = &self.trends else {
            return match self.following.error() {
                Some(error) => vec![
                    div()
                        .text_color(palette.error)
                        .child(error.clone())
                        .into_any_element(),
                ],
                None => vec![
                    widgets::loading(text::analysis::READING_THE_DATABASES, palette)
                        .into_any_element(),
                ],
            };
        };
        let mut sections = Vec::new();
        if trends.years.len() > 1 {
            sections.push(
                v_flex()
                    .gap(space::S)
                    .child(widgets::heading(text::analysis::GAMES_BY_YEAR, palette))
                    .child(self.chart.clone())
                    .into_any_element(),
            );
        }
        if !trends.ratings.is_empty() {
            let bands = trends
                .ratings
                .iter()
                .enumerate()
                .map(|(index, band)| Self::band_row(index, band, palette));
            sections.push(
                v_flex()
                    .gap(space::S_NUDGE)
                    .child(widgets::heading(text::analysis::RESULTS_BY_RATING, palette))
                    .children(bands)
                    .into_any_element(),
            );
        }
        sections.extend(Self::plans_section(trends, palette));
        sections.extend(Self::themes_section(trends, palette));
        if !trends.first.is_empty() {
            let first = trends.first.iter().enumerate().map(|(index, found)| {
                game_row(("opening-first", index), found, 0, palette).test_support()
            });
            sections.push(
                v_flex()
                    .gap(space::XXS)
                    .child(widgets::heading(text::analysis::FIRST_PLAYED, palette))
                    .children(first)
                    .into_any_element(),
            );
        }
        sections
    }

    fn play(&self, line: &GameDbOpeningLine, window: &mut Window, cx: &mut App) {
        let ucis: Vec<String> = line.moves.iter().map(|m| m.uci.clone()).collect();
        window.close_dialog(cx);
        self.page
            .update(cx, |page, cx| {
                page.play_line(&ucis, ucis.len().saturating_sub(1), cx)
            })
            .ok();
    }

    fn line_row(
        &self,
        index: usize,
        line: &GameDbOpeningLine,
        cx: &mut Context<Self>,
        palette: &Palette,
    ) -> impl IntoElement + use<> {
        let text = line_text(&self.fen, line);
        let games = line.white + line.draws + line.black;
        let chosen = line.clone();
        h_flex()
            .id(("opening-line", index))
            .test_support()
            .role(Role::Button)
            .keyboard_focus(palette.primary)
            .aria_label(text::analysis::play_3(&text))
            .gap(space::M)
            .px(space::S)
            .py(space::S_NUDGE)
            .rounded(radii::BOX)
            .text_size(font::BODY)
            .cursor_pointer()
            .pressable(palette)
            .on_click(cx.listener(move |this, _, window, cx| this.play(&chosen, window, cx)))
            .child(div().flex_1().min_w_0().child(text))
            .child(
                div()
                    .w(px(56.))
                    .flex_none()
                    .text_align_end()
                    .text_size(font::SMALL)
                    .text_color(palette.text_muted)
                    .child(widgets::format_count(games as f64)),
            )
            .child(
                div()
                    .w(px(140.))
                    .flex_none()
                    .flex()
                    .child(kchess_ui_explorer::result_bar(
                        &results(line.white, line.draws, line.black),
                        20,
                        palette,
                    )),
            )
    }
}

pub(super) fn game_row(
    id: (&'static str, usize),
    found: &GameDbFoundGame,
    ply: usize,
    palette: &Palette,
) -> Stateful<Div> {
    let game = &found.game;
    let player = |name: &str, elo: Option<u32>| match elo {
        Some(elo) => format!("{name} {elo}"),
        None => name.to_string(),
    };
    let detail = [
        game.event.clone(),
        game.date
            .as_deref()
            .map(|date| date.chars().take(4).collect()),
    ]
    .into_iter()
    .flatten()
    .collect::<Vec<String>>()
    .join(" · ");
    let (database, row) = (found.database.clone(), game.clone());
    h_flex()
        .id(id)
        .role(Role::Button)
        .keyboard_focus(palette.primary)
        .aria_label(text::analysis::against(
            &game.white,
            &game.black,
            &game.result,
        ))
        .gap(space::M)
        .px(space::S)
        .py(space::S_NUDGE)
        .rounded(radii::BOX)
        .text_size(font::SMALL)
        .cursor_pointer()
        .pressable(palette)
        .on_click(move |_, window, cx| {
            window.close_dialog(cx);
            kchess_ui_board::analysis::open_database_game_at(
                ply,
                database.clone(),
                row.id,
                (row.white.clone(), row.black.clone()),
                window,
                cx,
            );
        })
        .child(div().flex_1().min_w_0().truncate().child(format!(
            "{} – {}",
            player(&game.white, game.white_elo),
            player(&game.black, game.black_elo)
        )))
        .child(div().flex_none().child(game.result.as_str()))
        .child(
            div()
                .w(px(180.))
                .flex_none()
                .truncate()
                .text_color(palette.text_muted)
                .child(detail),
        )
}

impl Render for OpeningReport {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let palette = *cx.global::<Palette>();
        let Some(report) = self.report.clone() else {
            let body = match self.loading.error() {
                Some(error) => div()
                    .text_color(palette.error)
                    .child(error.clone())
                    .into_any_element(),
                None => widgets::loading(text::analysis::READING_THE_DATABASES, &palette)
                    .into_any_element(),
            };
            return v_flex().child(body);
        };
        let games = report.white + report.draws + report.black;
        if games == 0 {
            return v_flex().child(widgets::empty_state(
                icon("database"),
                text::analysis::NO_GAMES_REACHED_THIS_POSITION,
                text::analysis::THE_REPORT_COUNTS_THE_GAMES_IN,
                &palette,
            ));
        }
        let summary = text::games_count(text::Count::of(games as f64));
        let lines: Vec<AnyElement> = report
            .lines
            .iter()
            .enumerate()
            .map(|(index, line)| self.line_row(index, line, cx, &palette).into_any_element())
            .collect();
        let best: Vec<AnyElement> = report
            .best
            .iter()
            .enumerate()
            .map(|(index, found)| {
                game_row(("opening-best", index), found, 0, &palette)
                    .test_support()
                    .into_any_element()
            })
            .collect();
        v_flex()
            .gap(space::L)
            .child(
                h_flex()
                    .gap(space::M)
                    .child(
                        div()
                            .id("opening-games")
                            .test_support()
                            .aria_label(summary.clone())
                            .text_size(font::BODY)
                            .text_color(palette.text_muted)
                            .child(summary),
                    )
                    .child(div().flex_1().flex().child(kchess_ui_explorer::result_bar(
                        &results(report.white, report.draws, report.black),
                        8,
                        &palette,
                    ))),
            )
            .child(
                v_flex()
                    .gap(space::XXS)
                    .child(widgets::heading(text::analysis::MAIN_LINES, &palette))
                    .children(lines),
            )
            .when(!best.is_empty(), |body| {
                body.child(
                    v_flex()
                        .gap(space::XXS)
                        .child(widgets::heading(text::analysis::STRONGEST_GAMES, &palette))
                        .children(best),
                )
            })
            .children(self.trend_sections(&palette))
    }
}

#[cfg(test)]
mod tests {
    use super::{every_year, line_text};
    use kchess_contracts::types::NoveltyMove;
    use kchess_contracts::types::{GameDbOpeningLine, GameDbTally, GameDbYear};

    #[test]
    fn a_year_without_games_is_still_a_year() {
        let year = |year, white| GameDbYear {
            year,
            tally: GameDbTally {
                white,
                ..GameDbTally::default()
            },
        };
        assert_eq!(
            every_year(&[year(1999, 2), year(2002, 5)]),
            [(1999, 2), (2000, 0), (2001, 0), (2002, 5)]
        );
        assert!(every_year(&[]).is_empty());
    }

    #[test]
    fn a_main_line_reads_with_its_move_numbers() {
        let line = |ucis: &[&str]| GameDbOpeningLine {
            moves: ucis
                .iter()
                .map(|uci| NoveltyMove {
                    san: String::new(),
                    uci: uci.to_string(),
                    games: 1,
                })
                .collect(),
            white: 1,
            draws: 0,
            black: 0,
        };
        let start = "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1";
        assert_eq!(
            line_text(start, &line(&["e2e4", "e7e5", "g1f3"])),
            "1. e4 e5 2. Nf3"
        );
        let black = "rnbqkbnr/pppppppp/8/8/4P3/8/PPPP1PPP/RNBQKBNR b KQkq - 0 1";
        assert_eq!(line_text(black, &line(&["c7c5", "g1f3"])), "1… c5 2. Nf3");
    }
}
