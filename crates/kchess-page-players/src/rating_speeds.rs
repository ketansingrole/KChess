use kchess_ui::space;
use kchess_ui::text;
use kchess_ui::theme::font;
use std::collections::HashSet;

use gpui_kit::component::v_flex;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use kchess_ui::direction::h_flex;
use std::collections::BTreeMap;

use kchess_contracts::types::{RatingSeries, UserPerf};

use kchess_domain::records::ratings::{merge_rating_series, rating_display_name};
use kchess_ui::chart::{ChartDate, LineChart, Series};
use kchess_ui::theme::{Palette, radii};
use kchess_ui_board::widgets;
use kchess_ui_board::widgets::KeyboardFocus as _;
use kchess_ui_board::widgets::Pressable as _;
use kchess_ui_data::rating_history::{
    DAY_MS, Retry, chart_dates, has_points, rating_domain, series_points,
};

const FIXED_SLOT_KEYS: [&str; 7] = [
    "bullet",
    "blitz",
    "rapid",
    "classical",
    "correspondence",
    "ultraBullet",
    "chess960",
];
const VARIANT_SLOT: usize = 8;

pub(crate) struct Wording {
    ranges: &'static [(text::Message, f64)],
    none: text::Message,
    too_few: text::Message,
}

const LICHESS: Wording = Wording {
    ranges: &[
        (text::Message::verbatim("1M"), 31.),
        (text::Message::verbatim("3M"), 92.),
        (text::Message::verbatim("1Y"), 366.),
        (text::players::ALL, 0.),
    ],
    none: text::players::NO_RATED_GAMES_YET,
    too_few: text::players::NOT_ENOUGH_RATED_GAMES_IN_THIS,
};

const FIDE: Wording = Wording {
    ranges: &[
        (text::Message::verbatim("1Y"), 366.),
        (text::Message::verbatim("5Y"), 1827.),
        (text::players::ALL, 0.),
    ],
    none: text::players::NO_FIDE_RATINGS_YET,
    too_few: text::players::NOT_ENOUGH_RATINGS_IN_THIS_RANGE,
};

fn slot_key(key: &str) -> &str {
    if key.eq_ignore_ascii_case("standard") {
        "classical"
    } else {
        key
    }
}

