use kchess_contracts::types::{RunInputFields, RunKind};
use kchess_ui::direction::LogicalEdges as _;
use kchess_ui::space;
use kchess_ui::text;
use kchess_ui::theme::font;
use std::time::Instant;

use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::{Sizable as _, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use kchess_games::drill::TimedRun;
use kchess_ui::direction::h_flex;
use kchess_ui_app::runs::Records;

use crate::theme::{Palette, Tint, radii, tint};
use crate::voice::VoiceOutcome;
use crate::widgets::Pressable as _;
use crate::widgets::{self, KeyboardFocus as _, Pill, Tone};
use kchess_ui::icon;
use kchess_ui::theme::font::TextRole as _;

pub(crate) const LENGTHS: [(u32, kchess_ui::text::Message); 5] = [
    (30, text::practice::N30_S),
    (60, text::practice::N1_MIN),
    (120, text::practice::N2_MIN),
    (300, text::practice::N5_MIN),
    (0, kchess_ui::text::Message::verbatim("∞")),
];

pub(crate) use kchess_games::drill::{Stage, Tally};

pub(crate) trait Drill: Sized + 'static {
    fn run(&mut self) -> &mut DrillRun;
    fn finish(&mut self, cx: &mut Context<Self>);
}

#[derive(Default)]
pub(crate) struct DrillRun {
    timed: TimedRun,
    pub records: Records,
    saved_variant: String,
    ticker: Option<Task<()>>,
}

impl DrillRun {
    pub(crate) fn running(&self) -> bool {
        self.timed.running()
    }

    pub(crate) fn takes_answers(&self) -> bool {
        self.timed.takes_answers(Instant::now())
    }

    pub(crate) fn stage(&self) -> Stage {
        self.timed.stage()
    }

    pub(crate) fn untimed(&self) -> bool {
        self.timed.untimed()
    }

    pub(crate) fn is_best(&self) -> bool {
        self.timed.is_best()
    }

    pub(crate) fn clock(&self) -> String {
        self.timed.clock(Instant::now())
    }

    pub(crate) fn low(&self) -> bool {
        self.timed.low(Instant::now())
    }

    pub(crate) fn begin<V: Drill>(&mut self, seconds: u32, cx: &mut Context<V>) {
        self.timed.begin(seconds, Instant::now());
        self.ticker = Some(crate::timer::every(
            crate::timer::TICK,
            cx,
            |view: &mut V, cx| {
                let run = view.run();
                if !run.running() {
                    return false;
                }
                if run.timed.expired(Instant::now()) {
                    view.finish(cx);
                    return false;
                }
                cx.notify();
                true
            },
        ));
    }

    pub(crate) fn end(&mut self) -> bool {
        self.timed.end(Instant::now())
    }

    pub(crate) fn loaded<V: Drill>(kind: RunKind, cx: &mut Context<V>) -> Self {
        let mut run = Self::default();
        run.records
            .load(kind, "practice", |view: &mut V| &mut view.run().records, cx);
        run
    }

    pub(crate) fn save<V: Drill>(&mut self, run: RunInputFields, cx: &mut Context<V>) {
        let turn = self.timed.turn();
        self.saved_variant.clone_from(&run.variant);
        self.records.save(
            run,
            "practice",
            |view: &mut V| &mut view.run().records,
            move |view: &mut V, saved, _| {
                view.run()
                    .timed
                    .saved(turn, saved.is_ok_and(|saved| saved.is_best));
            },
            cx,
        );
    }

    pub(crate) fn best(&self, variant: &str) -> Option<f64> {
        self.records.best(variant)
    }

    pub(crate) fn best_of_saved(&self) -> Option<f64> {
        self.best(&self.saved_variant)
    }

    #[cfg(any(test, feature = "test-support"))]
    pub(crate) fn ticking(&self) -> bool {
        self.ticker.is_some()
    }
}

