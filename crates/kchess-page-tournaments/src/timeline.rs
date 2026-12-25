use gpui_kit::component::Disableable as _;
use gpui_kit::component::v_flex;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use kchess_contracts::Speed;
use kchess_contracts::types::{TournamentStatus, TournamentSummary, TournamentSystem};
use kchess_ui::direction::h_flex;
use kchess_ui::space;
use kchess_ui::text;
use kchess_ui::theme::font;
use kchess_ui::theme::font::TextRole as _;

use super::{TournamentsPage, control};
use kchess_ui::icon;
use kchess_ui::theme::{Palette, Tint, categorical, icon_size, radii, tint};
use kchess_ui_board::widgets;
use kchess_ui_board::widgets::KeyboardFocus as _;
use kchess_ui_board::widgets::Pressable as _;
use kchess_ui_data::event_rows::{describe, event_row, perf_icon};

const MINUTE: f64 = 60_000.;
const VISIBLE_SPAN: f64 = 3. * 60.;
const MIN_PX_PER_MINUTE: f64 = 9.;
const MAX_PX_PER_MINUTE: f64 = 14.;
const BEFORE_NOW: f64 = 60. * MINUTE;
const MIN_AHEAD: f64 = 3. * 60. * MINUTE;
const MAX_AHEAD: f64 = 8. * 60. * MINUTE;
const AXIS: f32 = 30.;
const ROW: f32 = 46.;
const ROW_GAP: f32 = 8.;

fn visible_span(left: f32, right: f32, scroll: f32, width: f32) -> (f32, f32) {
    let start = left.max(scroll);
    let end = right.min(scroll + width);
    (
        (start - left).min((right - left).max(0.)),
        (end - start).max(0.),
    )
}

const SPEEDS: [Speed; 5] = [
    Speed::Bullet,
    Speed::Blitz,
    Speed::Rapid,
    Speed::Classical,
    Speed::UltraBullet,
];

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Category {
    Standard,
    Special,
    Capped,
    Variant,
}

const CATEGORIES: [(Category, kchess_ui::text::Message, usize); 4] = [
    (Category::Standard, text::tournaments::HOURLY_PLAYER_MADE, 6),
    (Category::Special, text::tournaments::SPECIAL_EVENTS, 1),
    (Category::Capped, text::tournaments::RATING_LIMITED, 7),
    (Category::Variant, text::tournaments::VARIANTS, 2),
];

pub(crate) fn category_of(arena: &TournamentSummary) -> Category {
    if max_rating(arena).is_some() {
        return Category::Capped;
    }
    if arena
        .perf
        .as_ref()
        .is_some_and(|perf| !perf.speed().is_some_and(|speed| SPEEDS.contains(&speed)))
    {
        return Category::Variant;
    }
    match arena.freq.as_deref() {
        Some(
            "eastern" | "daily" | "weekly" | "weekend" | "monthly" | "yearly" | "shield"
            | "marathon" | "unique",
        ) => Category::Special,
        _ => Category::Standard,
    }
}

fn group_of(arena: &TournamentSummary) -> u8 {
    match category_of(arena) {
        Category::Capped => 1,
        Category::Variant => 2,
        _ => 0,
    }
}

fn perf_order(arena: &TournamentSummary) -> usize {
    arena
        .perf
        .as_ref()
        .and_then(|perf| perf.speed())
        .and_then(|perf| SPEEDS.iter().position(|speed| *speed == perf))
        .unwrap_or(10)
}

fn max_rating(arena: &TournamentSummary) -> Option<f64> {
    arena
        .max_rating
        .as_ref()
        .and_then(serde_json::Number::as_f64)
}

fn start_of(arena: &TournamentSummary) -> f64 {
    arena.starts_at as f64
}

fn end_of(arena: &TournamentSummary) -> f64 {
    arena.finishes_at.map_or_else(
        || {
            let minutes = arena.minutes.as_ref().and_then(serde_json::Number::as_f64);
            start_of(arena) + minutes.unwrap_or(60.) * MINUTE
        },
        |end| end as f64,
    )
}

fn minute_of(time: f64) -> f64 {
    (time / MINUTE).floor() * MINUTE
}

fn series_of(arena: &TournamentSummary) -> String {
    format!(
        "{}:{}:{}",
        arena.perf.as_ref().map_or("", |perf| perf.as_str()),
        max_rating(arena).unwrap_or_default(),
        arena.freq.as_deref().unwrap_or_default()
    )
}