fn slot_color(slot: usize, dark: bool) -> Hsla {
    kchess_ui::theme::categorical(slot, dark)
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Speed {
    pub key: String,
    pub name: String,
    pub slot: usize,
    pub points: Vec<(f64, f64)>,
}

pub(crate) fn speeds(history: &[RatingSeries]) -> Vec<Speed> {
    let with_points: Vec<Speed> = history
        .iter()
        .filter(|series| !series.name.is_empty() && !series.is_puzzles())
        .filter_map(|series| {
            let points = series_points(series);
            (!points.is_empty()).then(|| Speed {
                key: series.key(),
                name: rating_display_name(&series.name),
                slot: 0,
                points,
            })
        })
        .collect();
    let mut chosen: Vec<Speed> = with_points
        .iter()
        .filter_map(|speed| {
            let index = FIXED_SLOT_KEYS
                .iter()
                .position(|key| *key == slot_key(&speed.key))?;
            Some(Speed {
                slot: index + 1,
                ..speed.clone()
            })
        })
        .collect();
    if let Some(variant) = with_points
        .iter()
        .filter(|speed| !FIXED_SLOT_KEYS.contains(&slot_key(&speed.key)))
        .max_by_key(|speed| speed.points.len())
    {
        chosen.push(Speed {
            slot: VARIANT_SLOT,
            ..variant.clone()
        });
    }
    chosen.sort_by_key(|speed| speed.slot);
    chosen
}

pub(crate) fn rows(shown: &[&Speed], since: f64) -> Vec<(f64, Vec<Option<f64>>)> {
    let mut dates: Vec<f64> = shown
        .iter()
        .flat_map(|speed| speed.points.iter().map(|(date, _)| *date))
        .collect();
    dates.sort_by(f64::total_cmp);
    dates.dedup();
    let mut cursors = vec![0; shown.len()];
    let mut last: Vec<Option<f64>> = vec![None; shown.len()];
    let all: Vec<(f64, Vec<Option<f64>>)> = dates
        .into_iter()
        .map(|date| {
            for (index, speed) in shown.iter().enumerate() {
                while let Some((at, rating)) = speed.points.get(cursors[index]) {
                    if *at > date {
                        break;
                    }
                    last[index] = Some(*rating);
                    cursors[index] += 1;
                }
            }
            (date, last.clone())
        })
        .collect();
    if since <= 0. {
        return all;
    }
    let before = all.iter().rfind(|(date, _)| *date < since).cloned();
    let inside = all.into_iter().filter(|(date, _)| *date >= since);
    before
        .map(|(_, values)| (since, values))
        .into_iter()
        .chain(inside)
        .collect()
}

pub(crate) struct RatingSpeeds {
    official: Vec<RatingSeries>,
    fallback: Vec<RatingSeries>,
    current: BTreeMap<String, UserPerf>,
    hidden: HashSet<String>,
    range: text::Message,
    chart: Entity<LineChart>,
    games_hint: SharedString,
    withheld: Option<(SharedString, Retry)>,
    loaded: bool,
    wording: &'static Wording,
}

const CHART_HEIGHT: Pixels = px(260.);

impl RatingSpeeds {
    pub(crate) fn new(games_hint: impl Into<SharedString>, cx: &mut Context<Self>) -> RatingSpeeds {
        RatingSpeeds::with(games_hint, &LICHESS, cx)
    }

    pub(crate) fn fide(cx: &mut Context<Self>) -> RatingSpeeds {
        RatingSpeeds::with("", &FIDE, cx)
    }

    fn with(
        games_hint: impl Into<SharedString>,
        wording: &'static Wording,
        cx: &mut Context<Self>,
    ) -> RatingSpeeds {
        RatingSpeeds {
            official: Vec::new(),
            fallback: Vec::new(),
            current: BTreeMap::new(),
            hidden: HashSet::new(),
            range: text::players::ALL,
            wording,
            chart: cx.new(|_| LineChart::new(CHART_HEIGHT, |rating| format!("{}", rating.round()))),
            games_hint: games_hint.into(),
            withheld: None,
            loaded: false,
        }
    }

    pub(crate) fn set(
        &mut self,
        official: Vec<RatingSeries>,
        fallback: Vec<RatingSeries>,
        cx: &mut Context<Self>,
    ) {
        self.official = official;
        self.fallback = fallback;
        self.loaded = true;
        self.hidden.clear();
        self.draw(cx);
    }

    pub(crate) fn clear(&mut self, cx: &mut Context<Self>) {
        self.set(Vec::new(), Vec::new(), cx);
        self.loaded = false;
        self.withheld = None;
    }

    pub(crate) fn set_current(
        &mut self,
        current: BTreeMap<String, UserPerf>,
        cx: &mut Context<Self>,
    ) {
        self.current = current;
        cx.notify();
    }

    pub(crate) fn set_withheld(
        &mut self,
        withheld: Option<(SharedString, Retry)>,
        cx: &mut Context<Self>,
    ) {
        self.withheld = withheld;
        cx.notify();
    }

    fn history(&self) -> Vec<RatingSeries> {
        merge_rating_series(&self.official, &self.fallback)
    }

    fn since(&self) -> f64 {
        let days = self
            .wording
            .ranges
            .iter()
            .find(|(label, _)| *label == self.range)
            .map_or(0., |(_, days)| *days);
        if days == 0. {
            0.
        } else {
            kchess_games::now_ms() as f64 - days * DAY_MS
        }
    }

    fn toggle(&mut self, key: String, cx: &mut Context<Self>) {
        if !self.hidden.remove(&key) {
            self.hidden.insert(key);
        }
        self.draw(cx);
    }

    fn choose_range(&mut self, range: text::Message, cx: &mut Context<Self>) {
        self.range = range;
        self.draw(cx);
    }

    fn draw(&mut self, cx: &mut Context<Self>) {
        let all = speeds(&self.history());
        let shown: Vec<&Speed> = all
            .iter()
            .filter(|speed| !self.hidden.contains(&speed.key))
            .collect();
        let rows = rows(&shown, self.since());
        let (first, last) = (
            rows.first().map_or(0., |row| row.0),
            rows.last().map_or(0., |row| row.0),
        );
        let date = chart_dates(first, last);
        let dates = rows
            .iter()
            .map(|(millis, _)| {
                let (short, long) = date(*millis);
                ChartDate { short, long }
            })
            .collect();
        let dark = cx.global::<Palette>().dark;
        let series = shown
            .iter()
            .enumerate()
            .map(|(index, speed)| Series {
                name: speed.name.clone().into(),
                color: Some(slot_color(speed.slot, dark)),
                values: rows.iter().map(|(_, values)| values[index]).collect(),
                area: false,
            })
            .collect();
        let values = rows.iter().flat_map(|(_, values)| values.iter().flatten());
        let domain = rating_domain(values.copied());
        let summary = text::players::rating_history(
            shown
                .iter()
                .map(|speed| {
                    let last = speed.points.last().map(|point| point.1);
                    format!(
                        "{} {}",
                        speed.name,
                        last.map_or(String::new(), |r| r.to_string())
                    )
                })
                .collect::<Vec<_>>()
                .join(", "),
        );
        self.chart.update(cx, |chart, cx| {
            chart.set_series(dates, series, domain, summary, cx)
        });
        cx.notify();
    }

    fn chip(&self, speed: &Speed, cx: &mut Context<Self>, palette: &Palette) -> impl IntoElement {
        let hidden = self.hidden.contains(&speed.key);
        let current = self.current.get(&speed.key);
        let rating = current
            .and_then(|perf| perf.rating)
            .map(|rating| rating as f64)
            .or(speed.points.last().map(|point| point.1));
        let provisional = current.and_then(|perf| perf.prov) == Some(true);
        let progress = current
            .and_then(|perf| perf.prog)
            .filter(|change| *change != 0);
        let key = speed.key.clone();
        let color = slot_color(speed.slot, palette.dark);
        let action = if hidden {
            text::ACTIVITY_SHOW
        } else {
            text::players::HIDE
        };
        h_flex()
            .id(SharedString::from(format!("speed-{}", speed.key)))
            .test_support()
            .gap(space::S)
            .px(space::M)
            .py(space::XS)
            .rounded_full()
            .border_1()
            .border_color(palette.border)
            .bg(palette.bg)
            .text_size(font::BODY)
            .cursor_pointer()
            .when(hidden, |chip| {
                chip.opacity(kchess_ui::theme::fade::DISABLED)
            })
            .pressable_card(palette)
            .role(Role::Button)
            .keyboard_focus(palette.primary)
            .aria_label(speed.name.clone())
            .aria_toggled(if hidden {
                Toggled::False
            } else {
                Toggled::True
            })
            .tooltip({
                let text = SharedString::from(format!("{action} {}", speed.name));
                move |window, cx| {
                    gpui_kit::component::tooltip::Tooltip::new(text.clone()).build(window, cx)
                }
            })
            .on_click(cx.listener(move |this, _, _, cx| this.toggle(key.clone(), cx)))
            .child(div().size(px(10.)).rounded(radii::SMALL).map(|swatch| {
                if hidden {
                    swatch.border_1().border_color(palette.dimmed)
                } else {
                    swatch.bg(color)
                }
            }))
            .child(speed.name.clone())
            .children(rating.map(|rating| {
                div().font_weight(FontWeight::MEDIUM).child(format!(
                    "{}{}",
                    rating.round(),
                    if provisional { "?" } else { "" }
                ))
            }))
            .children(progress.map(|change| {
                div()
                    .text_size(font::SMALL)
                    .text_color(if change > 0 {
                        palette.success
                    } else {
                        palette.error
                    })
                    .child(if change > 0 {
                        format!("+{change}")
                    } else {
                        format!("{change}")
                    })
            }))
    }
}

impl RatingSpeeds {
    fn range_pills(&self, palette: &Palette, cx: &Context<Self>) -> impl IntoElement {
        let page = cx.entity().downgrade();
        let ranges_of = self.wording.ranges;
        widgets::pills(
            "speeds-range",
            ranges_of
                .iter()
                .map(|(label, _)| widgets::Pill {
                    icon: None,
                    label: (*label).into(),
                    badge: None,
                    disabled: false,
                })
                .collect(),
            ranges_of
                .iter()
                .position(|(label, _)| self.range == *label)
                .unwrap_or(ranges_of.len() - 1),
            move |index, _, cx| {
                page.update(cx, |this, cx| this.choose_range(ranges_of[index].0, cx))
                    .ok();
            },
            true,
            palette,
        )
    }
}

impl Render for RatingSpeeds {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let palette = *cx.global::<Palette>();
        let history = self.history();
        let all = speeds(&history);
        let shown = all
            .iter()
            .filter(|speed| !self.hidden.contains(&speed.key))
            .count();
        let enough = rows(
            &all.iter()
                .filter(|speed| !self.hidden.contains(&speed.key))
                .collect::<Vec<_>>(),
            self.since(),
        )
        .len()
            >= 2;
        let from_games = !has_points(&self.official) && has_points(&history);
        let chips: Vec<AnyElement> = all
            .iter()
            .map(|speed| self.chip(speed, cx, &palette).into_any_element())
            .collect();
        let ranges = self.range_pills(&palette, cx);
        let area = |child: AnyElement| {
            div()
                .id("rating-speeds-area")
                .test_support()
                .h(CHART_HEIGHT)
                .flex()
                .items_center()
                .justify_center()
                .text_size(font::BODY)
                .text_color(palette.text_muted)
                .child(child)
        };
        let empty = |text: SharedString| area(text.into_any_element());
        v_flex()
            .gap(space::M)
            .child(widgets::heading(text::players::RATING_HISTORY_2, &palette))
            .child(
                h_flex()
                    .flex_wrap()
                    .items_start()
                    .justify_between()
                    .gap(space::S)
                    .child(h_flex().flex_1().flex_wrap().gap(space::S).children(chips))
                    .child(ranges),
            )
            .map(|card| {
                if !self.loaded {
                    card.child(area(
                        widgets::loading(text::players::LOADING, &palette).into_any_element(),
                    ))
                } else if all.is_empty() {
                    card.child(match &self.withheld {
                        Some((text, retry)) => {
                            let retry = retry.clone();
                            area(
                                kchess_ui_board::widgets::retry_line(
                                    "rating-speeds-retry",
                                    text.clone(),
                                    palette.text_muted,
                                    move |_, window, cx| retry(window, cx),
                                )
                                .into_any_element(),
                            )
                        }
                        None => empty(self.wording.none.into()),
                    })
                } else if shown == 0 {
                    card.child(empty(text::players::PICK_A_SPEED_TO_SHOW.into()))
                } else if !enough {
                    card.child(empty(self.wording.too_few.into()))
                } else {
                    card.child(area(self.chart.clone().into_any_element()))
                        .when(from_games, |card| {
                            card.child(widgets::hint(self.games_hint.clone(), &palette))
                        })
                }
            })
    }
}

