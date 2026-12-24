use super::*;
use kchess_ui::space;
use kchess_ui::text;
use kchess_ui::theme::font;
use kchess_ui::theme::font::TextRole as _;

impl LocalPage {
    pub(super) fn clock_snapshot(&self) -> Snapshot {
        Snapshot {
            source: HistoryKind::Clock,
            setup: Setup::standard(),
            moves: Vec::new(),
            white: text::local::BOTTOM_PLAYER.into(),
            black: text::local::TOP_PLAYER.into(),
            result: kchess_domain::result::GameResult::Unknown,
            reason: self.clock.reason().english(),
            time_control: self.clock.time_control(),
            clock_summary: Some(self.clock.summary()),
        }
    }

    fn clock_changed(&mut self, cx: &mut Context<Self>) {
        if self.clock.running.is_some() && self.clock_ticker.is_none() {
            self.clock_ticker = Some(crate::timer::every(crate::timer::TICK, cx, |this, cx| {
                let now = this.now();
                if this.clock.expire(now) {
                    crate::sound::play(crate::sound::Sound::LowTime, cx);
                    this.clock_flagged(cx);
                }
                let shown =
                    [Side::Top, Side::Bottom].map(|side| clock_face(this.clock.left(side, now)));
                if this.clock_faces.changed(shown) {
                    cx.notify();
                }
                true
            }));
        } else if self.clock.running.is_none() {
            self.clock_ticker = None;
        }
        cx.notify();
    }

    fn clock_flagged(&mut self, cx: &mut Context<Self>) {
        let (source, has_play) = (self.clock_snapshot(), self.clock.has_play());
        if let Some(history) = &mut self.clock_history {
            history.save(true, source, has_play, cx);
        }
        self.clock_changed(cx);
    }

    fn press(&mut self, side: Side, cx: &mut Context<Self>) {
        if self.clock.press(side, self.now()) {
            crate::sound::play(crate::sound::Sound::LowTime, cx);
            self.clock_flagged(cx);
        }
        self.clock_changed(cx);
    }

    fn start_or_pause(&mut self, cx: &mut Context<Self>) {
        let now = self.now();
        let fell = if self.clock.running.is_some() {
            self.clock.pause(now)
        } else {
            if self.clock.flagged.is_some() {
                self.reset_clock_history(cx);
            }
            self.clock.start(now)
        };
        if fell {
            crate::sound::play(crate::sound::Sound::LowTime, cx);
            self.clock_flagged(cx);
        }
        self.clock_changed(cx);
    }

    fn reset_clock(&mut self, cx: &mut Context<Self>) {
        self.reset_clock_history(cx);
        self.clock.reset();
        self.clock_changed(cx);
    }

    fn reset_clock_history(&mut self, cx: &mut Context<Self>) {
        let (source, has_play) = (self.clock_snapshot(), self.clock.has_play());
        if let Some(history) = &mut self.clock_history {
            history.reset(source, has_play, cx);
        }
    }

    pub(super) fn configure_clock(&mut self, cx: &mut Context<Self>) {
        let typed = self
            .clock_inputs
            .each_ref()
            .map(|input| input.read(cx).value().to_string());
        let config = clock_config(self.clock.config, typed.each_ref().map(String::as_str));
        self.clock.configure(config);
        cx.notify();
    }

    pub(super) fn clock_key(
        &mut self,
        event: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !crate::board::page_has_keys(&self.focus, window, cx)
            || event.keystroke.modifiers.modified()
        {
            return;
        }
        let Some(action) = page_key(CLOCK_KEYS, &event.keystroke.key) else {
            return;
        };
        match action {
            ClockKey::Press => match self.clock.running {
                Some(side) => self.press(side, cx),
                None if self.clock.flagged.is_none() => self.start_or_pause(cx),
                None => {}
            },
            ClockKey::Pause => {
                if self.clock.running.is_some() {
                    self.start_or_pause(cx);
                }
            }
        }
        cx.stop_propagation();
    }

    fn rotation(side: Side, cx: &App) -> u16 {
        let turned = crate::prefs::get(cx).clock_rotation.unwrap_or_default();
        quarter_turn(if side == Side::Top {
            turned.top
        } else {
            turned.bottom
        })
    }

