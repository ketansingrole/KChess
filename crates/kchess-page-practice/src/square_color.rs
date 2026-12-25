use kchess_ui::direction::LogicalEdges as _;
use kchess_ui::space;
use kchess_ui::text;
use kchess_ui::theme::chess;
use kchess_ui::theme::font;
use std::time::Duration;

use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::{Sizable as _, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use kchess_contracts::types::RunKind;
use kchess_ui::direction::h_flex;

use super::coordinates::random_square;
use super::run::{self, Drill, DrillRun, Stage, Tally};
use crate::theme::{Palette, Tint, radii, tint};
use crate::voice::control::{BarSpec, Control, DrillLog};
use crate::voice::{Attempt, VoiceEvent, VoiceSource};
use crate::widgets;
use crate::widgets::KeyboardFocus as _;
use crate::widgets::Pressable as _;
use kchess_ui::icon;
use kchess_ui_nav::play_layout::{PAGE_BOTTOM, PANEL_MAX, side_padding};

const FLASH: Duration = Duration::from_millis(300);
const COLOR_GRAMMAR: [&str; 3] = ["light", "dark", "[unk]"];

use kchess_domain::training::board_vision::square_color;
use kchess_ui::theme::font::TextRole as _;

pub struct SquareColors {
    run: DrillRun,
    tally: Tally,
    square: String,
    flash: Option<bool>,
    flash_timer: Option<Task<()>>,
    voice: Control,
    voice_log: DrillLog,
    question: u32,
    _subscriptions: Vec<Subscription>,
}

fn heard_color(text: &str) -> Option<&'static str> {
    let text = text.to_lowercase();
    let words: Vec<&str> = text.split_whitespace().collect();
    ["light", "dark"]
        .into_iter()
        .find(|color| words.contains(color))
}

fn grammar() -> Vec<String> {
    COLOR_GRAMMAR.map(String::from).to_vec()
}

impl SquareColors {
    pub(crate) fn new(cx: &mut Context<Self>) -> SquareColors {
        let voice = crate::voice::handle(cx);
        let subscriptions = vec![
            cx.subscribe(&voice, |this, _, event: &VoiceEvent, cx| {
                this.voice_heard(event, cx)
            }),
            cx.observe(&voice, |this, _, cx| {
                if this.voice.ready_to_start(cx) {
                    this.start(cx);
                }
                cx.notify();
            }),
        ];
        SquareColors {
            run: DrillRun::loaded(RunKind::SquareColor, cx),
            tally: Tally::default(),
            square: "e4".into(),
            flash: None,
            flash_timer: None,
            voice: Control::new(false, cx),
            voice_log: DrillLog::default(),
            question: 0,
            _subscriptions: subscriptions,
        }
    }

    fn sync_voice(&mut self, cx: &mut Context<Self>) {
        let running = self.run.running();
        self.voice.sync(grammar(), running, cx);
    }

    fn voice_heard(&mut self, event: &VoiceEvent, cx: &mut Context<Self>) {
        if !self.voice.owns(event) || !self.run.running() {
            return;
        }
        let (heard, missed) = match event {
            VoiceEvent::Heard { heard, .. } => (heard, false),
            VoiceEvent::Missed { heard, .. } => (heard, true),
        };
        let expected = square_color(&self.square);
        let color = (!missed).then(|| heard_color(&heard.text)).flatten();
        let outcome = run::judged(missed, color, expected);
        let attempt = Attempt {
            source: VoiceSource::SquareColor,
            heard,
            outcome,
            parsed: color,
            expected: Some(expected),
            fen: None,
        };
        self.voice_log.log(&attempt, &self.question.to_string(), cx);
        if missed {
            return;
        }
        let Some(color) = color else {
            self.voice.feedback = Some(text::practice::SAY_LIGHT_OR_DARK.into());
            cx.notify();
            return;
        };
        self.answer(color, cx);
        let verdict = if color == expected {
            text::practice::RIGHT
        } else {
            text::practice::NOT_RIGHT
        };
        self.voice.feedback = Some(format!("{color} · {verdict}").into());
    }