#[cfg(test)]
mod tests {
    use super::Speed;
    use super::rows;
    use super::speeds;
    use kchess_contracts::types::RatingSeries;

    fn speed(key: &str, points: &[(f64, f64)]) -> Speed {
        Speed {
            key: key.into(),
            name: key.into(),
            slot: 1,
            points: points.to_vec(),
        }
    }

    #[gpui_kit::test]
    fn the_rating_chart_keeps_its_place_as_it_loads(cx: &mut gpui_kit::TestAppContext) {
        use gpui_kit::AppContext as _;
        use gpui_kit::test::TestWindowExt as _;
        use kchess_ui_board::testing::Started;
        use std::rc::Rc;
        let (mut app, _script) = Started::scripted(cx);
        let window = app
            .cx()
            .add_window(|_, cx| super::RatingSpeeds::new("", cx));
        let height = |app: &mut Started| {
            app.cx()
                .update_window(window.into(), |_, window, cx| {
                    window.render_frame(cx);
                    window.find("rating-speeds-area").bounds().size.height
                })
                .expect("the window")
        };
        let set = |app: &mut Started, official: Vec<RatingSeries>| {
            window
                .update(app.cx(), |chart, _, cx| chart.set(official, Vec::new(), cx))
                .expect("the window");
        };
        let loading = height(&mut app);
        set(&mut app, Vec::new());
        let none = height(&mut app);
        window
            .update(app.cx(), |chart, _, cx| {
                chart.set_withheld(Some(("Withheld".into(), Rc::new(|_, _| {}))), cx)
            })
            .expect("the window");
        let withheld = height(&mut app);
        set(
            &mut app,
            vec![RatingSeries {
                name: "Blitz".into(),
                points: vec![[2026, 0, 1, 1500], [2026, 0, 5, 1510]],
            }],
        );
        let chart = height(&mut app);
        assert_eq!([loading, none, withheld], [chart; 3]);
    }

