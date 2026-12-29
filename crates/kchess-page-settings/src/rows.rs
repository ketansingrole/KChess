use super::*;
use kchess_ui::direction::LogicalEdges as _;
use kchess_ui::space;
use kchess_ui::theme::font;

pub(crate) const REVEAL_LIT: std::time::Duration = std::time::Duration::from_millis(2000);
pub(crate) const REVEAL_FADE: std::time::Duration = kchess_ui::motion::LONG;
pub(super) const REVEAL_ROOM: Pixels = px(16.);

pub(super) struct Reveal {
    pub(super) title: &'static str,
    pub(super) pin: std::rc::Rc<std::cell::Cell<Pin>>,
    pub(super) scroll: ScrollHandle,
    pub(super) serial: u64,
    pub(super) fade: bool,
    pub(super) _fade: Task<()>,
}

impl Reveal {
    pub(super) fn mark(&self) -> RowMark {
        RowMark {
            title: self.title,
            pin: self.pin.clone(),
            scroll: self.scroll.clone(),
            fade: self.fade.then_some(self.serial),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Pin {
    Start,
    At(Pixels),
    Left,
}

pub(super) fn pin_scroll(
    pin: Pin,
    offset: Pixels,
    view_top: Pixels,
    row_top: Pixels,
    max: Pixels,
) -> Option<Pixels> {
    match pin {
        Pin::Left => None,
        Pin::At(set) if set != offset => None,
        Pin::Start | Pin::At(_) => {
            Some((offset + view_top + REVEAL_ROOM - row_top).clamp(-max, px(0.)))
        }
    }
}

#[derive(Clone)]
pub(super) struct RowMark {
    pub(super) title: &'static str,
    pin: std::rc::Rc<std::cell::Cell<Pin>>,
    scroll: ScrollHandle,
    fade: Option<u64>,
}

pub(super) fn reveal_faded(t: f32) -> f32 {
    let lit = REVEAL_LIT.as_secs_f32() / (REVEAL_LIT + REVEAL_FADE).as_secs_f32();
    if t <= lit {
        0.
    } else {
        kchess_ui::motion::ease_in_out((t - lit) / (1. - lit))
    }
}

impl RowMark {
    fn light(&self, row: AnyElement, palette: &Palette) -> AnyElement {
        let (pin, scroll) = (self.pin.clone(), self.scroll.clone());
        let probe = canvas(
            move |bounds, window, _| {
                let offset = scroll.offset();
                let Some(target) = pin_scroll(
                    pin.get(),
                    offset.y,
                    scroll.bounds().origin.y,
                    bounds.origin.y,
                    scroll.max_offset().y,
                ) else {
                    pin.set(Pin::Left);
                    return;
                };
                pin.set(Pin::At(target));
                if target != offset.y {
                    scroll.set_offset(point(offset.x, target));
                    window.on_next_frame(|window, _| window.refresh());
                }
            },
            |_, _, _, _| {},
        )
        .absolute()
        .top_0()
        .inset_start_0()
        .size_full();
        let primary = palette.primary;
        let lit = div()
            .id("revealed-row")
            .test_support()
            .relative()
            .m(-space::S)
            .p(space::S)
            .rounded(radii::BOX)
            .bg(crate::theme::tint(primary, kchess_ui::theme::Tint::Faint))
            .child(row)
            .child(probe);
        let Some(serial) = self.fade else {
            return lit.into_any_element();
        };
        lit.with_animation(
            SharedString::from(format!("revealed-row-{serial}")),
            Animation::new(REVEAL_LIT + REVEAL_FADE).with_easing(reveal_faded),
            move |lit, faded| {
                lit.bg(primary.opacity(kchess_ui::theme::Tint::Faint.share() * (1. - faded)))
            },
        )
        .into_any_element()
    }
}

pub(super) struct Rows {
    pub(super) narrow: bool,
    pub(super) reveal: Option<RowMark>,
    pub(super) rows: Vec<AnyElement>,
}

impl Rows {
    fn push(&mut self, title: &str, row: AnyElement, palette: &Palette) {
        let row = match &self.reveal {
            Some(mark) if mark.title == title => mark.light(row, palette),
            _ => row,
        };
        self.rows.push(row);
    }

    pub(super) fn row(
        self,
        title: impl Into<SharedString>,
        hint: Option<SharedString>,
        control: impl IntoElement,
        reset: Option<defaults::Reset<'_>>,
        palette: &Palette,
    ) -> Rows {
        let title = title.into();
        self.row_with(
            &title.clone(),
            widgets::setting_info(title, hint, palette),
            control,
            reset,
            palette,
        )
    }

    pub(super) fn row_with(
        mut self,
        title: &str,
        info: Div,
        control: impl IntoElement,
        reset: Option<defaults::Reset<'_>>,
        palette: &Palette,
    ) -> Rows {
        let reset = reset.and_then(|reset| reset.button(title));
        let row = if self.narrow {
            v_flex()
                .gap(space::S)
                .child(
                    h_flex()
                        .gap(space::S)
                        .child(info.flex_1())
                        .child(widgets::setting_reset(reset)),
                )
                .child(div().max_w_full().child(control))
                .into_any_element()
        } else {
            widgets::resettable_row(info.min_w(px(200.)), control, reset).into_any_element()
        };
        self.push(title, row, palette);
        self
    }

    pub(super) fn switch(
        mut self,
        id: &'static str,
        settings: &SettingsFields,
        enabled: bool,
        palette: &Palette,
    ) -> Rows {
        let toggle = toggles::toggle(id);
        let set = toggle.set;
        let control = h_flex().child(
            Switch::new(id)
                .large()
                .checked((toggle.on)(settings))
                .disabled(!enabled)
                .accessibility_label(toggle.title)
                .on_click(move |checked, _, cx| {
                    let checked = *checked;
                    crate::settings::change(cx, move |settings| set(settings, checked));
                }),
        );
        let reset = defaults::Reset::toggle(toggle, settings)
            .and_then(|reset| reset.button(toggle.title.as_str()));
        let row = widgets::resettable_row(
            widgets::setting_info(toggle.title, toggle.hint.map(SharedString::from), palette)
                .min_w_0(),
            control,
            reset,
        )
        .into_any_element();
        self.push(toggle.title.as_str(), row, palette);
        self
    }

    pub(super) fn stacked(
        mut self,
        title: &'static str,
        hint: Option<&'static str>,
        control: impl IntoElement,
        reset: Option<defaults::Reset<'_>>,
        palette: &Palette,
    ) -> Rows {
        let reset = reset.and_then(|reset| reset.button(title));
        let row = v_flex()
            .gap(space::S)
            .child(
                h_flex()
                    .gap(space::S)
                    .child(
                        widgets::setting_info(title, hint.map(SharedString::from), palette)
                            .flex_1(),
                    )
                    .child(widgets::setting_reset(reset)),
            )
            .child(control)
            .into_any_element();
        self.push(title, row, palette);
        self
    }

    pub(super) fn card(self, palette: &Palette) -> Div {
        self.card_under(None, palette)
    }

    pub(super) fn card_under(self, header: Option<AnyElement>, palette: &Palette) -> Div {
        widgets::card(palette)
            .py(space::XS)
            .children(
                header.map(|header| div().pt(space::M).pb(space::XS).px(space::XS).child(header)),
            )
            .children(self.rows.into_iter().enumerate().map(|(index, row)| {
                div()
                    .py(space::L)
                    .px(space::XS)
                    .when(index > 0, |row| {
                        row.border_t_1().border_color(palette.border)
                    })
                    .child(row)
            }))
    }
}

pub(super) fn choice<T: Copy + PartialEq + 'static>(
    id: &'static str,
    items: &[(T, kchess_ui::text::Message, Option<Icon>)],
    current: T,
    set: impl Fn(&mut SettingsFields, T) + Clone + 'static,
    palette: &Palette,
) -> impl IntoElement {
    let values: Vec<T> = items.iter().map(|(value, _, _)| *value).collect();
    let selected = values
        .iter()
        .position(|value| *value == current)
        .unwrap_or(0);
    widgets::setting_pills(
        id,
        items
            .iter()
            .map(|(_, label, glyph)| (glyph.clone(), SharedString::from(*label)))
            .collect(),
        selected,
        move |index, _, cx| {
            if let Some(&value) = values.get(index) {
                let set = set.clone();
                crate::settings::change(cx, move |settings| set(settings, value));
            }
        },
        palette,
    )
}

pub(super) const OPTION_INSET: Pixels = px(4.);

#[expect(
    clippy::too_many_arguments,
    reason = "one argument per part of the option"
)]
pub(super) fn option(
    id: impl Into<ElementId>,
    width: Pixels,
    chosen: bool,
    picture: impl IntoElement,
    name: impl Into<SharedString>,
    tag: Option<&'static str>,
    choose: impl Fn(&mut App) + 'static,
    palette: &Palette,
) -> impl IntoElement {
    let choose = move |_: &mut Window, cx: &mut App| choose(cx);
    option_in_window(id, width, chosen, picture, name, tag, choose, palette)
}

