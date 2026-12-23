use super::*;
use crate::space;
use crate::theme::font;
use crate::theme::icon_size;
use gpui_kit::component::animation::EffectTransition;

pub fn spinner(size: SpinnerSize) -> Busy {
    Busy {
        size: size.pixels(),
        color: None,
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SpinnerSize {
    BesideCaption,
    BesideText,
    Page,
}

impl SpinnerSize {
    pub const fn pixels(self) -> Pixels {
        match self {
            SpinnerSize::BesideCaption => icon_size::TINY,
            SpinnerSize::BesideText => icon_size::MEDIUM,
            SpinnerSize::Page => icon_size::HUGE,
        }
    }
}

#[derive(IntoElement)]
pub struct Busy {
    size: Pixels,
    color: Option<Hsla>,
}

impl Busy {
    pub fn color(mut self, color: Hsla) -> Busy {
        self.color = Some(color);
        self
    }

    pub(crate) fn turns(cx: &App) -> bool {
        !cx.reduce_motion()
    }

    pub fn on(
        self,
        button: gpui_kit::component::button::Button,
        cx: &App,
    ) -> gpui_kit::component::button::Button {
        if Busy::turns(cx) {
            button.icon(self.turning())
        } else {
            button.icon(icon("hourglass"))
        }
    }

    fn turning(&self) -> gpui_kit::component::spinner::Spinner {
        gpui_kit::component::spinner::Spinner::new()
            .icon(icon("loader-circle"))
            .with_size(self.size)
            .ease(gpui::Easing::Linear)
            .when_some(self.color, |spinner, color| spinner.color(color))
    }
}

impl RenderOnce for Busy {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        if Busy::turns(cx) {
            self.turning().into_any_element()
        } else {
            icon("hourglass")
                .size(self.size)
                .flex_none()
                .when_some(self.color, |glyph, color| glyph.text_color(color))
                .into_any_element()
        }
    }
}

pub fn progress_bar(id: impl Into<ElementId>, share: Option<f32>, palette: &Palette) -> Div {
    let filled = share.map_or(0.1, |share| share.clamp(0., 1.));
    let fill = palette.primary;
    div()
        .h(px(8.))
        .w_full()
        .rounded_full()
        .bg(palette.accented)
        .child(Glide {
            id: id.into(),
            target: filled,
            draw: Box::new(move |share| {
                div()
                    .id("progress-fill")
                    .test_support()
                    .h_full()
                    .rounded_full()
                    .bg(fill)
                    .w(relative(share))
                    .into_any_element()
            }),
        })
}

pub(crate) const FILL_GLIDE: std::time::Duration = crate::motion::MEDIUM;

struct Glide {
    id: ElementId,
    target: f32,
    draw: Box<dyn Fn(f32) -> AnyElement>,
}

struct GlideState {
    from: f32,
    to: f32,
    start: std::time::Instant,
}

impl GlideState {
    fn at(&self, now: std::time::Instant) -> (f32, bool) {
        let elapsed = now.saturating_duration_since(self.start).as_secs_f32();
        let t = (elapsed / FILL_GLIDE.as_secs_f32()).min(1.);
        (self.from + (self.to - self.from) * t, t >= 1.)
    }
}

impl Element for Glide {
    type RequestLayoutState = AnyElement;
    type PrepaintState = ();

    fn id(&self) -> Option<ElementId> {
        Some(self.id.clone())
    }

    fn source_location(&self) -> Option<&'static core::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        id: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, AnyElement) {
        let now: std::time::Instant = cx.background_executor().now();
        let target = self.target;
        let reduce = cx.reduce_motion();
        let value = id.map_or(target, |id| {
            window.with_element_state(id, |state: Option<GlideState>, window| {
                let mut state = state.unwrap_or(GlideState {
                    from: target,
                    to: target,
                    start: now,
                });
                if state.to != target {
                    let (here, _) = state.at(now);
                    state = GlideState {
                        from: if reduce { target } else { here },
                        to: target,
                        start: now,
                    };
                }
                let (value, arrived) = if reduce {
                    (target, true)
                } else {
                    state.at(now)
                };
                if !arrived {
                    window.request_animation_frame();
                }
                (value, state)
            })
        });
        let mut element = (self.draw)(value);
        (element.request_layout(window, cx), element)
    }

    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        _: Bounds<Pixels>,
        element: &mut AnyElement,
        window: &mut Window,
        cx: &mut App,
    ) {
        element.prepaint(window, cx);
    }

    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        _: Bounds<Pixels>,
        element: &mut AnyElement,
        _: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) {
        element.paint(window, cx);
    }
}

pub fn is_escape(event: &KeyDownEvent) -> bool {
    event.keystroke.key == "escape" && !event.keystroke.modifiers.modified()
}

pub fn low_time(text: &str) -> bool {
    text.starts_with("0:0") && text.contains('.')
}

