use gpui_kit::base::TestSupportExt as _;
use gpui_kit::component::button::Button;
use gpui_kit::component::{Sizable as _, WindowExt as _, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use kchess_contracts::calls;
use kchess_contracts::check::{DatabaseId, PlayerName};
use kchess_contracts::types::{GameDbPlayerReport, GameDbRecord, GameDbRow, GameDbSideReport};
use kchess_ui::chart::{ChartPoint, LineChart};
use kchess_ui::dialog_size::DialogSize;
use kchess_ui::direction::LogicalEdges as _;
use kchess_ui::direction::h_flex;
use kchess_ui::icon;
use kchess_ui::space;
use kchess_ui::text;
use kchess_ui::theme::font;

use crate::DatabasePage;
use crate::core::AppCore;
use crate::loading::Loading;
use crate::style::StyleReport;
use crate::theme::{Palette, radii};
use crate::widgets::{self, KeyboardFocus as _, Pressable as _};

pub(crate) fn record_text(record: &GameDbRecord) -> String {
    let parts = [
        (text::database::WON, record.wins),
        (text::database::DRAWN, record.draws),
        (text::database::LOST, record.losses),
    ]
    .map(|(label, count)| format!("{label} {count}"))
    .join(" · ");
    match score(record) {
        Some(score) => format!("{parts} · {score}%"),
        None => parts,
    }
}

pub(crate) fn score(record: &GameDbRecord) -> Option<u32> {
    let decided = record.wins + record.draws + record.losses;
    (decided > 0).then(|| {
        ((record.wins as f64 + record.draws as f64 / 2.) * 100. / decided as f64).round() as u32
    })
}

fn years(report: &GameDbPlayerReport) -> Option<String> {
    match (report.first_year, report.last_year) {
        (Some(first), Some(last)) if first != last => Some(format!("{first}–{last}")),
        (Some(year), _) | (_, Some(year)) => Some(year.to_string()),
        _ => None,
    }
}

pub(crate) fn open(
    page: WeakEntity<DatabasePage>,
    database: String,
    name: String,
    window: &mut Window,
    cx: &mut App,
) {
    let title = SharedString::from(name.clone());
    let report = cx.new(|cx| PlayerReport::new(page, database, name, cx));
    widgets::open_dialog(window, cx, move |dialog, _, _| {
        dialog
            .title(title.clone())
            .w(DialogSize::Large)
            .child(report.clone())
    });
}

pub(crate) struct PlayerReport {
    page: WeakEntity<DatabasePage>,
    database: String,
    name: String,
    report: Option<GameDbPlayerReport>,
    loading: Loading,
    chart: Entity<LineChart>,
    style: Entity<StyleReport>,
}

impl PlayerReport {
    fn new(
        page: WeakEntity<DatabasePage>,
        database: String,
        name: String,
        cx: &mut Context<Self>,
    ) -> Self {
        let chart = cx.new(|_| LineChart::new(px(140.), |rating| format!("{}", rating.round())));
        let style = cx.new(|cx| StyleReport::new(page.clone(), database.clone(), name.clone(), cx));
        let mut this = PlayerReport {
            page,
            database: database.clone(),
            name: name.clone(),
            report: None,
            loading: Loading::default(),
            chart,
            style,
        };
        let request = cx.global::<AppCore>().lookup(calls::build(|| {
            Ok(calls::GameDbPlayer {
                database: DatabaseId::new(database)?,
                name: PlayerName::new(name)?,
            })
        }));
        this.loading.load(
            cx,
            "database",
            |this| &mut this.loading,
            request,
            |this, answer, cx| {
                let report = answer.ok();
                if let Some(report) = &report {
                    this.chart_ratings(report, cx);
                }
                this.report = report;
            },
        );
        this
    }

    fn chart_ratings(&self, report: &GameDbPlayerReport, cx: &mut Context<Self>) {
        let points: Vec<ChartPoint> = report
            .ratings
            .iter()
            .map(|point| {
                let month = point.month.clamp(1, 12) as i8;
                let label = i16::try_from(point.year)
                    .ok()
                    .and_then(|year| {
                        kchess_ui::dates::month_format(
                            year,
                            month,
                            kchess_ui::locale::Form::MonthYear,
                        )
                    })
                    .unwrap_or_default();
                ChartPoint {
                    value: f64::from(point.rating),
                    short: label.clone().into(),
                    long: label.into(),
                }
            })
            .collect();
        let domain =
            kchess_ui_data::rating_history::rating_domain(points.iter().map(|point| point.value));
        let summary = match (report.ratings.first(), report.ratings.last()) {
            (Some(first), Some(last)) => text::database::rating_from_in_to_in(
                first.rating,
                first.year,
                last.rating,
                last.year,
            ),
            _ => String::new(),
        };
        self.chart
            .update(cx, |chart, cx| chart.set(points, domain, summary, cx));
    }

    fn show_games(&self, window: &mut Window, cx: &mut App) {
        let (database, name) = (self.database.clone(), self.name.clone());
        window.close_dialog(cx);
        self.page
            .update(cx, |page, cx| {
                page.show_database(database, name, window, cx)
            })
            .ok();
    }

    fn open_game(&self, row: GameDbRow, window: &mut Window, cx: &mut App) {
        window.close_dialog(cx);
        self.page
            .update(cx, |page, cx| page.open_game(&row, window, cx))
            .ok();
    }

    fn side(
        id: &'static str,
        title: &'static str,
        side: &GameDbSideReport,
        palette: &Palette,
    ) -> Div {
        let muted = palette.text_muted;
        let openings = side.openings.iter().enumerate().map(|(index, opening)| {
            let score = score(&opening.record)
                .map(|score| format!("{score}%"))
                .unwrap_or_default();
            let said = format!(
                "{}, {}, {}",
                opening.name,
                text::games_count(text::Count::of(opening.record.games as f64)),
                record_text(&opening.record)
            );
            h_flex()
                .id((id, index))
                .test_support()
                .aria_label(said)
                .gap(space::S)
                .text_size(font::SMALL)
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        .child(opening.name.clone()),
                )
                .child(
                    div()
                        .w(px(40.))
                        .flex_none()
                        .text_align_end()
                        .text_color(muted)
                        .child(opening.record.games.to_string()),
                )
                .child(div().w(px(40.)).flex_none().text_align_end().child(score))
        });
        v_flex()
            .flex_1()
            .min_w(px(240.))
            .gap(space::S_NUDGE)
            .child(widgets::heading(title, palette))
            .child(
                div()
                    .id(SharedString::new_static(id))
                    .test_support()
                    .aria_label(format!(
                        "{title}: {}",
                        text::games_count(text::Count::of(side.record.games as f64))
                    ))
                    .text_size(font::SMALL)
                    .text_color(muted)
                    .child(format!(
                        "{} · {}",
                        text::games_count(text::Count::of(side.record.games as f64)),
                        record_text(&side.record)
                    )),
            )
            .children(openings)
    }

    fn best(&self, report: &GameDbPlayerReport, cx: &mut Context<Self>, palette: &Palette) -> Div {
        let rows = report.best.iter().enumerate().map(|(index, row)| {
            let white = row.white == report.name;
            let (opponent, rating) = if white {
                (&row.black, row.black_elo)
            } else {
                (&row.white, row.white_elo)
            };
            let detail = [
                rating.map(|rating| rating.to_string()),
                row.event.clone(),
                row.date
                    .as_deref()
                    .map(|date| date.chars().take(4).collect()),
            ]
            .into_iter()
            .flatten()
            .collect::<Vec<String>>()
            .join(" · ");
            let chosen = row.clone();
            h_flex()
                .id(("report-best", index))
                .test_support()
                .role(Role::Button)
                .keyboard_focus(palette.primary)
                .aria_label(text::database::won_against(opponent))
                .gap(space::S)
                .px(space::S)
                .py(space::S_NUDGE)
                .rounded(radii::BOX)
                .text_size(font::SMALL)
                .cursor_pointer()
                .pressable(palette)
                .on_click(cx.listener(move |this, _, window, cx| {
                    this.open_game(chosen.clone(), window, cx)
                }))
                .child(div().flex_none().child(if white { "1-0" } else { "0-1" }))
                .child(div().flex_none().child(opponent.clone()))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        .text_color(palette.text_muted)
                        .child(detail),
                )
        });
        v_flex()
            .gap(space::XXS)
            .child(widgets::heading(text::database::BEST_WINS, palette))
            .children(rows)
    }
}