    fn rotate_quarter_clockwise(side: Side, cx: &mut App) {
        let mut turned = crate::prefs::get(cx).clock_rotation.unwrap_or_default();
        let degrees = f64::from(next_quarter_turn(Self::rotation(side, cx)));
        if side == Side::Top {
            turned.top = degrees;
        } else {
            turned.bottom = degrees;
        }
        crate::prefs::set(cx, ViewPreference::ClockRotation(Some(turned)));
    }

    fn clock_face(
        &mut self,
        (side, index): (Side, usize),
        now: f64,
        digits: Pixels,
        palette: &Palette,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let time = format_clock(self.clock.left(side, now));
        let state = face_state(&self.clock, side);
        let (background, foreground) = match face_tone(&self.clock, side, &time) {
            FaceTone::Alarm => (palette.error, palette.bg),
            FaceTone::Running => (palette.primary, palette.bg),
            FaceTone::Idle => (palette.elevated, palette.text),
        };
        let moves = self.clock.moves.get(side);
        let rotation = Self::rotation(side, cx);
        if rotation == 0
            // gpui-lints: allow(assign_in_render) a cache of textures drawn at the window's scale, let go once unturned
            && let Some((_, old)) = self.turned.remove(&index)
        {
            cx.drop_image(old, Some(window));
        }
        let turned = (rotation != 0).then(|| {
            let lines = [
                (text::local::player(index), 14., true, 0.75),
                (time.clone(), 120., true, 1.),
                (
                    text::local::moves_count(text::Count::of(moves as f64)),
                    14.,
                    false,
                    0.75,
                ),
                (state.to_string(), 12., true, 1.),
            ];
            self.turned_face(index, lines, foreground, rotation, window, cx)
        });
        let content = v_flex()
            .items_center()
            .gap(space::M)
            .child(
                div()
                    .text_label()
                    .opacity(kchess_ui::theme::fade::SUBDUED)
                    .child(text::local::player(index)),
            )
            .child(crate::widgets::timer(time.clone(), digits))
            .child(
                div()
                    .text_size(font::LARGE)
                    .opacity(kchess_ui::theme::fade::SUBDUED)
                    .child(text::local::moves_count(text::Count::of(moves as f64))),
            )
            .child(
                div()
                    .text_size(font::SMALL)
                    .font_weight(FontWeight::MEDIUM)
                    .child(state),
            );
        div()
            .id(("clock-face", index))
            .test_support()
            .role(Role::Button)
            .keyboard_focus(palette.primary)
            .flex_1()
            .min_w_0()
            .min_h_0()
            .flex()
            .items_center()
            .justify_center()
            .overflow_hidden()
            .rounded(radii::BOX)
            .border_1()
            .border_color(palette.border)
            .bg(background)
            .text_color(foreground)
            .cursor_pointer()
            .on_click(cx.listener(move |this, _, _, cx| this.press(side, cx)))
            .aria_label(text::local::player_clock_press_after_your_move(
                index, &time,
            ))
            .map(|face| match turned.flatten() {
                Some(image) => face.child(image),
                None => face.child(content),
            })
    }

