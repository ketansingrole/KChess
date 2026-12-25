use super::*;
use crate::direction::LogicalEdges as _;
use crate::space;
use crate::theme::font;
use crate::theme::font::TextRole as _;
use crate::theme::icon_size;

pub fn side_panel(palette: &Palette) -> Div {
    v_flex()
        .min_w_0()
        .min_h_0()
        .overflow_hidden()
        .p(space::L)
        .gap(space::M)
        .border_1()
        .border_color(palette.border)
        .rounded(radii::BOX)
        .bg(palette.elevated)
}

pub const SECTION_LEVEL: usize = 2;

#[track_caller]
fn text_id(text: &SharedString) -> ElementId {
    ElementId::NamedChild(
        std::sync::Arc::new(ElementId::CodeLocation(*std::panic::Location::caller())),
        text.clone(),
    )
}

#[track_caller]
pub fn spoken(text: impl Into<SharedString>) -> Stateful<Div> {
    let text = text.into();
    div()
        .id(text_id(&text))
        .role(Role::Label)
        .aria_value(text.clone())
        .child(text)
}

pub fn spoken_as(id: impl Into<ElementId>, text: impl Into<SharedString>) -> Stateful<Div> {
    let text = text.into();
    div()
        .id(id)
        .role(Role::Label)
        .aria_value(text.clone())
        .child(text)
}

#[track_caller]
pub fn spoken_heading(text: impl Into<SharedString>, level: usize) -> Stateful<Div> {
    let text = text.into();
    div()
        .id(text_id(&text))
        .role(Role::Heading)
        .aria_level(level)
        .aria_label(text.clone())
        .child(text)
}

#[track_caller]
pub fn heading(text: impl Into<SharedString>, palette: &Palette) -> Div {
    div()
        .text_title()
        .text_color(palette.highlighted)
        .child(spoken_heading(text, SECTION_LEVEL))
}

pub fn info_tip(
    id: impl Into<ElementId>,
    text: impl Into<SharedString>,
    palette: &Palette,
) -> Stateful<Div> {
    let text: SharedString = text.into();
    let spoken = text.clone();
    div()
        .id(id)
        .flex_none()
        .text_color(palette.text_muted)
        .aria_label(spoken)
        .tooltip(move |window, cx| {
            gpui_kit::component::tooltip::Tooltip::new(text.clone())
                .max_w(px(280.))
                .build(window, cx)
        })
        .child(crate::icon("info").size(crate::theme::icon_size::SMALL))
}

#[track_caller]
pub fn hint(text: impl Into<SharedString>, palette: &Palette) -> Div {
    div()
        .text_size(font::SMALL)
        .line_height(relative(1.5))
        .text_color(palette.text_muted)
        .child(spoken(text))
}

pub fn caption(text: impl IntoElement, palette: &Palette) -> Div {
    div()
        .text_size(font::SMALL)
        .text_color(palette.text_muted)
        .child(text)
}

pub fn toggle_button(id: impl Into<ElementId>, label: impl Into<SharedString>, on: bool) -> Button {
    Button::new(id)
        .small()
        .label(label.into())
        .when(on, |button| button.primary())
        .when(!on, |button| button.ghost())
}

pub fn text_button(id: impl Into<ElementId>) -> Button {
    // gpui-lints: allow(unnamed_button) its callers name it, with a label or `trailing_icon`
    Button::new(id).text().xsmall().min_h(px(24.))
}

pub fn trailing_icon(
    button: Button,
    label: impl Into<SharedString>,
    glyph: &'static str,
) -> Button {
    let label = label.into();
    button.accessibility_label(label.clone()).child(
        h_flex()
            .gap(space::S_NUDGE)
            .child(label)
            .child(icon(glyph).size(icon_size::SMALL)),
    )
}

pub fn try_again(id: impl Into<ElementId>) -> Button {
    Button::new(id)
        .primary()
        .icon(icon("rotate-cw"))
        .label(text::TRY_AGAIN)
}