    fn start(&mut self, cx: &mut Context<Self>) {
        if self.run.running() || self.voice.holds_start(cx) {
            cx.notify();
            return;
        }
        self.voice.feedback = None;
        self.question += 1;
        self.tally = Tally::default();
        self.square = random_square(None, None);
        self.run.begin(30, cx);
        self.sync_voice(cx);
        cx.notify();
    }

    fn answer(&mut self, color: &str, cx: &mut Context<Self>) {
        if !self.run.takes_answers() {
            return;
        }
        let correct = square_color(&self.square) == color;
        self.flash = Some(correct);
        self.flash_timer = Some(kchess_ui_app::timer::after(FLASH, cx, |this, cx| {
            this.flash = None;
            cx.notify();
        }));
        self.tally.record(correct);
        if !correct {
            crate::sound::play_at(crate::sound::Sound::LowTime, 0.5, cx);
        }
        self.question += 1;
        self.square = random_square(Some(&self.square), None);
        self.sync_voice(cx);
        cx.notify();
    }

    #[cfg(any(test, feature = "test-support"))]
    pub fn timer_count(&self) -> usize {
        usize::from(self.run.ticking()) + usize::from(self.flash_timer.is_some())
    }

    pub(crate) fn key(&mut self, event: &KeyDownEvent, _: &mut Window, cx: &mut Context<Self>) {
        if event.keystroke.modifiers.modified() {
            return;
        }
        match event.keystroke.key.as_str() {
            "l" => self.answer("light", cx),
            "d" => self.answer("dark", cx),
            _ => {}
        }
    }
}

impl Drill for SquareColors {
    fn run(&mut self) -> &mut DrillRun {
        &mut self.run
    }

    fn finish(&mut self, cx: &mut Context<Self>) {
        if !self.run.end() {
            return;
        }
        self.sync_voice(cx);
        cx.notify();
        let run = run::input(
            RunKind::SquareColor,
            "standard",
            f64::from(self.tally.score),
            [
                ("mistakes", self.tally.mistakes.into()),
                ("accuracy", self.tally.accuracy().into()),
            ],
        );
        self.run.save(run, cx);
    }
}

impl Render for SquareColors {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let palette = *cx.global::<Palette>();
        let stage = self.render_stage(&palette);
        let answers = if self.run.running() {
            h_flex()
                .gap(space::S)
                .child(answer(
                    ("answer-light", text::practice::LIGHT.as_str(), "L"),
                    true,
                    &palette,
                    cx,
                ))
                .child(answer(
                    ("answer-dark", text::practice::DARK.as_str(), "D"),
                    false,
                    &palette,
                    cx,
                ))
        } else {
            h_flex().child(
                Button::new("square-colors-start")
                    .primary()
                    .large()
                    .flex_1()
                    .icon(icon("play"))
                    .label(if self.run.stage() == Stage::Over {
                        text::practice::PLAY_AGAIN
                    } else {
                        text::practice::START
                    })
                    .loading(self.voice.waiting_to_start())
                    .on_click(cx.listener(|this, _, _, cx| this.start(cx))),
            )
        };
        let card = widgets::card(&palette)
            .id("square-colors-card")
            .test_support()
            .w_full()
            .max_w(PANEL_MAX)
            .child(widgets::caption(
                text::practice::NAME_EACH_SQUARES_COLOUR_30_SECONDS,
                &palette,
            ))
            .child(
                v_flex()
                    .items_center()
                    .justify_center()
                    .gap(space::S)
                    .min_h(px(220.))
                    .my(space::L)
                    .rounded(radii::BOX)
                    .when(self.flash == Some(true), |stage| {
                        stage.bg(tint(palette.win, Tint::Soft))
                    })
                    .when(self.flash == Some(false), |stage| {
                        stage.bg(tint(palette.loss, Tint::Soft))
                    })
                    .children(stage),
            )
            .child(answers)
            .child(div().mt(space::L).child(self.voice.bar(
                cx.entity().downgrade(),
                |this: &mut Self| &mut this.voice,
                BarSpec {
                    id: "square-colors-voice",
                    hint: text::practice::SAY_LIGHT_OR_DARK.as_str(),
                    active: self.run.running(),
                    grammar: grammar(),
                },
                cx,
            )));
        div()
            .id("square-colors")
            .size_full()
            .overflow_y_scroll()
            .child(
                v_flex()
                    .size_full()
                    .items_center()
                    .justify_center()
                    .px(side_padding(window))
                    .pb(PAGE_BOTTOM)
                    .child(card),
            )
    }
}

