use gpui_kit::base::TestSupportExt as _;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::select::{Select, SelectEvent, SelectState};
use gpui_kit::component::{Sizable as _, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use kchess_contracts::calls;
use kchess_contracts::check::{Days, Username};
use kchess_contracts::types::{
    LichessUser, PuzzleDashboard, RatingSeries, Reply, StormDashboard, StormHighs,
};
use kchess_ui::direction::LogicalEdges as _;
use kchess_ui::direction::h_flex;
use kchess_ui::locale::Form;
use kchess_ui::space;
use kchess_ui::text;
use kchess_ui::theme::font;
use kchess_ui_app::log::ResultExt as _;

use super::{Theme, ViewPreference, theme_name};
use crate::chart::{ChartPoint, LineChart};
use crate::core::AppCore;
use crate::theme::Palette;
use crate::widgets::{self, Choice};
use kchess_ui::icon;

const PERIODS: [(u32, kchess_ui::text::Message); 4] = [
    (7, text::puzzles::LAST_7_DAYS),
    (30, text::puzzles::LAST_30_DAYS),
    (90, text::puzzles::LAST_90_DAYS),
    (365, text::puzzles::LAST_YEAR),
];
const SORTS: [(&str, kchess_ui::text::Message); 3] = [
    ("weak", text::puzzles::WEAKEST_FIRST),
    ("strong", text::puzzles::STRONGEST_FIRST),
    ("played", text::puzzles::MOST_PLAYED),
];
const MIN_ATTEMPTS_TO_RANK: u64 = 3;
const THEME_ACTIONS_WIDTH: f32 = 150.;

pub(crate) enum StatsEvent {
    Train(String),
    Replay { theme: String, days: u32 },
    Reconnect,
    Account(String),
}

impl EventEmitter<StatsEvent> for PuzzleStats {}

struct ThemeRow {
    key: String,
    attempts: u64,
    first_try: u64,
    performance: f64,
    unfixed: u64,
}

fn theme_rows(dashboard: &PuzzleDashboard, sort: &str) -> Vec<ThemeRow> {
    let mut rows: Vec<ThemeRow> = dashboard
        .themes
        .iter()
        .map(|(key, theme)| {
            let results = &theme.results;
            let count = |count: Option<i64>| u64::try_from(count.unwrap_or_default()).unwrap_or(0);
            let attempts = count(results.nb);
            let wins = count(results.first_wins);
            let fixed = count(results.replay_wins);
            ThemeRow {
                key: key.clone(),
                attempts,
                first_try: (wins * 100 + attempts / 2)
                    .checked_div(attempts)
                    .unwrap_or(0),
                performance: results.performance.unwrap_or_default() as f64,
                unfixed: attempts.saturating_sub(wins + fixed),
            }
        })
        .collect();
    if sort == "played" {
        rows.sort_by_key(|row| std::cmp::Reverse(row.attempts));
    } else {
        rows.retain(|row| row.attempts >= MIN_ATTEMPTS_TO_RANK);
        rows.sort_by(|a, b| {
            let order = a.performance.total_cmp(&b.performance);
            if sort == "weak" {
                order
            } else {
                order.reverse()
            }
        });
    }
    rows.truncate(15);
    rows
}

pub(crate) struct PuzzleStats {
    pub(crate) account: String,
    accounts: Vec<String>,
    profile: LichessUser,
    history: Vec<RatingSeries>,
    dashboard: Option<PuzzleDashboard>,
    storm: Option<StormDashboard>,
    pub(crate) loading: crate::loading::Loading,
    sort: &'static str,
    themes: Vec<Theme>,
    chart: Entity<LineChart>,
    days_select: Entity<SelectState<Vec<Choice>>>,
    sort_select: Entity<SelectState<Vec<Choice>>>,
    account_select: Entity<SelectState<Vec<Choice>>>,
    _subscriptions: Vec<Subscription>,
}

impl PuzzleStats {
    pub(crate) fn new(
        themes: Vec<Theme>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> PuzzleStats {
        crate::prefs::observe(cx, |prefs| prefs.puzzle_dashboard_days);
        let days = crate::prefs::get(cx).puzzle_dashboard_days.unwrap_or(30);
        let select = |items: fn() -> Vec<Choice>,
                      chosen: String,
                      window: &mut Window,
                      cx: &mut Context<Self>| {
            let state = cx.new(|cx| kchess_ui::relabel::select(move |_| items(), None, window, cx));
            state.update(cx, |state, cx| {
                state.set_selected_value(&SharedString::from(chosen), window, cx)
            });
            state
        };
        let days_select = select(
            || {
                PERIODS
                    .iter()
                    .map(|(value, label)| Choice::new(value.to_string(), *label))
                    .collect()
            },
            days.to_string(),
            window,
            cx,
        );
        let sort_select = select(
            || {
                SORTS
                    .iter()
                    .map(|(value, label)| Choice::new(*value, *label))
                    .collect()
            },
            "weak".into(),
            window,
            cx,
        );
        let account_select = select(Vec::new, String::new(), window, cx);
        let subscriptions = vec![
            cx.subscribe(
                &days_select,
                |this, _, event: &SelectEvent<Vec<Choice>>, cx| {
                    if let SelectEvent::Confirm(Some(value)) = event {
                        crate::prefs::set(
                            cx,
                            ViewPreference::PuzzleDashboardDays(Some(
                                value.parse::<u32>().unwrap_or(30),
                            )),
                        );
                        this.load(cx);
                    }
                },
            ),
            cx.subscribe(
                &sort_select,
                |this, _, event: &SelectEvent<Vec<Choice>>, cx| {
                    if let SelectEvent::Confirm(Some(value)) = event {
                        this.sort = SORTS
                            .iter()
                            .find(|(key, _)| *key == value.as_ref())
                            .map_or("weak", |(key, _)| *key);
                        cx.notify();
                    }
                },
            ),
            cx.subscribe(
                &account_select,
                |_, _, event: &SelectEvent<Vec<Choice>>, cx| {
                    if let SelectEvent::Confirm(Some(value)) = event {
                        cx.emit(StatsEvent::Account(value.to_string()));
                    }
                },
            ),
        ];
        PuzzleStats {
            account: String::new(),
            accounts: Vec::new(),
            profile: LichessUser::default(),
            history: Vec::new(),
            dashboard: None,
            storm: None,
            loading: Default::default(),
            sort: "weak",
            themes,
            chart: cx.new(|_| LineChart::new(CHART_HEIGHT, |rating| format!("{}", rating.round()))),
            days_select,
            sort_select,
            account_select,
            _subscriptions: subscriptions,
        }
    }

    pub(crate) fn shown(
        &mut self,
        account: String,
        accounts: Vec<String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if accounts != self.accounts {
            let items = crate::accounts::account_choices(&accounts);
            self.account_select
                .update(cx, |state, cx| state.set_items(items, window, cx));
            self.accounts = accounts;
        }
        let chosen = SharedString::from(account.clone());
        self.account_select.update(cx, |state, cx| {
            state.set_selected_value(&chosen, window, cx)
        });
        self.account = account;
        self.load(cx);
    }

    pub(crate) fn load(&mut self, cx: &mut Context<Self>) {
        let who = self.account.clone();
        if who.is_empty() {
            self.profile = LichessUser::default();
            self.history = Vec::new();
            self.dashboard = None;
            self.storm = None;
            self.loading.stop();
            cx.notify();
            return;
        }
        let turn = self.loading.start();
        cx.notify();
        let days = crate::prefs::get(cx).puzzle_dashboard_days.unwrap_or(30);
        let core = cx.global::<AppCore>().clone();
        let calls = (
            core.lookup(calls::build(|| {
                Ok(calls::Profile {
                    username: Username::new(who.clone())?,
                })
            })),
            core.lookup(calls::build(|| {
                Ok(calls::RatingHistory {
                    username: Username::new(who.clone())?,
                })
            })),
            core.lookup(calls::build(|| {
                Ok(calls::PuzzleDashboard {
                    account: Username::new(who.clone())?,
                    days: Days::new(days)?,
                })
            })),
            core.lookup(calls::build(|| {
                Ok(calls::StormDashboard {
                    username: Username::new(who.clone())?,
                    days: Days::new(30)?,
                })
            })),
        );
        let task = cx.spawn(async move |this, cx| {
            let (profile, history, dashboard, storm) =
                (calls.0.await, calls.1.await, calls.2.await, calls.3.await);
            this.update(cx, |this, cx| {
                if !this.loading.settle_reply(turn, "puzzles", &dashboard) {
                    return;
                }
                this.profile = profile.warn_on_err().unwrap_or_default();
                this.history = history.warn_on_err().unwrap_or_default();
                this.storm = storm.warn_on_err();
                this.dashboard = match dashboard {
                    Ok(Reply::Done(board)) => Some(board),
                    _ => None,
                };
                this.draw(cx);
            })
            .ok();
        });
        self.loading.hold(task);
    }

    fn draw(&mut self, cx: &mut Context<Self>) {
        let points = self.puzzle_points();
        let format = |millis: f64, form| crate::dates::utc_format(millis, form).unwrap_or_default();
        let years =
            points.len() > 1 && points[points.len() - 1].0 - points[0].0 > 400. * 86_400_000.;
        let (low, high) = points
            .iter()
            .fold((f64::MAX, f64::MIN), |(low, high), (_, rating)| {
                (low.min(*rating), high.max(*rating))
            });
        let chart_points = points
            .iter()
            .map(|(date, rating)| ChartPoint {
                value: *rating,
                short: format(
                    *date,
                    if years {
                        Form::MonthYear
                    } else {
                        Form::MonthDay
                    },
                )
                .into(),
                long: format(*date, Form::Date).into(),
            })
            .collect();
        let domain = if points.is_empty() {
            (0., 1.)
        } else {
            (low - 15., high + 15.)
        };
        let summary = text::puzzles::puzzle_rating_history_from_to(&low.round(), &high.round());
        self.chart
            .update(cx, |chart, cx| chart.set(chart_points, domain, summary, cx));
        cx.notify();
    }

    fn puzzle_points(&self) -> Vec<(f64, f64)> {
        self.history
            .iter()
            .find(|series| series.is_puzzles())
            .map(crate::rating_history::series_points)
            .unwrap_or_default()
    }

    fn point_count(&self) -> usize {
        self.history
            .iter()
            .find(|series| series.is_puzzles())
            .map_or(0, |series| series.points.len())
    }
}

const CHART_HEIGHT: Pixels = px(220.);

fn stat(
    index: usize,
    label: &str,
    value: String,
    sub: Option<AnyElement>,
    palette: &Palette,
) -> impl IntoElement {
    widgets::card(palette)
        .id(("puzzle-stat", index))
        .test_support()
        .flex_1()
        .min_w(px(150.))
        .child(widgets::stat_tile(
            label.to_string(),
            value,
            sub,
            widgets::StatSize::Headline,
            palette,
        ))
}

pub(crate) fn storm_card(storm: &StormDashboard, profile: &LichessUser, palette: &Palette) -> Div {
    let tile = |text: &str, value: Option<i64>, sub: Option<AnyElement>| {
        widgets::stat_tile(
            text.to_string(),
            value.map_or_else(|| "—".to_string(), |n| n.to_string()),
            sub,
            widgets::StatSize::Figure,
            palette,
        )
        .min_w(px(110.))
    };
    let highs = h_flex().flex_wrap().gap(space::L).children(
        [
            (
                text::puzzles::TODAY,
                (|high: &StormHighs| high.day) as fn(&StormHighs) -> Option<i64>,
            ),
            (text::puzzles::THIS_WEEK, |high| high.week),
            (text::puzzles::THIS_MONTH, |high| high.month),
            (text::puzzles::ALL_TIME, |high| high.all_time),
        ]
        .map(|(text, high)| tile(text.as_str(), high(&storm.high), None)),
    );
    let best = |text: &str, perf: &str| {
        let perf = profile.perfs.get(perf);
        let runs = perf.and_then(|perf| perf.runs).unwrap_or_default() as f64;
        tile(
            text,
            perf.and_then(|perf| perf.score),
            Some(text::puzzles::runs(widgets::format_count(runs)).into_any_element()),
        )
    };
    let days = &storm.days[..storm.days.len().min(8)];
    let table = storm_days(days, palette);
    widgets::card(palette)
        .gap(space::M)
        .child(widgets::heading(
            text::puzzles::YOUR_RESULTS_ON_LICHESS,
            palette,
        ))
        .child(
            div()
                .text_size(font::SMALL)
                .text_color(palette.text_muted)
                .child(text::puzzles::STORM_HIGH_SCORES),
        )
        .child(highs)
        .child(
            h_flex()
                .flex_wrap()
                .gap(space::L)
                .child(best(text::puzzles::STORM_BEST.as_str(), "storm"))
                .child(best(text::puzzles::STREAK_BEST.as_str(), "streak")),
        )
        .child(table)
}

fn storm_days(days: &[kchess_contracts::types::StormDay], palette: &Palette) -> AnyElement {
    if days.is_empty() {
        widgets::hint(text::puzzles::NO_STORM_RUNS_ON_LICHESS_IN, palette).into_any_element()
    } else {
        let cell = |text: String, width: f32| div().w(px(width)).child(text);
        v_flex()
            .text_size(font::BODY)
            .child(
                h_flex()
                    .pb(space::S_NUDGE)
                    .text_size(font::CAPTION)
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(palette.text_muted)
                    .child(cell(text::puzzles::DAY.heading().into(), 110.))
                    .child(cell(text::puzzles::RUNS.heading().into(), 70.))
                    .child(cell(text::puzzles::BEST_SCORE.into(), 100.))
                    .child(cell(text::puzzles::ACCURACY.heading().into(), 90.))
                    .child(cell(text::puzzles::BEST_COMBO_2.into(), 100.)),
            )
            .children(days.iter().map(|day| {
                let tried = day.moves + day.errors;
                let accuracy = if tried > 0 {
                    (day.moves as f64 / tried as f64 * 100.).round()
                } else {
                    0.
                };
                h_flex()
                    .py(space::XS)
                    .border_t_1()
                    .border_color(palette.border)
                    .child(cell(day.id.replace('/', "-"), 110.))
                    .child(cell(day.runs.to_string(), 70.))
                    .child(cell(day.score.to_string(), 100.))
                    .child(cell(format!("{accuracy}%"), 90.))
                    .child(cell(day.combo.to_string(), 100.))
            }))
            .into_any_element()
    }
}

impl Render for PuzzleStats {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let palette = *cx.global::<Palette>();
        let page = |content: AnyElement| {
            div()
                .id("puzzle-stats")
                .test_support()
                .size_full()
                .overflow_y_scroll()
                .child(
                    v_flex()
                        .gap(space::L)
                        .px(kchess_ui_nav::play_layout::side_padding(window))
                        .pt(space::XL)
                        .pb(kchess_ui_nav::play_layout::PAGE_BOTTOM)
                        .child(content),
                )
        };
        if self.account.is_empty() {
            return page(
                widgets::card(&palette)
                    .py(space::XXXL)
                    .child(
                        widgets::empty_state(
                            icon("user-plus"),
                            text::puzzles::NO_LICHESS_ACCOUNT_CONNECTED,
                            text::puzzles::YOUR_LICHESS_PUZZLE_RATING_STORM_AND,
                            &palette,
                        )
                        .child(
                            h_flex()
                                .mt(space::M)
                                .child(widgets::connect_lichess("stats-connect", cx)),
                        ),
                    )
                    .into_any_element(),
            );
        }
        let days = crate::prefs::get(cx).puzzle_dashboard_days.unwrap_or(30);
        let controls = self.render_controls(cx);
        let stats = self.render_stats(days, &palette);
        let chart_card = self.render_chart_card(&palette);
        let themes_body = self.render_themes_body(days, &palette, cx);
        let themes_card = widgets::card(&palette)
            .flex_1()
            .min_w(px(300.))
            .gap(space::S)
            .child(
                h_flex()
                    .justify_between()
                    .gap(space::S)
                    .child(
                        v_flex()
                            .flex_1()
                            .min_w_0()
                            .child(widgets::heading(text::puzzles::THEMES, &palette))
                            .child(widgets::hint(
                                text::puzzles::where_you_are_strongest_and_weakest(days),
                                &palette,
                            )),
                    )
                    .child(
                        div().w(px(150.)).flex_none().child(
                            Select::new(&self.sort_select)
                                .small()
                                .accessibility_label(text::puzzles::SORT_THEMES),
                        ),
                    ),
            )
            .child(themes_body);
        let stacked = kchess_ui_nav::size_class::SizeClass::of_page(window).is_compact();
        page(
            v_flex()
                .gap(space::L)
                .child(controls)
                .child(stats)
                .child(
                    if stacked {
                        v_flex()
                    } else {
                        h_flex().items_start()
                    }
                    .gap(space::L)
                    .child(chart_card)
                    .child(themes_card),
                )
                .into_any_element(),
        )
    }
}

impl PuzzleStats {
    fn render_controls(&self, cx: &Context<Self>) -> Div {
        h_flex()
            .justify_row_end()
            .gap(space::S)
            .when(self.accounts.len() > 1, |row| {
                row.child(
                    div().w(px(160.)).child(
                        Select::new(&self.account_select)
                            .small()
                            .accessibility_label(text::puzzles::ACCOUNT),
                    ),
                )
            })
            .child(
                div().w(px(140.)).child(
                    Select::new(&self.days_select)
                        .small()
                        .accessibility_label(text::puzzles::PERIOD),
                ),
            )
            .child(
                Button::new("stats-refresh")
                    .outline()
                    .small()
                    .icon(icon("refresh-cw"))
                    .label(text::puzzles::REFRESH)
                    .loading(self.loading.busy())
                    .on_click(cx.listener(|this, _, _, cx| this.load(cx))),
            )
    }

    fn render_stats(&self, days: u32, palette: &Palette) -> Div {
        let perf = self
            .profile
            .perfs
            .get("puzzle")
            .cloned()
            .unwrap_or_default();
        let global = self
            .dashboard
            .as_ref()
            .map(|dashboard| dashboard.global.clone())
            .unwrap_or_default();
        let first_try = global
            .nb
            .filter(|nb| *nb > 0)
            .map(|nb| (global.first_wins.unwrap_or_default() as f64 / nb as f64 * 100.).round());
        let progress = perf.prog.filter(|prog| *prog != 0);
        h_flex()
            .flex_wrap()
            .items_stretch()
            .gap(space::M)
            .child(stat(
                0,
                text::puzzles::PUZZLE_RATING_2.as_str(),
                perf.rating.map_or_else(
                    || "—".into(),
                    |rating| format!("{rating}{}", if perf.prov == Some(true) { "?" } else { "" }),
                ),
                Some(match progress {
                    Some(prog) => div()
                        .text_color(if prog > 0 { palette.win } else { palette.loss })
                        .child(text::puzzles::recently(
                            if prog > 0 { "▲" } else { "▼" },
                            prog.abs(),
                        ))
                        .into_any_element(),
                    None => div().child(" ").into_any_element(),
                }),
                palette,
            ))
            .child(stat(
                1,
                text::puzzles::PUZZLES_PLAYED.as_str(),
                perf.games
                    .map_or_else(|| "—".into(), |games| widgets::format_count(games as f64)),
                None,
                palette,
            ))
            .child(stat(
                2,
                text::puzzles::SOLVED_FIRST_TRY.as_str(),
                first_try.map_or_else(|| "—".into(), |share| format!("{share}%")),
                Some(
                    div()
                        .child(text::puzzles::last_days(days))
                        .into_any_element(),
                ),
                palette,
            ))
            .child(stat(
                3,
                text::puzzles::PERFORMANCE.as_str(),
                global
                    .performance
                    .map_or_else(|| "—".into(), |n| n.to_string()),
                Some(
                    div()
                        .child(match global.nb {
                            Some(nb) => text::puzzles_count(text::Count::of(nb as f64)),
                            None => text::puzzles::last_days(days),
                        })
                        .into_any_element(),
                ),
                palette,
            ))
    }

    fn render_chart_card(&self, palette: &Palette) -> Div {
        widgets::card(palette)
            .flex_1()
            .min_w(px(300.))
            .gap(space::S)
            .child(widgets::heading(
                text::puzzles::PUZZLE_RATING_HISTORY,
                palette,
            ))
            .child(
                div()
                    .id("puzzle-rating-area")
                    .test_support()
                    .h(CHART_HEIGHT)
                    .flex()
                    .items_center()
                    .justify_center()
                    .map(|area| {
                        if self.point_count() >= 2 {
                            area.child(self.chart.clone())
                        } else if self.loading.busy() {
                            area.child(widgets::loading(text::puzzles::LOADING, palette))
                        } else {
                            area.child(widgets::empty_state(
                                icon("chart-line"),
                                text::puzzles::NO_RATING_HISTORY_YET,
                                text::puzzles::EACH_RATED_PUZZLE_YOU_SOLVE_ADDS,
                                palette,
                            ))
                        }
                    }),
            )
    }

    fn render_themes_body(&self, days: u32, palette: &Palette, cx: &Context<Self>) -> AnyElement {
        let rows = self
            .dashboard
            .as_ref()
            .map(|dashboard| theme_rows(dashboard, self.sort))
            .unwrap_or_default();
        if self.loading.needs_reconnect() {
            widgets::empty_state(
                icon("key-round"),
                text::puzzles::LICHESS_NEEDS_YOUR_PERMISSION,
                text::puzzles::RECONNECT_THIS_ACCOUNT_TO_LOAD_PUZZLE,
                palette,
            )
            .child(
                h_flex().mt(space::S).child(
                    Button::new("stats-reconnect")
                        .primary()
                        .icon(icon("log-in"))
                        .label(text::puzzles::RECONNECT)
                        .on_click(cx.listener(|_, _, _, cx| cx.emit(StatsEvent::Reconnect))),
                ),
            )
            .into_any_element()
        } else if let Some(error) = self.loading.error() {
            div()
                .text_size(font::BODY)
                .text_color(palette.error)
                .child(error.clone())
                .into_any_element()
        } else if self.dashboard.is_none() && self.loading.busy() {
            widgets::loading(text::puzzles::LOADING, palette).into_any_element()
        } else if rows.is_empty() {
            widgets::empty_state(
                icon("puzzle"),
                text::puzzles::NOTHING_IN_THIS_PERIOD,
                text::puzzles::SOLVE_SOME_PUZZLES_ON_LICHESS_OR,
                palette,
            )
            .into_any_element()
        } else {
            let cell = |width: f32| div().w(px(width)).text_align_end();
            v_flex()
                .text_size(font::BODY)
                .child(
                    h_flex()
                        .pb(space::S_NUDGE)
                        .text_size(font::CAPTION)
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(palette.text_muted)
                        .child(div().flex_1().child(text::puzzles::THEME.heading()))
                        .child(cell(60.).child(text::puzzles::PLAYED.heading()))
                        .child(cell(76.).child(text::puzzles::FIRST_TRY))
                        .child(cell(60.).child(text::database::PERF.heading()))
                        .child(div().w(px(THEME_ACTIONS_WIDTH))),
                )
                .children(
                    rows.into_iter()
                        .enumerate()
                        .map(|(index, row)| self.theme_row(index, row, days, palette, cx)),
                )
                .into_any_element()
        }
    }

    fn theme_row(
        &self,
        index: usize,
        row: ThemeRow,
        days: u32,
        palette: &Palette,
        cx: &Context<Self>,
    ) -> Div {
        let cell = |width: f32| div().w(px(width)).text_align_end();
        let key = row.key.clone();
        let replay = (row.unfixed > 0).then(|| {
            let theme = row.key.clone();
            Button::new(("stats-replay", index))
                .ghost()
                .small()
                .label(text::puzzles::replay(row.unfixed))
                .accessibility_label(text::puzzles::replay_failed(text::Count::of(
                    row.unfixed as f64,
                )))
                .on_click(cx.listener(move |_, _, _, cx| {
                    cx.emit(StatsEvent::Replay {
                        theme: theme.clone(),
                        days,
                    })
                }))
        });
        h_flex()
            .py(space::XS)
            .border_t_1()
            .border_color(palette.border)
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .child(theme_name(&row.key, &self.themes)),
            )
            .child(cell(60.).child(row.attempts.to_string()))
            .child(cell(76.).child(format!("{}%", row.first_try)))
            .child(cell(60.).child(row.performance.to_string()))
            .child(
                h_flex()
                    .w(px(THEME_ACTIONS_WIDTH))
                    .justify_row_end()
                    .children(replay)
                    .child(
                        Button::new(("stats-train", index))
                            .ghost()
                            .small()
                            .label(text::NAV_TRAIN)
                            .on_click(cx.listener(move |_, _, _, cx| {
                                cx.emit(StatsEvent::Train(key.clone()))
                            })),
                    ),
            )
    }
}