pub(crate) fn range(arenas: &[TournamentSummary], now: f64) -> (f64, f64) {
    let ten = 10. * MINUTE;
    let start = ((now - BEFORE_NOW) / ten).floor() * ten;
    let latest = arenas.iter().map(end_of).fold(now + MIN_AHEAD, f64::max);
    let end = latest.min(now + MAX_AHEAD);
    (start, (end / ten).ceil() * ten)
}

pub(crate) fn rows(
    arenas: &[TournamentSummary],
    (start, end): (f64, f64),
) -> Vec<Vec<TournamentSummary>> {
    let mut visible: Vec<&TournamentSummary> = arenas
        .iter()
        .filter(|arena| end_of(arena) > start && start_of(arena) < end)
        .collect();
    visible.sort_by(|a, b| {
        group_of(a)
            .cmp(&group_of(b))
            .then(
                minute_of(start_of(a))
                    .max(start)
                    .total_cmp(&minute_of(start_of(b)).max(start)),
            )
            .then(perf_order(a).cmp(&perf_order(b)))
            .then(
                max_rating(a)
                    .unwrap_or_default()
                    .total_cmp(&max_rating(b).unwrap_or_default()),
            )
    });
    struct Lane {
        group: u8,
        end: f64,
        series: String,
        items: Vec<TournamentSummary>,
    }
    let mut lanes: Vec<Lane> = Vec::new();
    for arena in visible {
        let group = group_of(arena);
        let begins = minute_of(start_of(arena)).max(start);
        let series = series_of(arena);
        let free = |lane: &&mut Lane| lane.group == group && lane.end <= begins;
        let index = lanes
            .iter_mut()
            .position(|lane| free(&lane) && lane.series == series)
            .or_else(|| lanes.iter_mut().position(|lane| free(&lane)));
        match index {
            Some(index) => {
                let lane = &mut lanes[index];
                lane.items.push(arena.clone());
                lane.end = minute_of(end_of(arena));
                lane.series = series;
            }
            None => lanes.push(Lane {
                group,
                end: minute_of(end_of(arena)),
                series,
                items: vec![arena.clone()],
            }),
        }
    }
    lanes.into_iter().map(|lane| lane.items).collect()
}

pub(crate) fn legend(palette: &Palette) -> impl IntoElement {
    h_flex()
        .id("tournaments-legend")
        .test_support()
        .flex_wrap()
        .gap(space::L)
        .text_size(font::SMALL)
        .text_color(palette.text_muted)
        .children(CATEGORIES.iter().map(|(_, label, color)| {
            h_flex()
                .gap(space::S)
                .child(
                    div()
                        .size(px(10.))
                        .rounded(radii::SMALL)
                        .bg(categorical(*color, palette.dark)),
                )
                .child(*label)
        }))
}

impl TournamentsPage {
    fn shown_arenas(&self) -> Vec<TournamentSummary> {
        self.list.as_ref().map_or_else(Vec::new, |list| {
            list.arenas
                .iter()
                .filter(|arena| !self.playable_only || arena.playable)
                .cloned()
                .collect()
        })
    }

    fn per_minute(&self) -> f64 {
        let box_width = f64::from(self.schedule_area.size().width.as_f32());
        (box_width / VISIBLE_SPAN).clamp(MIN_PX_PER_MINUTE, MAX_PX_PER_MINUTE)
    }

    pub(super) fn open_on_now(&mut self) {
        let arenas = self.shown_arenas();
        if self.scrolled_to_now || arenas.is_empty() || self.schedule_area.size().width <= px(0.) {
            return;
        }
        self.scrolled_to_now = true;
        let now = kchess_games::now_ms() as f64;
        let (start, _) = range(&arenas, now);
        let per_minute = self.per_minute();
        let x = ((minute_of(now) - start) / MINUTE * per_minute) as f32;
        let offset = (x - 30. * per_minute as f32).max(0.);
        self.schedule.set_offset(point(px(-offset), px(0.)));
    }