pub(crate) fn judged(missed: bool, parsed: Option<&str>, expected: &str) -> VoiceOutcome {
    match parsed {
        _ if missed => VoiceOutcome::Unclear,
        None => VoiceOutcome::Invalid,
        Some(parsed) if parsed == expected => VoiceOutcome::Correct,
        Some(_) => VoiceOutcome::Wrong,
    }
}

pub(crate) fn length_label(seconds: u32) -> String {
    LENGTHS
        .iter()
        .find(|(value, _)| *value == seconds)
        .map_or_else(|| format!("{seconds}s"), |(_, label)| (*label).to_string())
}

pub(crate) fn record_variant(base: &str, seconds: u32, default_seconds: u32) -> String {
    if seconds == default_seconds {
        base.to_string()
    } else {
        format!("{base}-{seconds}s")
    }
}

pub(crate) use kchess_ui_app::runs::{best, input};

pub(crate) fn field(
    label: &'static str,
    control: impl IntoElement,
    palette: &Palette,
) -> impl IntoElement {
    v_flex()
        .gap(space::S)
        .child(
            div()
                .text_label()
                .text_color(palette.highlighted)
                .child(label),
        )
        .child(control)
}

pub(crate) fn length_picker(
    id: &'static str,
    seconds: u32,
    disabled: bool,
    choose: impl Fn(u32, &mut Window, &mut App) + Clone + 'static,
    palette: &Palette,
) -> impl IntoElement {
    field(
        text::practice::LENGTH.as_str(),
        widgets::pills(
            id,
            LENGTHS
                .iter()
                .map(|(_, label)| Pill {
                    icon: None,
                    label: (*label).into(),
                    badge: None,
                    disabled,
                })
                .collect(),
            LENGTHS
                .iter()
                .position(|(value, _)| *value == seconds)
                .unwrap_or(0),
            move |index, window, cx| choose(LENGTHS[index].0, window, cx),
            false,
            palette,
        ),
        palette,
    )
}

pub(crate) fn hud(
    run: &DrillRun,
    score: f64,
    what: &'static str,
    palette: &Palette,
) -> impl IntoElement {
    h_flex()
        .items_end()
        .justify_between()
        .gap(space::M)
        .child(
            crate::widgets::timer(run.clock(), px(40.)).text_color(if run.low() {
                palette.loss
            } else {
                palette.text
            }),
        )
        .child(
            v_flex()
                .items_end()
                .child(
                    div()
                        .id("run-score")
                        .test_support()
                        .aria_label(format!("{score}"))
                        .text_display()
                        .line_height(relative(1.))
                        .child(format!("{score}")),
                )
                .child(widgets::caption(what, palette)),
        )
}

pub(crate) fn start_button(id: &'static str, stage: Stage) -> Button {
    Button::new(id)
        .primary()
        .large()
        .icon(icon("play"))
        .label(if stage == Stage::Over {
            text::practice::PLAY_AGAIN
        } else {
            text::practice::START
        })
}

pub(crate) fn result_banner(title: String, is_best: bool) -> widgets::StatusBanner {
    let (tone, icon) = if is_best {
        (Tone::Win, icon("trophy"))
    } else {
        (Tone::Plain, icon("timer"))
    };
    widgets::StatusBanner::new(tone, icon, title.into()).announce()
}

pub(crate) struct TrainingItem {
    pub id: String,
    pub title: String,
    pub done: bool,
    pub aside: Option<String>,
}

