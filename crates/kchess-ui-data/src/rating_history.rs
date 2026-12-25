use kchess_ui::locale::Form;
use kchess_ui::space;
use kchess_ui::text;
use kchess_ui::theme::font;
use std::rc::Rc;

use gpui_kit::component::select::{Select, SelectEvent, SelectState};
use gpui_kit::component::{Sizable as _, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use kchess_ui::direction::h_flex;

use crate::chart::{ChartPoint, LineChart};
use crate::theme::Palette;
use crate::widgets::{self, Choice};
use kchess_contracts::types::RatingSeries;
use kchess_domain::records::ratings::merge_rating_series;
use kchess_ui::icon;

const MODES: [(&str, text::Message); 6] = [
    ("bullet", text::SPEED_BULLET),
    ("blitz", text::SPEED_BLITZ),
    ("rapid", text::SPEED_RAPID),
    ("classical", text::SPEED_CLASSICAL),
    ("correspondence", text::SPEED_CORRESPONDENCE),
    ("puzzle", text::data::PUZZLE),
];
const ALL_TIME: &str = "all";
const RANGES: [&str; 6] = ["1M", "3M", "6M", "YTD", "1Y", ALL_TIME];

fn range_label(range: &str) -> String {
    if range == ALL_TIME {
        text::data::ALL.to_string()
    } else {
        range.to_string()
    }
}

pub const DAY_MS: f64 = 86_400_000.;
const RATING_PAD: f64 = 15.;
const YEARS_SPAN_MS: f64 = 400. * DAY_MS;

pub fn chart_dates(first: f64, last: f64) -> impl Fn(f64) -> (SharedString, SharedString) {
    let years = last - first > YEARS_SPAN_MS;
    move |millis| {
        let format = |form| crate::dates::utc_format(millis, form).unwrap_or_default();
        (
            format(if years {
                Form::MonthYear
            } else {
                Form::MonthDay
            })
            .into(),
            format(Form::Date).into(),
        )
    }
}

pub fn rating_domain(ratings: impl Iterator<Item = f64>) -> (f64, f64) {
    let (low, high) = ratings.fold((f64::MAX, f64::MIN), |(low, high), rating| {
        (low.min(rating), high.max(rating))
    });
    if low > high {
        (0., 1.)
    } else {
        (low - RATING_PAD, high + RATING_PAD)
    }
}

pub type Retry = Rc<dyn Fn(&mut Window, &mut App)>;

pub struct RatingHistory {
    official: Vec<RatingSeries>,
    fallback: Vec<RatingSeries>,
    mode: String,
    range: &'static str,
    chart: Entity<LineChart>,
    range_select: Entity<SelectState<Vec<Choice>>>,
    games_hint: SharedString,
    _subscriptions: Vec<Subscription>,
}

fn point_of(&[year, month0, day, rating]: &[i64; 4]) -> Option<(f64, f64)> {
    let date = jiff::civil::Date::new(
        i16::try_from(year).ok()?,
        i8::try_from(month0 + 1).ok()?,
        i8::try_from(day).ok()?,
    )
    .ok()?;
    Some((utc_midnight_millis(date)?, rating as f64))
}

fn utc_midnight_millis(date: jiff::civil::Date) -> Option<f64> {
    let start = date.to_zoned_datetime(jiff::tz::TimeZone::UTC).ok()?;
    Some(start.timestamp().as_millisecond() as f64)
}

pub fn series_points(series: &RatingSeries) -> Vec<(f64, f64)> {
    series.points.iter().filter_map(point_of).collect()
}

fn points_of(history: &[RatingSeries], mode: &str) -> Vec<(f64, f64)> {
    history
        .iter()
        .find(|series| series.key() == mode)
        .map(series_points)
        .unwrap_or_default()
}

pub fn has_points(history: &[RatingSeries]) -> bool {
    history.iter().any(|series| !series.points.is_empty())
}

fn range_start(range: &str, now: jiff::Timestamp) -> f64 {
    let days = match range {
        "1M" => 30.,
        "3M" => 90.,
        "6M" => 180.,
        "1Y" => 365.,
        "YTD" => {
            let year = now.to_zoned_datetime(jiff::tz::TimeZone::UTC).year();
            return jiff::civil::Date::new(year, 1, 1)
                .ok()
                .and_then(utc_midnight_millis)
                .unwrap_or(0.);
        }
        _ => return 0.,
    };
    now.as_millisecond() as f64 - days * DAY_MS
}

fn choices(items: impl IntoIterator<Item = (String, String)>) -> Vec<Choice> {
    items
        .into_iter()
        .map(|(value, label)| Choice::new(value, label))
        .collect()
}

impl RatingHistory {
    pub fn new(
        games_hint: impl Into<SharedString>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> RatingHistory {
        let range_select = cx.new(|cx| {
            kchess_ui::relabel::select(
                |_| choices(RANGES.map(|range| (range.to_string(), range_label(range)))),
                None,
                window,
                cx,
            )
        });
        range_select.update(cx, |state, cx| {
            state.set_selected_value(&SharedString::from(ALL_TIME), window, cx)
        });
        let subscriptions = vec![cx.subscribe(
            &range_select,
            |this, _, event: &SelectEvent<Vec<Choice>>, cx| {
                if let SelectEvent::Confirm(Some(value)) = event {
                    this.range = RANGES
                        .iter()
                        .find(|range| **range == value.as_ref())
                        .copied()
                        .unwrap_or(ALL_TIME);
                    this.draw(cx);
                }
            },
        )];
        RatingHistory {
            official: Vec::new(),
            fallback: Vec::new(),
            mode: "blitz".into(),
            range: ALL_TIME,
            chart: cx.new(|_| LineChart::new(CHART_HEIGHT, |rating| format!("{}", rating.round()))),
            range_select,
            games_hint: games_hint.into(),
            _subscriptions: subscriptions,
        }
    }

    pub fn show_mode(&mut self, mode: &str, cx: &mut Context<Self>) {
        self.mode = mode.to_string();
        self.draw(cx);
    }

    pub fn set_games_hint(&mut self, hint: impl Into<SharedString>, cx: &mut Context<Self>) {
        self.games_hint = hint.into();
        cx.notify();
    }

    pub fn mode(&self) -> &str {
        &self.mode
    }

    pub fn set(
        &mut self,
        official: Vec<RatingSeries>,
        fallback: Vec<RatingSeries>,
        cx: &mut Context<Self>,
    ) {
        self.official = official;
        self.fallback = fallback;
        self.draw(cx);
    }

    pub fn set_official(&mut self, official: Vec<RatingSeries>, cx: &mut Context<Self>) {
        self.official = official;
        self.draw(cx);
    }

    pub fn set_fallback(&mut self, fallback: Vec<RatingSeries>, cx: &mut Context<Self>) {
        self.fallback = fallback;
        self.draw(cx);
    }

    fn history(&self) -> Vec<RatingSeries> {
        merge_rating_series(&self.official, &self.fallback)
    }

    fn chart_from_games(&self) -> bool {
        points_of(&self.official, &self.mode).is_empty()
            && !points_of(&self.history(), &self.mode).is_empty()
    }

    fn draw(&mut self, cx: &mut Context<Self>) {
        let history = self.history();
        if points_of(&history, &self.mode).is_empty()
            && let Some(mode) = MODES
                .iter()
                .map(|(mode, _)| *mode)
                .find(|mode| !points_of(&history, mode).is_empty())
        {
            self.mode = mode.to_string();
        }
        let start = range_start(self.range, jiff::Timestamp::now());
        let points: Vec<(f64, f64)> = points_of(&history, &self.mode)
            .into_iter()
            .filter(|(date, _)| *date >= start)
            .collect();
        let dates = chart_dates(
            points.first().map_or(0., |point| point.0),
            points.last().map_or(0., |point| point.0),
        );
        let chart_points: Vec<ChartPoint> = points
            .iter()
            .map(|(date, rating)| {
                let (short, long) = dates(*date);
                ChartPoint {
                    value: *rating,
                    short,
                    long,
                }
            })
            .collect();
        let domain = rating_domain(points.iter().map(|point| point.1));
        let (low, high) = points
            .iter()
            .fold((f64::MAX, f64::MIN), |(low, high), (_, rating)| {
                (low.min(*rating), high.max(*rating))
            });
        let label = MODES
            .iter()
            .find(|(mode, _)| *mode == self.mode)
            .map_or(self.mode.clone(), |(_, label)| label.to_string());
        let summary = text::data::rating_history_from_to(&label, &low.round(), &high.round());
        self.chart
            .update(cx, |chart, cx| chart.set(chart_points, domain, summary, cx));
        cx.notify();
    }

    fn values(&self) -> Vec<f64> {
        let start = range_start(self.range, jiff::Timestamp::now());
        points_of(&self.history(), &self.mode)
            .into_iter()
            .filter(|(date, _)| *date >= start)
            .map(|(_, rating)| rating)
            .collect()
    }
}

impl RatingHistory {
    fn mode_label(&self) -> String {
        MODES
            .iter()
            .find(|(value, _)| *value == self.mode)
            .map_or(String::new(), |(_, label)| label.to_string())
    }
}

impl Render for RatingHistory {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let palette = *cx.global::<Palette>();
        let values = self.values();
        let change = (values.len() >= 2).then(|| values[values.len() - 1] - values[0]);
        v_flex()
            .id("rating-history")
            .test_support()
            .gap(space::S)
            .child(
                h_flex()
                    .justify_between()
                    .flex_wrap()
                    .gap(space::S)
                    .child(
                        v_flex()
                            .child(widgets::heading(
                                text::data::rating_history_2(self.mode_label()),
                                &palette,
                            ))
                            .child(
                                h_flex()
                                    .h(px(18.))
                                    .gap(space::XS)
                                    .text_size(font::SMALL)
                                    .text_color(palette.text_muted)
                                    .children(change.into_iter().flat_map(|change| {
                                        change_line(change, values[values.len() - 1], &palette)
                                    })),
                            ),
                    )
                    .child(
                        div()
                            .w(widgets::small_select_width(
                                &range_label(self.range),
                                window,
                            ))
                            .child(
                                Select::new(&self.range_select)
                                    .small()
                                    .accessibility_label(text::data::PERIOD),
                            ),
                    ),
            )
            .child(
                div()
                    .id("rating-history-area")
                    .test_support()
                    .h(CHART_HEIGHT)
                    .flex()
                    .items_center()
                    .justify_center()
                    .map(|area| {
                        if values.len() >= 2 {
                            area.child(self.chart.clone())
                        } else {
                            area.child(widgets::empty_state(
                                icon("chart-line"),
                                text::data::NO_RATING_POINTS,
                                text::data::TRY_ANOTHER_MODE_OR_DATE_RANGE,
                                &palette,
                            ))
                        }
                    }),
            )
            .when(values.len() >= 2 && self.chart_from_games(), |card| {
                card.child(widgets::hint(self.games_hint.clone(), &palette))
            })
    }
}

const CHART_HEIGHT: Pixels = px(240.);

fn change_line(change: f64, now: f64, palette: &Palette) -> [AnyElement; 3] {
    [
        div().child(text::data::rating_now(&now)).into_any_element(),
        div()
            .text_color(if change >= 0. {
                palette.success
            } else {
                palette.error
            })
            .child(if change >= 0. {
                format!("+{change}")
            } else {
                format!("{change}")
            })
            .into_any_element(),
        div().child(text::data::OVER_RANGE).into_any_element(),
    ]
}

#[cfg(test)]
mod tests {
    use super::point_of;

    #[test]
    fn lichess_points_are_utc_days_with_months_from_zero() {
        let (date, rating) = point_of(&[2026, 0, 5, 1712]).unwrap();
        assert_eq!(rating, 1712.);
        assert_eq!(
            jiff::Timestamp::from_millisecond(date as i64)
                .unwrap()
                .to_zoned_datetime(jiff::tz::TimeZone::UTC)
                .date()
                .to_string(),
            "2026-01-05"
        );
        assert!(point_of(&[2026, 12, 5, 1712]).is_none());
    }
}