    pub(super) fn schedule_view(
        &mut self,
        cx: &mut Context<Self>,
        palette: &Palette,
    ) -> AnyElement {
        let mut body = v_flex().gap(space::M);
        if let (None, Some(error)) = (&self.list, self.loading.error()) {
            return self.schedule_error(error.clone(), cx, palette);
        }
        if let Some(error) = self.loading.error() {
            body = body.child(
                div()
                    .text_size(font::BODY)
                    .text_color(palette.error)
                    .child(error.clone()),
            );
        }
        let Some(list) = &self.list else {
            return body
                .child(widgets::loading_rows(
                    "tournaments-loading",
                    text::tournaments::LOADING,
                    5,
                    palette,
                ))
                .into_any_element();
        };
        let arenas = self.shown_arenas();
        let swiss = self.swiss_list(list, cx, palette);
        if arenas.is_empty() {
            return match swiss {
                Some(swiss) => body.child(swiss),
                None => body.child(widgets::hint(
                    text::tournaments::NO_ARENAS_TO_SHOW_RIGHT_NOW,
                    palette,
                )),
            }
            .into_any_element();
        }
        let now = kchess_games::now_ms() as f64;
        let (start, end) = range(&arenas, now);
        let per_minute = self.per_minute();
        let x = move |time: f64| ((minute_of(time) - start) / MINUTE * per_minute) as f32;
        let width = x(end);
        let lanes = rows(&arenas, (start, end));
        let account = kchess_ui_app::accounts::active(cx);
        let ticks = ticks((start, end), x);
        let height = AXIS + 8. + lanes.len() as f32 * (ROW + ROW_GAP) + 10.;
        let scrolled = f32::from(-self.schedule.offset().x).max(0.);
        let viewport = self.schedule_area.size().width.as_f32();
        let mut index = 0usize;
        let bars: Vec<AnyElement> = lanes
            .iter()
            .enumerate()
            .flat_map(|(row, lane)| {
                lane.iter()
                    .map(|arena| {
                        index += 1;
                        let left = x(start_of(arena)).max(0.);
                        let right = x(end_of(arena).min(end));
                        let joined = self.is_joined(
                            TournamentSystem::Arena,
                            &arena.id,
                            account.as_deref(),
                            cx,
                        );
                        let (pinned, visible) = visible_span(left, right, scrolled, viewport);
                        self.schedule_bar(
                            arena,
                            (index, row),
                            (left, right, pinned, visible),
                            joined,
                            cx,
                            palette,
                        )
                    })
                    .collect::<Vec<_>>()
            })
            .collect();
        let canvas = schedule_canvas((width, height), ticks, bars, x(now), palette);
        body.child(self.schedule_box(canvas, cx, palette))
            .children(swiss)
            .into_any_element()
    }

    fn schedule_error(
        &self,
        error: SharedString,
        cx: &Context<Self>,
        palette: &Palette,
    ) -> AnyElement {
        widgets::card(palette)
            .id("tournaments-error")
            .test_support()
            .child(
                widgets::empty_state(
                    icon("triangle-alert"),
                    error,
                    text::tournaments::TOURNAMENTS_COME_FROM_LICHESS_TRY_AGAIN,
                    palette,
                )
                .child(
                    h_flex().justify_center().mt(space::S).child(
                        widgets::try_again("tournaments-try-again")
                            .loading(self.loading.busy())
                            .disabled(self.loading.busy())
                            .on_click(cx.listener(|this, _, _, cx| this.refresh(cx))),
                    ),
                ),
            )
            .into_any_element()
    }

    fn schedule_box(&self, canvas: Div, cx: &mut Context<Self>, palette: &Palette) -> Div {
        let measured = self
            .schedule_area
            .probe_then(cx, |page: &mut Self, _| page.open_on_now());
        div().relative().child(measured).child(
            div()
                .id("arena-schedule")
                .test_support()
                .track_scroll(&self.schedule)
                .overflow_x_scroll()
                .restrict_scroll_to_axis()
                .on_scroll(cx.listener(|_, event: &ScrollEvent, _, cx| {
                    let delta = event.delta.pixel_delta(px(16.));
                    if delta.x.abs() > delta.y.abs() {
                        cx.stop_propagation();
                    }
                    cx.notify();
                }))
                .rounded(radii::BOX)
                .border_1()
                .border_color(palette.border)
                .bg(palette.bg)
                .child(canvas),
        )
    }