impl SquareColors {
    fn render_stage(&self, palette: &Palette) -> Vec<AnyElement> {
        let best = self.run.best("standard");
        let muted = |text: String| div().text_color(palette.text_muted).child(text);
        match self.run.stage() {
            Stage::Running => vec![
                div()
                    .text_heading()
                    .text_color(if self.run.low() {
                        palette.loss
                    } else {
                        palette.text_muted
                    })
                    .child(self.run.clock())
                    .into_any_element(),
                div()
                    .id("square-prompt")
                    .test_support()
                    .aria_label(self.square.clone())
                    .text_giant()
                    .line_height(relative(1.))
                    .child(self.square.clone())
                    .into_any_element(),
                muted(text::practice::correct(self.tally.score))
                    .id("square-score")
                    .test_support()
                    .aria_label(text::practice::correct(self.tally.score))
                    .into_any_element(),
            ],
            Stage::Over => vec![
                div()
                    .text_hero()
                    .child(text::practice::correct(self.tally.score))
                    .into_any_element(),
                muted(text::practice::accuracy(self.tally.accuracy())).into_any_element(),
                if self.run.is_best() {
                    div()
                        .text_color(palette.success)
                        .child(text::practice::NEW_PERSONAL_BEST)
                        .into_any_element()
                } else {
                    muted(text::practice::best_so_far(
                        &best.unwrap_or(f64::from(self.tally.score)),
                    ))
                    .into_any_element()
                },
            ],
            Stage::Idle => vec![
                div()
                    .text_hero()
                    .child(text::practice::READY)
                    .into_any_element(),
                muted(text::practice::best_3(
                    best.map_or_else(|| "—".to_string(), |best| best.to_string()),
                ))
                .into_any_element(),
            ],
        }
    }
}

fn shortcut_key(key: &'static str, palette: &Palette) -> Div {
    div()
        .margin_start(space::S_NUDGE)
        .px(space::XS)
        .rounded(radii::SMALL)
        .border_1()
        .border_color(palette.border_accented)
        .text_size(font::CAPTION)
        .child(key)
}