pub fn spoken_time(text: &str) -> String {
    let parts: Vec<&str> = text.split(':').collect();
    let numbers: Option<Vec<f64>> = parts.iter().map(|part| part.parse().ok()).collect();
    let (hours, minutes, seconds) = match numbers.as_deref() {
        Some([minutes, seconds]) => (0., *minutes, *seconds),
        Some([hours, minutes, seconds]) => (*hours, *minutes, *seconds),
        _ => return text.to_string(),
    };
    let amount = |count: f64| {
        let digits = if count.fract() == 0. { 0 } else { 1 };
        text::Decimal::new(count, digits)
    };
    let mut said = Vec::new();
    if hours > 0. {
        said.push(text::spoken_hours(amount(hours)));
    }
    if minutes > 0. {
        said.push(text::spoken_minutes(amount(minutes)));
    }
    if seconds > 0. || said.is_empty() {
        said.push(text::spoken_seconds(amount(seconds)));
    }
    said.join(" ")
}

pub(crate) const BANNER_ENTER: std::time::Duration = crate::motion::SHORT;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Tone {
    Plain,
    Win,
    Loss,
    Alert,
}

#[derive(IntoElement)]
pub struct StatusBanner {
    tone: Tone,
    glyph: Option<Icon>,
    busy: bool,
    title: SharedString,
    detail: Option<SharedString>,
    extra: Option<AnyElement>,
    announce: bool,
    enter: bool,
}

impl StatusBanner {
    pub fn new(tone: Tone, glyph: Icon, title: SharedString) -> StatusBanner {
        StatusBanner {
            tone,
            glyph: Some(glyph),
            busy: false,
            title,
            detail: None,
            extra: None,
            announce: false,
            enter: false,
        }
    }

    pub fn busy(mut self, busy: bool) -> StatusBanner {
        self.busy = busy;
        self
    }

    pub fn turn(title: SharedString) -> StatusBanner {
        StatusBanner {
            tone: Tone::Plain,
            glyph: None,
            busy: false,
            title,
            detail: None,
            extra: None,
            announce: false,
            enter: false,
        }
    }

    pub fn reviewing(back: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static) -> StatusBanner {
        StatusBanner::turn(text::EARLIER_POSITION.text()).extra(back_to_game(back))
    }

    pub fn announce(mut self) -> StatusBanner {
        self.announce = true;
        self
    }

    pub fn enter(mut self) -> StatusBanner {
        self.enter = true;
        self
    }

    pub fn detail(mut self, detail: SharedString) -> StatusBanner {
        self.detail = Some(detail);
        self
    }

    pub fn extra(mut self, extra: AnyElement) -> StatusBanner {
        self.extra = Some(extra);
        self
    }
}

impl RenderOnce for StatusBanner {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let palette = *cx.global::<Palette>();
        let (background, icon_color) = match self.tone {
            Tone::Plain => (palette.accented, palette.text),
            Tone::Win => (tint(palette.win, crate::theme::Tint::Light), palette.win),
            Tone::Loss => (tint(palette.loss, crate::theme::Tint::Light), palette.loss),
            Tone::Alert => (
                tint(palette.warning, crate::theme::Tint::Light),
                palette.text,
            ),
        };
        let plain = self.glyph.is_none();
        let enter = self
            .enter
            .then(|| SharedString::from(format!("status-enter-{}", self.title)));
        let banner = h_flex()
            .id("status-banner")
            .test_support()
            .role(Role::Status)
            .aria_label(self.title.clone())
            .when_some(self.detail.clone(), |banner, detail| {
                banner.aria_description(detail)
            })
            .items_center()
            .gap(space::S)
            .flex_none()
            .when(plain, |banner| banner.h(px(24.)).text_size(font::LARGE))
            .when(!plain, |banner| {
                banner
                    .flex_wrap()
                    .min_h(px(56.))
                    .px(space::M)
                    .py(space::S)
                    .rounded(radii::BOX)
                    .text_size(font::BODY)
                    .bg(background)
            })
            .when(self.announce, |banner| {
                banner.child(live_region("status-live", self.title.clone()))
            })
            .children(self.glyph.map(|glyph| {
                if self.busy {
                    div()
                        .flex_none()
                        .child(spinner(SpinnerSize::BesideText).color(icon_color))
                        .into_any_element()
                } else {
                    glyph
                        .size(icon_size::MEDIUM)
                        .flex_none()
                        .text_color(icon_color)
                        .into_any_element()
                }
            }))
            .child(
                div()
                    .flex()
                    .flex_1()
                    .when(plain, |text| text.min_w_0().items_baseline().gap(space::S))
                    .when(!plain, |text| text.min_w(px(160.)).flex_col())
                    .child(
                        div()
                            .line_height(px(20.))
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(palette.highlighted)
                            .when(plain, |title| title.min_w_0().truncate())
                            .child(self.title),
                    )
                    .children(self.detail.map(|detail| {
                        div()
                            .line_height(px(18.))
                            .text_size(font::SMALL)
                            .text_color(palette.toned)
                            .child(detail)
                    })),
            )
            .children(self.extra.map(|extra| div().flex_none().child(extra)));
        match enter {
            Some(id) => EffectTransition::new(BANNER_ENTER)
                .ease(crate::motion::decelerate)
                .fade(0., 1.)
                .slide_y(px(-4.), px(0.))
                .apply(banner, id)
                .into_any_element(),
            None => banner.into_any_element(),
        }
    }
}

pub(crate) fn back_to_game(
    on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> AnyElement {
    Button::new("back-to-game")
        .outline()
        .small()
        .label(text::BACK_TO_GAME)
        .on_click(on_click)
        .into_any_element()
}