    fn schedule_bar(
        &self,
        arena: &TournamentSummary,
        (index, row): (usize, usize),
        (left, right, pinned, visible): (f32, f32, f32, f32),
        joined: bool,
        cx: &Context<Self>,
        palette: &Palette,
    ) -> AnyElement {
        let id = arena.id.clone();
        let slot = CATEGORIES
            .iter()
            .find(|(category, _, _)| *category == category_of(arena))
            .map_or(CATEGORIES[0].2, |(_, _, slot)| *slot);
        let color = categorical(slot, palette.dark);
        let finished = arena.status == TournamentStatus::Finished;
        h_flex()
            .id(("arena", index))
            .test_support()
            .role(Role::Button)
            .keyboard_focus(palette.primary)
            .aria_label(describe(arena))
            .absolute()
            .left(px(left))
            .top(px(AXIS + 8. + row as f32 * (ROW + ROW_GAP)))
            .w(px((right - left).max(1.)))
            .h(px(ROW))
            .overflow_hidden()
            .rounded(radii::BOX)
            .border_1()
            .border_color(tint(
                color,
                if finished { Tint::Light } else { Tint::Medium },
            ))
            .bg(palette.bg.blend(tint(
                color,
                if finished {
                    Tint::Wash
                } else if palette.dark {
                    Tint::Light
                } else {
                    Tint::Faint
                },
            )))
            .text_color(if finished {
                palette.text_muted
            } else {
                palette.highlighted
            })
            .cursor_pointer()
            .pressable_fade(0.9)
            .tooltip({
                let text = SharedString::from(describe(arena));
                move |window, cx| {
                    gpui_kit::component::tooltip::Tooltip::new(text.clone()).build(window, cx)
                }
            })
            .on_click(
                cx.listener(move |this, _, _, cx| {
                    this.show_event(TournamentSystem::Arena, &id, cx)
                }),
            )
            .when(visible >= 44., |bar| {
                bar.child(
                    h_flex()
                        .absolute()
                        .left(px(pinned))
                        .top_0()
                        .h_full()
                        .w(px(visible))
                        .px(space::S)
                        .gap(space::S)
                        .child(perf_icon(arena).size(icon_size::XL).flex_none())
                        .when(visible >= 128., |content| {
                            content.child(arena_label(arena, visible, joined, palette))
                        }),
                )
            })
            .into_any_element()
    }

    fn swiss_list(
        &self,
        list: &kchess_contracts::types::TournamentList,
        cx: &mut Context<Self>,
        palette: &Palette,
    ) -> Option<Div> {
        let mut events: Vec<&TournamentSummary> = list
            .swiss
            .iter()
            .filter(|event| !self.playable_only || event.playable)
            .collect();
        if events.is_empty() {
            return None;
        }
        events.sort_by_key(|event| event.starts_at);
        let page = cx.entity().downgrade();
        Some(
            widgets::card(palette)
                .gap(space::XS)
                .child(
                    h_flex()
                        .gap(space::S_NUDGE)
                        .child(widgets::heading(text::tournaments::SWISS, palette))
                        .child(widgets::info_tip(
                            "swiss-about",
                            crate::system_about(TournamentSystem::Swiss),
                            palette,
                        )),
                )
                .children(events.into_iter().enumerate().map(|(index, event)| {
                    let id = event.id.clone();
                    let page = page.clone();
                    let detail = event.team.as_ref().map(|team| team.name.clone().into());
                    event_row(
                        ("swiss-event", index),
                        event,
                        detail,
                        move |_, cx| {
                            page.update(cx, |page, cx| {
                                page.show_event(TournamentSystem::Swiss, &id, cx)
                            })
                            .ok();
                        },
                        palette,
                    )
                })),
        )
    }
}

fn ticks((start, end): (f64, f64), x: impl Fn(f64) -> f32) -> Vec<(f32, bool, String)> {
    let mut ticks = Vec::new();
    let mut time = start;
    while time <= end {
        let local = kchess_ui::dates::local(time);
        let hour = local.as_ref().is_some_and(|local| local.minute() == 0);
        let label = local
            .map(|local| {
                if hour {
                    kchess_ui::locale::format(kchess_ui::locale::Form::Time, local.datetime())
                } else {
                    format!(":{:02}", local.minute())
                }
            })
            .unwrap_or_default();
        ticks.push((x(time), hour, label));
        time += 10. * MINUTE;
    }
    ticks
}

fn arena_label(arena: &TournamentSummary, visible: f32, joined: bool, palette: &Palette) -> Div {
    let players = arena.nb_players.as_f64().unwrap_or_default();
    let mut detail = control(&arena.clock);
    if visible >= 168. {
        let mode = if arena.rated {
            text::tournaments::RATED
        } else {
            text::tournaments::CASUAL
        };
        detail = format!("{detail} {mode}");
    }
    v_flex()
        .min_w_0()
        .flex_1()
        .child(div().text_label().truncate().child(arena.name.clone()))
        .child(
            h_flex()
                .gap(space::XS)
                .text_size(font::BODY)
                .text_color(if arena.status == TournamentStatus::Finished {
                    palette.text_muted
                } else {
                    palette.text
                })
                .child(div().min_w_0().truncate().child(detail))
                .when(players > 0. && visible >= 224., |line| {
                    line.child("·")
                        .child(icon("user").size(icon_size::TINY))
                        .child(format!("{players}"))
                })
                .when(joined, |line| {
                    line.child(icon("check").size(icon_size::TINY))
                }),
        )
}