#[expect(
    clippy::too_many_arguments,
    reason = "one argument per part of the option"
)]
pub(super) fn option_in_window(
    id: impl Into<ElementId>,
    width: Pixels,
    chosen: bool,
    picture: impl IntoElement,
    name: impl Into<SharedString>,
    tag: Option<&'static str>,
    choose: impl Fn(&mut Window, &mut App) + 'static,
    palette: &Palette,
) -> impl IntoElement {
    let name = name.into();
    v_flex()
        .id(id)
        .test_support()
        .role(gpui_kit::Role::Button)
        .aria_label(name.clone())
        .aria_selected(chosen)
        .w(width)
        .items_center()
        .gap(space::XS)
        .pt(OPTION_INSET - px(1.))
        .px(OPTION_INSET - px(1.))
        .pb(space::XS + px(1.))
        .rounded(radii::BOX)
        .bg(palette.bg)
        .text_size(font::CAPTION)
        .font_weight(FontWeight::MEDIUM)
        .cursor_pointer()
        .when(chosen, |option| {
            option
                .border_2()
                .border_color(palette.primary)
                .pt(OPTION_INSET - px(2.))
                .px(OPTION_INSET - px(2.))
                .pb(space::XS)
                .text_color(palette.highlighted)
        })
        .when(!chosen, |option| {
            option
                .border_1()
                .border_color(palette.border)
                .text_color(palette.text_muted)
                .press(
                    |option| {
                        option
                            .border_color(palette.border_accented)
                            .bg(palette.accented)
                            .text_color(palette.toned)
                    },
                    |option| option.bg(palette.pressed(palette.accented)),
                )
        })
        .on_click(move |_, window, cx| choose(window, cx))
        .child(picture)
        .child(name)
        .children(tag.map(|tag| {
            div()
                .text_size(font::CAPTION)
                .font_weight(FontWeight::MEDIUM)
                .text_color(palette.primary)
                .child(tag)
        }))
}

pub(super) fn grid(count: usize, options: Vec<AnyElement>) -> impl IntoElement {
    v_flex()
        .gap(OPTION_GAP)
        .children(widgets::rows(options, count, OPTION_GAP))
}