    #[test]
    fn colours_follow_the_speed_and_puzzles_stay_out() {
        let series = |name: &str, points: &[[i64; 4]]| RatingSeries {
            name: name.into(),
            points: points.to_vec(),
        };
        let history = [
            series("Rapid", &[[2026, 0, 1, 1500]]),
            series("Bullet", &[[2026, 0, 2, 1400]]),
            series("Puzzles", &[[2026, 0, 2, 2000]]),
            series("Atomic", &[[2026, 0, 3, 1300]]),
            series("Horde", &[[2026, 0, 3, 1200], [2026, 0, 4, 1210]]),
            series("Classical", &[]),
        ];
        let slots: Vec<(String, usize)> = speeds(&history)
            .into_iter()
            .map(|speed| (speed.key, speed.slot))
            .collect();
        assert_eq!(
            slots,
            vec![
                ("bullet".into(), 1),
                ("rapid".into(), 3),
                ("horde".into(), 8)
            ]
        );
    }

    #[test]
    fn a_rating_holds_until_the_next_game_and_ranges_start_at_their_edge() {
        let blitz = speed("blitz", &[(1., 1500.), (3., 1510.)]);
        let rapid = speed("rapid", &[(2., 1600.)]);
        let shown = [&blitz, &rapid];
        assert_eq!(
            rows(&shown, 0.),
            vec![
                (1., vec![Some(1500.), None]),
                (2., vec![Some(1500.), Some(1600.)]),
                (3., vec![Some(1510.), Some(1600.)]),
            ]
        );
        assert_eq!(
            rows(&shown, 2.5),
            vec![
                (2.5, vec![Some(1500.), Some(1600.)]),
                (3., vec![Some(1510.), Some(1600.)]),
            ]
        );
    }
}