pub fn retry_line(
    id: &'static str,
    message: impl Into<SharedString>,
    color: Hsla,
    retry: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> Div {
    h_flex()
        .flex_wrap()
        .gap(space::S)
        .text_size(font::BODY)
        .text_color(color)
        .child(message.into())
        .child(try_again_inline(id).on_click(retry))
}

pub fn try_again_inline(id: impl Into<ElementId>) -> Button {
    text_button(id)
        .icon(icon("rotate-cw"))
        .label(crate::text::ui::TRY_AGAIN)
}

pub fn try_again_beside(id: impl Into<ElementId>) -> Button {
    Button::new(id)
        .small()
        .outline()
        .icon(icon("rotate-cw"))
        .label(crate::text::ui::TRY_AGAIN)
}

pub fn loaded_list<T>(
    card: Div,
    (data, error): (Option<T>, Option<SharedString>),
    (retry_id, retry): (
        &'static str,
        impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    ),
    loading: Option<impl IntoElement>,
    (empty, is_empty): (&'static str, impl Fn(&T) -> bool),
    show: impl FnOnce(Div, T) -> Div,
    palette: &Palette,
) -> Div {
    match (data, error) {
        (_, Some(error)) => card.child(retry_line(retry_id, error, palette.error, retry)),
        (None, None) => card.children(loading),
        (Some(data), None) if is_empty(&data) => card.child(hint(empty, palette)),
        (Some(data), None) => show(card, data),
    }
}

#[track_caller]
pub fn loading(text: impl Into<SharedString>, palette: &Palette) -> Div {
    h_flex()
        .gap(space::S)
        .text_size(font::SMALL)
        .line_height(relative(1.5))
        .text_color(palette.text_muted)
        .child(spinner(SpinnerSize::BesideCaption))
        .child(spoken(text))
}

#[track_caller]
pub fn loading_or_error(
    error: Option<SharedString>,
    text: impl Into<SharedString>,
    palette: &Palette,
) -> Div {
    match error {
        Some(error) => div().text_color(palette.error).child(error),
        None => loading(text, palette),
    }
}

fn placeholder_color(palette: &Palette) -> Hsla {
    if palette.dark {
        palette.border_accented
    } else {
        palette.accented
    }
}

fn placeholder_rows(rows: usize, palette: &Palette) -> impl Iterator<Item = Div> {
    use gpui_kit::component::skeleton::Skeleton;
    let bar = placeholder_color(palette);
    (0..rows).map(move |row| {
        v_flex()
            .gap(space::S_NUDGE)
            .child(
                Skeleton::new()
                    .bg(bar)
                    .w(relative(if row % 2 == 0 { 0.45 } else { 0.6 }))
                    .h(px(10.))
                    .rounded(radii::BOX),
            )
            .child(
                Skeleton::new()
                    .bg(crate::theme::tint(bar, crate::theme::Tint::Heavy))
                    .h(px(8.))
                    .rounded(radii::BOX),
            )
    })
}

pub fn loading_rows(
    id: impl Into<ElementId>,
    text: impl Into<SharedString>,
    rows: usize,
    palette: &Palette,
) -> impl IntoElement {
    v_flex()
        .id(id)
        .test_support()
        .role(Role::Status)
        .aria_label(text.into())
        .w_full()
        .gap(space::M)
        .children(placeholder_rows(rows, palette))
}

pub fn loading_cards(
    id: impl Into<ElementId>,
    text: impl Into<SharedString>,
    columns: usize,
    palette: &Palette,
) -> impl IntoElement {
    use gpui_kit::component::skeleton::Skeleton;
    const ROWS_PER_CARD_VARIED: [usize; 6] = [2, 4, 3, 5, 3, 4];
    let columns = columns.max(1);
    let card = |rows: usize| {
        card(palette)
            .w_full()
            .gap(space::M)
            .child(
                Skeleton::new()
                    .bg(placeholder_color(palette))
                    .w(px(120.))
                    .h(px(14.))
                    .rounded(radii::BOX)
                    .mb(space::XS),
            )
            .children(placeholder_rows(rows, palette))
    };
    h_flex()
        .id(id)
        .test_support()
        .role(Role::Status)
        .aria_label(text.into())
        .items_start()
        .gap(space::L)
        .children((0..columns).map(|column| {
            v_flex().flex_1().min_w_0().gap(space::L).children(
                (0..2).map(|n| {
                    card(ROWS_PER_CARD_VARIED[(column * 2 + n) % ROWS_PER_CARD_VARIED.len()])
                }),
            )
        }))
}

pub fn dotted(parts: impl IntoIterator<Item = impl Into<SharedString>>) -> Div {
    h_flex()
        .flex_wrap()
        .children(parts.into_iter().enumerate().map(|(index, part)| {
            let part: SharedString = part.into();
            div().whitespace_nowrap().child(if index == 0 {
                part
            } else {
                format!("\u{a0}·\u{a0}{part}").into()
            })
        }))
}

#[track_caller]
pub fn section_title(
    title: &'static str,
    count: Option<String>,
    palette: &Palette,
) -> impl IntoElement {
    h_flex()
        .items_baseline()
        .justify_between()
        .gap(space::S)
        .child(
            div()
                .flex_none()
                .text_title()
                .text_color(palette.highlighted)
                .child(spoken_heading(title, SECTION_LEVEL)),
        )
        .children(count.map(|count| {
            div()
                .min_w_0()
                .text_size(font::SMALL)
                .text_color(palette.text_muted)
                .overflow_hidden()
                .whitespace_nowrap()
                .text_ellipsis()
                .child(count)
        }))
}

pub fn columns(width: Pixels, min: Pixels, gap: Pixels) -> (usize, Pixels) {
    let count = ((width + gap) / (min + gap)).floor().max(1.) as usize;
    let item = (width - gap * (count as f32 - 1.)) / count as f32;
    (count, item)
}

pub fn rows<E: IntoElement>(
    items: impl IntoIterator<Item = E>,
    count: usize,
    gap: Pixels,
) -> Vec<Div> {
    let mut items = items.into_iter().peekable();
    let mut rows = Vec::new();
    while items.peek().is_some() {
        rows.push(h_flex().gap(gap).children(items.by_ref().take(count)));
    }
    rows
}

pub fn bar_segment(segment: Div, (first, last): (bool, bool), radius: Pixels) -> Div {
    segment
        .when(first, |segment| segment.rounded_start(radius))
        .when(last, |segment| segment.rounded_end(radius))
}

pub fn card(palette: &Palette) -> Div {
    v_flex()
        .p(space::XL)
        .rounded(radii::BOX)
        .border_1()
        .border_color(palette.border)
        .bg(palette.elevated)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CardPart {
    Top,
    Middle,
    Bottom,
}

pub fn card_part(part: CardPart, palette: &Palette) -> Div {
    let part_of = v_flex()
        .px(space::M)
        .border_start_1()
        .border_end_1()
        .border_color(palette.border)
        .bg(palette.elevated);
    match part {
        CardPart::Top => part_of.pt(space::M).border_t_1().rounded_t(radii::BOX),
        CardPart::Middle => part_of,
        CardPart::Bottom => part_of.pb(space::M).border_b_1().rounded_b(radii::BOX),
    }
}

pub const LONG_LIST_OVERDRAW: Pixels = px(800.);

pub fn long_list_state() -> ListState {
    ListState::new(0, ListAlignment::Top, LONG_LIST_OVERDRAW)
}

pub fn fit_long_list(state: &ListState, rows: usize) {
    let held = state.item_count();
    if held < 2 {
        state.reset(rows + 2);
    } else if held != rows + 2 {
        state.splice(1..held - 1, rows);
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum StatSize {
    Figure,
    Headline,
}

#[track_caller]
pub fn stat_tile(
    label: impl Into<SharedString>,
    value: impl Into<SharedString>,
    sub: Option<AnyElement>,
    size: StatSize,
    palette: &Palette,
) -> Div {
    let headline = size == StatSize::Headline;
    let (label, value) = (label.into(), value.into());
    v_flex()
        .gap(px(if headline { 4. } else { 2. }))
        .child(
            div()
                .id(text_id(&label))
                .role(Role::Label)
                .aria_value(format!("{label}: {value}"))
                .text_size(font::SMALL)
                .text_color(palette.text_muted)
                .child(label),
        )
        .child(
            div()
                .text_size(if headline {
                    font::DISPLAY
                } else {
                    font::HEADING
                })
                .font_weight(FontWeight::MEDIUM)
                .when(headline, |value| value.text_color(palette.highlighted))
                .child(value),
        )
        .children(sub.map(|sub| {
            div()
                .text_size(font::SMALL)
                .text_color(palette.text_muted)
                .child(sub)
        }))
}

#[track_caller]
pub fn empty_state(
    glyph: Icon,
    title: impl Into<SharedString>,
    description: impl Into<SharedString>,
    palette: &Palette,
) -> Div {
    v_flex()
        .items_center()
        .gap(space::S)
        .child(glyph.size(icon_size::XL).text_color(palette.text_muted))
        .child(
            div()
                .text_title()
                .text_center()
                .text_color(palette.highlighted)
                .child(spoken_heading(title, SECTION_LEVEL)),
        )
        .child(
            div()
                .text_size(font::LARGE)
                .text_center()
                .text_color(palette.text_muted)
                .child(spoken(description).test_support()),
        )
}

pub struct ChatRow {
    pub user: SharedString,
    pub text: SharedString,
    pub muted: bool,
}

pub fn chat_log(
    id: impl Into<ElementId>,
    rows: Vec<ChatRow>,
    height: Pixels,
    palette: &Palette,
) -> Stateful<Div> {
    v_flex()
        .id(id)
        .h(height)
        .overflow_y_scroll()
        .gap(space::XS)
        .text_size(font::BODY)
        .when(rows.is_empty(), |log| {
            log.child(hint(text::NO_MESSAGES, palette))
        })
        .children(rows.into_iter().map(|row| {
            h_flex()
                .gap(space::S)
                .when(row.muted, |line| line.text_color(palette.text_muted))
                .child(div().font_weight(FontWeight::MEDIUM).child(row.user))
                .child(row.text)
        }))
}