impl PuzzleStats {
    pub(crate) fn storm_panel(stats: &Entity<Self>, cx: &App, palette: &Palette) -> AnyElement {
        let this = stats.read(cx);
        if this.account.is_empty() {
            return widgets::card(palette)
                .gap(space::M)
                .child(widgets::heading(
                    text::puzzles::YOUR_RESULTS_ON_LICHESS,
                    palette,
                ))
                .child(
                    widgets::empty_state(
                        icon("user-plus"),
                        text::puzzles::NO_LICHESS_ACCOUNT_CONNECTED,
                        text::puzzles::YOUR_LICHESS_PUZZLE_RATING_STORM_AND,
                        palette,
                    )
                    .child(
                        h_flex()
                            .mt(space::S)
                            .child(widgets::connect_lichess("storm-connect", cx)),
                    ),
                )
                .into_any_element();
        }
        if this.loading.busy() && this.storm.is_none() {
            return widgets::card(palette)
                .gap(space::M)
                .child(widgets::heading(
                    text::puzzles::YOUR_RESULTS_ON_LICHESS,
                    palette,
                ))
                .child(crate::widgets::loading(
                    text::puzzles::LOADING_FROM_LICHESS,
                    palette,
                ))
                .into_any_element();
        }
        storm_card(
            &this.storm.clone().unwrap_or_default(),
            &this.profile,
            palette,
        )
        .into_any_element()
    }
}