impl Render for PlayerReport {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let palette = *cx.global::<Palette>();
        let Some(report) = self.report.clone() else {
            let body = match self.loading.error() {
                Some(error) => div()
                    .text_color(palette.error)
                    .child(error.clone())
                    .into_any_element(),
                None => widgets::loading(text::database::READING_THEIR_GAMES, &palette)
                    .into_any_element(),
            };
            return v_flex().gap(space::M).child(body);
        };
        let games = report.white.record.games + report.black.record.games;
        let summary = [
            Some(text::games_count(text::Count::of(games as f64))),
            years(&report),
            report
                .ratings
                .last()
                .map(|last| text::database::rated(last.rating)),
            report
                .ratings
                .iter()
                .map(|point| point.rating)
                .max()
                .filter(|_| report.ratings.len() > 1)
                .map(text::database::peak),
        ]
        .into_iter()
        .flatten()
        .collect::<Vec<String>>()
        .join(" · ");
        v_flex()
            .gap(space::L)
            .child(
                h_flex()
                    .gap(space::M)
                    .child(
                        div()
                            .id("report-summary")
                            .test_support()
                            .aria_label(summary.clone())
                            .flex_1()
                            .text_size(font::BODY)
                            .text_color(palette.text_muted)
                            .child(summary),
                    )
                    .child(
                        Button::new("report-games")
                            .outline()
                            .small()
                            .icon(icon("search"))
                            .label(text::database::SHOW_GAMES)
                            .on_click(
                                cx.listener(|this, _, window, cx| this.show_games(window, cx)),
                            ),
                    ),
            )
            .when(report.ratings.len() > 1, |body| {
                body.child(self.chart.clone())
            })
            .child(
                h_flex()
                    .flex_wrap()
                    .items_start()
                    .gap(space::XXL)
                    .child(Self::side(
                        "report-white",
                        text::database::AS_WHITE.as_str(),
                        &report.white,
                        &palette,
                    ))
                    .child(Self::side(
                        "report-black",
                        text::database::AS_BLACK.as_str(),
                        &report.black,
                        &palette,
                    )),
            )
            .when(!report.best.is_empty(), |body| {
                body.child(self.best(&report, cx, &palette))
            })
            .child(self.style.clone())
    }
}