pub(crate) fn training_list(
    groups: Vec<(Option<&'static str>, Vec<TrainingItem>)>,
    active: &str,
    select: impl Fn(String, &mut Window, &mut App) + Clone + 'static,
    palette: &Palette,
) -> impl IntoElement {
    v_flex()
        .gap(space::S)
        .children(groups.into_iter().map(|(label, items)| {
            v_flex()
                .gap(space::XS)
                .children(label.map(|label| {
                    div()
                        .text_label()
                        .text_color(palette.highlighted)
                        .child(label)
                }))
                .children(items.into_iter().map(|item| {
                    let current = item.id == active;
                    let select = select.clone();
                    let id = item.id.clone();
                    h_flex()
                        .id(SharedString::from(format!("training-{}", item.id)))
                        .test_support()
                        .role(Role::Button)
                        .keyboard_focus(palette.primary)
                        .aria_label(item.title.clone())
                        .aria_selected(current)
                        .gap(space::S)
                        .px(space::M)
                        .py(space::S)
                        .border_1()
                        .rounded(radii::BOX)
                        .text_size(font::BODY)
                        .cursor_pointer()
                        .border_color(if current {
                            palette.primary
                        } else {
                            gpui_kit::transparent_black()
                        })
                        .when(current, |row| row.bg(tint(palette.primary, Tint::Faint)))
                        .when(!current, |row| row.pressable(palette))
                        .on_click(move |_, window, cx| select(id.clone(), window, cx))
                        .child(
                            if item.done {
                                icon("circle-check")
                            } else {
                                icon("circle")
                            }
                            .size(px(16.))
                            .flex_none()
                            .text_color(if item.done {
                                palette.success
                            } else {
                                palette.text_muted
                            }),
                        )
                        .child(div().min_w_0().child(item.title))
                        .children(item.aside.map(|aside| {
                            div()
                                .margin_start(auto())
                                .text_size(font::SMALL)
                                .text_color(palette.text_muted)
                                .child(aside)
                        }))
                }))
        }))
}

pub(crate) fn sparkline(scores: Vec<f64>, palette: &Palette) -> impl IntoElement {
    let color = palette.primary;
    canvas(
        |_, _, _| {},
        move |bounds, (), window, _| {
            if scores.len() < 2 {
                return;
            }
            let top = scores.iter().copied().fold(1., f64::max) * 1.25;
            let width = bounds.size.width.as_f32();
            let height = bounds.size.height.as_f32() - 2.;
            let at = |index: usize, score: f64| {
                point(
                    bounds.origin.x + px(width * index as f32 / (scores.len() - 1) as f32),
                    bounds.origin.y + px(2. + height * (1. - (score / top) as f32)),
                )
            };
            let mut area = PathBuilder::fill();
            area.move_to(point(bounds.origin.x, bounds.bottom()));
            for (index, score) in scores.iter().enumerate() {
                area.line_to(at(index, *score));
            }
            area.line_to(point(bounds.right(), bounds.bottom()));
            area.close();
            if let Ok(path) = area.build() {
                window.paint_path(path, tint(color, Tint::Light));
            }
            let mut line = PathBuilder::stroke(px(2.));
            line.move_to(at(0, scores[0]));
            for (index, score) in scores.iter().enumerate().skip(1) {
                line.line_to(at(index, *score));
            }
            if let Ok(path) = line.build() {
                window.paint_path(path, color);
            }
        },
    )
    .w_full()
    .h(px(44.))
}

#[cfg(test)]
mod tests {
    use super::judged;
    use super::length_label;
    use super::record_variant;
    use crate::voice::VoiceOutcome;

    #[test]
    fn a_spoken_answer_is_judged_against_what_was_asked() {
        assert_eq!(judged(true, Some("e4"), "e4"), VoiceOutcome::Unclear);
        assert_eq!(judged(true, None, "e4"), VoiceOutcome::Unclear);
        assert_eq!(judged(false, None, "e4"), VoiceOutcome::Invalid);
        assert_eq!(judged(false, Some("e4"), "e4"), VoiceOutcome::Correct);
        assert_eq!(judged(false, Some("e5"), "e4"), VoiceOutcome::Wrong);
    }

    #[test]
    fn records_keep_their_names_per_length() {
        assert_eq!(record_variant("find", 30, 30), "find");
        assert_eq!(record_variant("find", 120, 30), "find-120s");
        assert_eq!(length_label(60), "1 min");
        assert_eq!(length_label(0), "∞");
    }
}