fn schedule_canvas(
    (width, height): (f32, f32),
    ticks: Vec<(f32, bool, String)>,
    bars: Vec<AnyElement>,
    now: f32,
    palette: &Palette,
) -> Div {
    div()
        .relative()
        .w(px(width))
        .h(px(height))
        .child(
            div()
                .absolute()
                .top_0()
                .left_0()
                .w(px(width))
                .h(px(AXIS))
                .border_b_1()
                .border_color(palette.border)
                .children(ticks.into_iter().map(|(at, hour, label)| {
                    div()
                        .absolute()
                        .left(px(at))
                        .top_0()
                        .h(px(height))
                        .pl(space::S_NUDGE)
                        .pt(space::S)
                        .border_l_1()
                        .border_color(if hour {
                            palette.border
                        } else {
                            tint(palette.border, Tint::Heavy)
                        })
                        .text_size(font::SMALL)
                        .text_color(if hour {
                            palette.highlighted
                        } else {
                            palette.dimmed
                        })
                        .when(hour, |tick| tick.font_weight(FontWeight::MEDIUM))
                        .child(label)
                })),
        )
        .child(
            div()
                .absolute()
                .left(px(now))
                .top_0()
                .w(px(2.))
                .h(px(height))
                .bg(palette.error),
        )
        .children(bars)
}

#[cfg(test)]
mod tests {
    use super::Category;
    use super::category_of;
    use super::range;
    use super::rows;
    use super::visible_span;
    use kchess_contracts::types::TournamentSummary;
    use serde_json::Value;
    use serde_json::json;

    #[test]
    fn schedule_content_fits_between_both_viewport_edges() {
        assert_eq!(visible_span(0., 120., 100., 300.), (100., 20.));
        assert_eq!(visible_span(380., 520., 100., 300.), (0., 20.));
        assert_eq!(visible_span(0., 520., 100., 300.), (100., 300.));
        assert_eq!(visible_span(0., 90., 100., 300.), (90., 0.));
    }

    fn arena(fields: Value) -> TournamentSummary {
        let mut arena = json!({
            "id": "a", "system": "arena", "name": "Hourly", "status": "created",
            "variant": "standard", "variantName": "Standard", "rated": true,
            "clock": { "limit": 180, "increment": 0 }, "nbPlayers": 0, "startsAt": 0,
            "playable": true,
        });
        for (key, value) in fields.as_object().expect("fields") {
            arena[key] = value.clone();
        }
        serde_json::from_value(arena).expect("an arena")
    }

    const HOUR: f64 = 3_600_000.;

    #[test]
    fn arenas_are_coloured_by_kind() {
        assert_eq!(
            category_of(&arena(json!({ "perf": "blitz", "freq": "hourly" }))),
            Category::Standard
        );
        assert_eq!(
            category_of(&arena(json!({ "perf": "blitz", "freq": "weekly" }))),
            Category::Special
        );
        assert_eq!(
            category_of(&arena(json!({ "perf": "blitz", "maxRating": 1700 }))),
            Category::Capped
        );
        assert_eq!(
            category_of(&arena(json!({ "perf": "atomic" }))),
            Category::Variant
        );
    }

    #[test]
    fn a_series_keeps_its_row_and_overlaps_get_another() {
        let now = 100. * HOUR;
        let at = |id: &str, perf: &str, start: f64| {
            arena(
                json!({ "id": id, "perf": perf, "startsAt": (now + start * HOUR) as i64, "minutes": 60 }),
            )
        };
        let arenas = [
            at("b1", "blitz", 0.),
            at("u1", "bullet", 0.),
            at("b2", "blitz", 1.),
            at("v1", "atomic", 0.),
        ];
        let lanes = rows(&arenas, range(&arenas, now));
        let ids: Vec<Vec<&str>> = lanes
            .iter()
            .map(|lane| lane.iter().map(|a| a.id.as_str()).collect())
            .collect();

        assert_eq!(ids, vec![vec!["u1"], vec!["b1", "b2"], vec!["v1"]]);
    }

    #[test]
    fn the_schedule_spans_an_hour_back_to_at_least_three_ahead() {
        let now = 100. * HOUR + 7. * 60_000.;
        let (start, end) = range(&[], now);
        assert!(start <= now - HOUR && start > now - HOUR - 10. * 60_000.);
        assert!(end >= now + 3. * HOUR);
    }
}