    fn turned_face(
        &mut self,
        index: usize,
        lines: [(String, f32, bool, f32); 4],
        foreground: Hsla,
        rotation: u16,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<Img> {
        let rgb = Rgba::from(foreground);
        let color = format!(
            "#{:02x}{:02x}{:02x}",
            (rgb.r * 255.).round() as u8,
            (rgb.g * 255.).round() as u8,
            (rgb.b * 255.).round() as u8
        );
        let key = format!("{lines:?}{color}{rotation}");
        let image = match self.turned.get(&index) {
            Some((shown, image)) if *shown == key => Some(image.clone()),
            _ => kchess_ui_board::game_image::rotated_text_image(
                &lines.map(
                    |(text, size, bold, opacity)| kchess_ui_board::game_image::TextLine {
                        text,
                        size,
                        bold,
                        opacity,
                    },
                ),
                &color,
                rotation,
                window.scale_factor(),
            )
            .ok()
            .inspect(|image| {
                // gpui-lints: allow(assign_in_render) a cache of textures drawn at the window's scale, made as drawn
                if let Some((_, old)) = self.turned.insert(index, (key, image.clone())) {
                    cx.drop_image(old, Some(window));
                }
            }),
        };
        image.map(|image| {
            img(image)
                .size_full()
                .p(space::L)
                .object_fit(ObjectFit::Contain)
        })
    }

    fn render_clock_panel(
        &self,
        board_size: Pixels,
        palette: &Palette,
        cx: &Context<Self>,
    ) -> impl IntoElement + use<> {
        use kchess_ui::text::local::{
            CLOCK_LAYOUT, INCREMENT, INCREMENT_IN_SECONDS, LAYOUT, MINUTES_UNIT, PAUSE, PLAYER_1,
            PLAYER_1_MINUTES, PLAYER_2, PLAYER_2_MINUTES, RESET, ROTATE, SECONDS_UNIT,
            SPACE_SWITCHES_TURNS_P_PAUSES, START,
        };
        let number = |input, name, unit| number_field(input, name, unit, palette);
        let row = |title: text::Message, control: AnyElement| {
            widgets::setting_row(widgets::setting_info(title, None, palette), control)
        };
        let [top_minutes, bottom_minutes, increment] = &self.clock_inputs;
        let rotate = h_flex()
            .gap(space::S)
            .children(
                [(Side::Top, 1usize), (Side::Bottom, 2)].map(|(side, index)| {
                    let degrees = Self::rotation(side, cx);
                    Button::new(("clock-rotate", index))
                        .small()
                        .outline()
                        .icon(icon("rotate-cw"))
                        .label(format!("{index} · {degrees}°"))
                        .accessibility_label(text::local::rotate_player_clock_currently_degrees(
                            index, degrees,
                        ))
                        .on_click(cx.listener(move |_, _, _, cx| {
                            Self::rotate_quarter_clockwise(side, cx);
                            cx.notify();
                        }))
                }),
            );
        let running = self.clock.running.is_some();
        let zen = crate::settings::frontend(cx).zen_mode;
        widgets::side_panel(palette)
            .id("local-clock-panel")
            .h(self.layout.panel_height(board_size))
            .flex_1()
            .min_w(PANEL_MIN)
            .max_w(if zen { PANEL_ZEN } else { PANEL_MAX })
            .child(widgets::setting_list(
                [
                    row(
                        PLAYER_1,
                        number(top_minutes, PLAYER_1_MINUTES, MINUTES_UNIT).into_any_element(),
                    ),
                    row(
                        PLAYER_2,
                        number(bottom_minutes, PLAYER_2_MINUTES, MINUTES_UNIT).into_any_element(),
                    ),
                    row(
                        INCREMENT,
                        number(increment, INCREMENT_IN_SECONDS, SECONDS_UNIT).into_any_element(),
                    ),
                    row(
                        LAYOUT,
                        div()
                            .w(px(160.))
                            .child(
                                Select::new(&self.clock_layout)
                                    .small()
                                    .accessibility_label(CLOCK_LAYOUT),
                            )
                            .into_any_element(),
                    ),
                    row(ROTATE, rotate.into_any_element()),
                ],
                palette,
            ))
            .child(div().flex_1())
            .child(
                h_flex()
                    .gap(space::S)
                    .pt(space::M)
                    .border_t_1()
                    .border_color(palette.border)
                    .child(
                        Button::new("clock-reset")
                            .outline()
                            .flex_1()
                            .icon(icon("rotate-ccw"))
                            .label(RESET)
                            .on_click(cx.listener(|this, _, _, cx| this.reset_clock(cx))),
                    )
                    .child(
                        Button::new("clock-start")
                            .primary()
                            .flex_1()
                            .icon(if running { icon("pause") } else { icon("play") })
                            .label(if running { PAUSE } else { START })
                            .tooltip(SPACE_SWITCHES_TURNS_P_PAUSES)
                            .on_click(cx.listener(|this, _, _, cx| this.start_or_pause(cx))),
                    ),
            )
    }

    pub(super) fn render_clock(
        &mut self,
        palette: &Palette,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let now = self.now();
        let vertical = clock_layout(cx) == ClockLayout::Vertical;
        let board_size = self.board_size(window, cx);
        let page_stacked = self.layout.is_stacked();
        let area = size(
            board_size,
            if page_stacked {
                board_size
            } else {
                self.layout.panel_height_px(board_size)
            },
        );
        let face_size = if vertical {
            size(area.width, (area.height - FACE_GAP) / 2.)
        } else {
            size((area.width - FACE_GAP) / 2., area.height)
        };
        let digits = digit_size_fitting_ten_minutes(face_size);
        let faces = if vertical { v_flex() } else { h_flex() }
            .id("local-clock-faces")
            .w(area.width)
            .h(area.height)
            .flex_none()
            .items_stretch()
            .gap(FACE_GAP)
            .child(self.clock_face((Side::Top, 1), now, digits, palette, window, cx))
            .child(self.clock_face((Side::Bottom, 2), now, digits, palette, window, cx));
        let panel = self.render_clock_panel(board_size, palette, cx);
        let tabs = mode_tabs(Mode::Clock, palette, cx).into_any_element();
        self.layout
            .render_under(
                "local-clock",
                tabs,
                faces,
                Some(panel.into_any_element()),
                window,
                cx,
            )
            .into_any_element()
    }
}

fn clock_config(current: Config, [top, bottom, increment]: [&str; 3]) -> Config {
    let read = |text: &str| {
        text.trim()
            .parse::<f64>()
            .ok()
            .filter(|value| (value * 60_000.).is_finite())
    };
    Config {
        minutes: read(top).filter(|m| *m >= 1.).unwrap_or(current.minutes),
        bottom_minutes: read(bottom)
            .filter(|m| *m >= 1.)
            .unwrap_or(current.bottom_minutes),
        increment: read(increment)
            .filter(|s| *s >= 0.)
            .unwrap_or(current.increment),
    }
}

fn quarter_turn(degrees: f64) -> u16 {
    (degrees as u16 / 90 * 90) % 360
}

fn next_quarter_turn(degrees: u16) -> u16 {
    (degrees + 90) % 360
}

fn digit_size_fitting_ten_minutes(face: Size<Pixels>) -> Pixels {
    ((face.width - px(32.)) / 3.2)
        .min((face.height - px(120.)) / 1.2)
        .clamp(px(36.), px(180.))
}

fn face_state(clock: &OtbClock, side: Side) -> &'static str {
    if clock.flagged == Some(side) {
        text::local::TIME_UP.as_str()
    } else if clock.running == Some(side) {
        text::local::YOUR_TURN.as_str()
    } else if clock.running.is_some() {
        text::local::WAITING.as_str()
    } else {
        text::local::READY.as_str()
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum FaceTone {
    Alarm,
    Running,
    Idle,
}

fn face_tone(clock: &OtbClock, side: Side, time: &str) -> FaceTone {
    let running = clock.running == Some(side);
    if clock.flagged == Some(side) || (running && widgets::low_time(time)) {
        FaceTone::Alarm
    } else if running {
        FaceTone::Running
    } else {
        FaceTone::Idle
    }
}

fn number_field(
    input: &Entity<InputState>,
    name: text::Message,
    unit: text::Message,
    palette: &Palette,
) -> Div {
    h_flex()
        .gap(space::S_NUDGE)
        .text_size(font::BODY)
        .text_color(palette.text_muted)
        .child(
            div()
                .w(px(64.))
                .child(Input::new(input).small().aria_label(name)),
        )
        .child(unit)
}

#[cfg(test)]
mod tests {
    use super::FaceTone;
    use super::OtbClock;
    use super::Side;
    use super::face_state;
    use super::face_tone;
    use super::quarter_turn;
    use super::{Config, clock_config};
    use kchess_domain::training::clock::format_clock;

    const SET: Config = Config {
        minutes: 5.,
        bottom_minutes: 5.,
        increment: 3.,
    };

    #[test]
    fn an_endless_or_undefined_time_keeps_the_time_set_before() {
        assert_eq!(clock_config(SET, ["inf", "infinity", "inf"]), SET);
        assert_eq!(clock_config(SET, ["NaN", "-inf", "nan"]), SET);
    }

    #[test]
    fn a_time_endless_once_counted_in_milliseconds_keeps_the_time_set_before() {
        assert_eq!(clock_config(SET, ["1e306", "1e306", "1e306"]), SET);
    }

    #[gpui_kit::test]
    fn the_chess_clock_runs_by_its_presses(cx: &mut gpui_kit::TestAppContext) {
        let (mut app, _script, page) = crate::tests::page(cx);
        app.with_window(|window, cx| {
            page.update(cx, |page, cx| {
                for (input, value) in page.clock_inputs.clone().iter().zip(["3", "2", "1"]) {
                    input.update(cx, |input, cx| input.set_value(value, window, cx));
                }
                page.configure_clock(cx);
                assert_eq!(
                    page.clock.config,
                    Config {
                        minutes: 3.,
                        bottom_minutes: 2.,
                        increment: 1.,
                    }
                );
                page.start_or_pause(cx);
                assert!(page.clock.running.is_some());
                assert!(page.clock_ticker.is_some(), "the faces tick");
                let first = page.clock.running.expect("a face runs");
                page.press(first, cx);
                assert_ne!(page.clock.running, Some(first), "the other face runs");
                assert!(page.clock.has_play());
                page.start_or_pause(cx);
                assert_eq!(page.clock.running, None, "paused");
                assert!(page.clock_ticker.is_none());
                page.reset_clock(cx);
                assert!(!page.clock.has_play());
                assert_eq!(super::LocalPage::rotation(Side::Top, cx), 0);
                let snapshot = page.clock_snapshot();
                assert_eq!(snapshot.white, "Bottom player");
            })
        });
    }

    #[test]
    fn typed_times_set_the_clock() {
        let config = clock_config(SET, [" 10 ", "3.5", "0"]);
        assert_eq!(
            config,
            Config {
                minutes: 10.,
                bottom_minutes: 3.5,
                increment: 0.,
            }
        );
    }

    #[test]
    fn a_field_that_is_not_a_time_keeps_the_time_set_before() {
        assert_eq!(clock_config(SET, ["", "five", "-1"]), SET);
    }

    #[test]
    fn minutes_under_one_keep_the_time_set_before() {
        let config = clock_config(SET, ["0.5", "0", "2"]);
        assert_eq!((config.minutes, config.bottom_minutes), (5., 5.));
        assert_eq!(config.increment, 2.);
    }

    #[test]
    fn exactly_one_minute_is_a_time() {
        assert_eq!(clock_config(SET, ["1", "1", "0"]).minutes, 1.);
    }

    #[test]
    fn a_turn_is_kept_to_whole_quarters_below_a_full_turn() {
        assert_eq!(quarter_turn(0.), 0);
        assert_eq!(quarter_turn(90.), 90);
        assert_eq!(quarter_turn(135.), 90);
        assert_eq!(quarter_turn(270.), 270);
        assert_eq!(quarter_turn(360.), 0);
        assert_eq!(quarter_turn(450.), 90);
        assert_eq!(quarter_turn(-90.), 0);
    }

    #[test]
    fn a_face_says_whose_turn_it_is() {
        let mut clock = OtbClock::default();
        assert_eq!(face_state(&clock, Side::Top), "Ready");
        assert_eq!(face_state(&clock, Side::Bottom), "Ready");

        clock.press(Side::Top, 0.);
        assert_eq!(face_state(&clock, Side::Bottom), "Your turn");
        assert_eq!(face_state(&clock, Side::Top), "Waiting");

        clock.pause(1000.);
        assert_eq!(face_state(&clock, Side::Bottom), "Ready");
    }

    #[test]
    fn the_face_whose_flag_fell_says_time_up() {
        let mut clock = OtbClock::default();
        clock.press(Side::Top, 0.);
        assert!(clock.expire(5. * 60_000.));
        assert_eq!(face_state(&clock, Side::Bottom), "Time up");
        assert_eq!(face_state(&clock, Side::Top), "Ready");
        assert_eq!(face_tone(&clock, Side::Bottom, "0:00.0"), FaceTone::Alarm);
    }

    #[test]
    fn the_running_face_turns_red_only_in_its_last_ten_seconds() {
        let mut clock = OtbClock::default();
        clock.press(Side::Top, 0.);
        let at = |millis: f64| format_clock(millis);
        assert_eq!(
            face_tone(&clock, Side::Bottom, &at(10_000.)),
            FaceTone::Running
        );
        assert_eq!(
            face_tone(&clock, Side::Bottom, &at(9_900.)),
            FaceTone::Alarm
        );

        assert_eq!(face_tone(&clock, Side::Top, &at(9_900.)), FaceTone::Idle);
    }
}