fn answer(
    (id, label, shortcut): (&'static str, &'static str, &'static str),
    light: bool,
    palette: &Palette,
    cx: &Context<SquareColors>,
) -> impl IntoElement + use<> {
    let (bg, fg) = if light {
        (chess::light_square(), chess::light_square_text())
    } else {
        (palette.highlighted, palette.bg)
    };
    let color: &'static str = if light { "light" } else { "dark" };
    h_flex()
        .id(id)
        .test_support()
        .role(Role::Button)
        .keyboard_focus(palette.primary)
        .aria_label(label)
        .flex_1()
        .h(px(44.))
        .justify_center()
        .gap(space::S)
        .rounded(radii::BOX)
        .border_1()
        .border_color(if light { palette.border_accented } else { bg })
        .bg(bg)
        .text_color(fg)
        .text_title()
        .cursor_pointer()
        .pressable_fade(0.9)
        .on_click(cx.listener(move |this, _, _, cx| this.answer(color, cx)))
        .child(label)
        .child(shortcut_key(shortcut, palette))
}

#[cfg(test)]
mod tests {
    use super::Drill as _;
    use super::heard_color;
    use super::square_color;
    use kchess_contracts::calls;
    use kchess_contracts::types::RunKind;
    use kchess_contracts::types::RunSaved;
    use kchess_contracts::types::RunSummary;
    use serde_json::json;

    #[test]
    fn a_phrase_names_the_colour_said_anywhere_in_it() {
        assert_eq!(heard_color("Light"), Some("light"));
        assert_eq!(heard_color("it is dark"), Some("dark"));
        assert_eq!(heard_color("darkness"), None, "a whole word");
        assert_eq!(heard_color(""), None);
    }

    fn summary() -> RunSummary {
        serde_json::from_value(json!({
            "kind": RunKind::SquareColor, "best": { "standard": { "score": 7, "playedAt": 0 } },
            "recent": [], "total": 1,
        }))
        .expect("a summary")
    }

    #[gpui_kit::test]
    fn a_run_scores_each_colour_and_saves_its_score(cx: &mut gpui_kit::TestAppContext) {
        use gpui_kit::AppContext as _;
        let (mut app, script) = kchess_ui_board::testing::Started::scripted(cx);
        script.answer::<calls::RunSummary>(summary());
        script.answer::<calls::SaveRun>(RunSaved {
            summary: summary(),
            is_best: false,
        });
        let drill = app.with_window(|_, cx| cx.new(super::SquareColors::new));
        app.cx().run_until_parked();
        app.with_window(|_, cx| {
            drill.update(cx, |drill, cx| {
                assert_eq!(drill.run.best("standard"), Some(7.));
                drill.answer("light", cx);
                assert_eq!(drill.tally.score + drill.tally.mistakes, 0, "no run yet");
                drill.start(cx);
                let right = square_color(&drill.square);
                drill.answer(right, cx);
                assert_eq!(drill.flash, Some(true));
                let wrong = if square_color(&drill.square) == "light" {
                    "dark"
                } else {
                    "light"
                };
                drill.answer(wrong, cx);
                assert_eq!(drill.flash, Some(false));
                assert_eq!((drill.tally.score, drill.tally.mistakes), (1, 1));
                let said = square_color(&drill.square);
                let heard = drill.voice.hear_clearly(said);
                drill.voice_heard(&heard, cx);
                assert_eq!((drill.tally.score, drill.tally.mistakes), (2, 1));
                let heard = drill.voice.hear_clearly("purple");
                drill.voice_heard(&heard, cx);
                assert_eq!((drill.tally.score, drill.tally.mistakes), (2, 1));
                assert!(drill.voice.feedback.is_some(), "asked to say a colour");
                assert_eq!(drill.timer_count(), 2, "the clock and the flash");
                drill.finish(cx);
            })
        });
        app.cx().run_until_parked();
        let saved = script.calls::<calls::SaveRun>();
        assert_eq!(saved.len(), 1, "{saved:?}");
        assert_eq!(saved[0][0]["score"], 2);
        assert_eq!(saved[0][0]["detail"]["mistakes"], 1);
        app.with_window(|_, cx| assert!(!drill.read(cx).run.running()));
    }

    #[gpui_kit::test]
    fn a_spoken_answer_is_judged_in_the_chosen_language(cx: &mut gpui_kit::TestAppContext) {
        use gpui_kit::AppContext as _;
        use kchess_ui::text::{Language, use_language_on_this_thread};
        let (mut app, script) = kchess_ui_board::testing::Started::scripted(cx);
        script.answer::<calls::RunSummary>(summary());
        let drill = app.with_window(|_, cx| cx.new(super::SquareColors::new));
        app.cx().run_until_parked();
        use_language_on_this_thread(Some(Language::German));
        let (color, said) = app.with_window(|_, cx| {
            drill.update(cx, |drill, cx| {
                drill.start(cx);
                let color = square_color(&drill.square);
                let heard = drill.voice.hear_clearly(color);
                drill.voice_heard(&heard, cx);
                (color, drill.voice.feedback.clone())
            })
        });
        use_language_on_this_thread(None);
        assert_eq!(said, Some(format!("{color} · richtig").into()));
    }
}
