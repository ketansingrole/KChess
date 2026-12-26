use super::*;

pub fn setting_pills(
    id: &'static str,
    tabs: Vec<(Option<Icon>, SharedString)>,
    selected: usize,
    choose: impl Fn(usize, &mut Window, &mut App) + Clone + 'static,
    palette: &Palette,
) -> impl IntoElement {
    pill_row(
        id,
        tabs.into_iter()
            .map(|(glyph, label)| Pill {
                icon: glyph,
                label,
                badge: None,
                disabled: false,
            })
            .collect(),
        selected,
        choose,
        PillRow {
            compact: false,
            wrap: false,
            fill: false,
            segments: false,
        },
        palette,
    )
}

pub fn pill_tabs<T: Copy + Eq + 'static>(
    id: &'static str,
    tabs: Vec<(T, Option<Icon>, SharedString)>,
    selected: T,
    choose: impl Fn(T, &mut Window, &mut App) + Clone + 'static,
    palette: &Palette,
) -> impl IntoElement {
    let choices: Vec<T> = tabs.iter().map(|(choice, _, _)| *choice).collect();
    let index = choices
        .iter()
        .position(|choice| *choice == selected)
        .unwrap_or(usize::MAX);
    pills(
        id,
        tabs.into_iter()
            .map(|(_, glyph, label)| Pill {
                icon: glyph,
                label,
                badge: None,
                disabled: false,
            })
            .collect(),
        index,
        move |index, window, cx| {
            if let Some(choice) = choices.get(index) {
                choose(*choice, window, cx);
            }
        },
        false,
        palette,
    )
}

pub struct Pill {
    pub icon: Option<Icon>,
    pub label: SharedString,
    pub badge: Option<SharedString>,
    pub disabled: bool,
}

impl Pill {
    pub fn labelled(label: impl Into<SharedString>) -> Pill {
        Pill {
            icon: None,
            label: label.into(),
            badge: None,
            disabled: false,
        }
    }
}

pub fn pills(
    id: &'static str,
    tabs: Vec<Pill>,
    selected: usize,
    choose: impl Fn(usize, &mut Window, &mut App) + Clone + 'static,
    compact: bool,
    palette: &Palette,
) -> impl IntoElement {
    pill_row(
        id,
        tabs,
        selected,
        choose,
        PillRow {
            compact,
            wrap: false,
            fill: !compact,
            segments: !compact,
        },
        palette,
    )
}

pub fn header_pills(
    id: &'static str,
    tabs: Vec<Pill>,
    selected: usize,
    choose: impl Fn(usize, &mut Window, &mut App) + Clone + 'static,
    palette: &Palette,
) -> impl IntoElement {
    h_flex().child(pill_row(
        id,
        tabs,
        selected,
        choose,
        PillRow {
            compact: false,
            wrap: false,
            fill: false,
            segments: false,
        },
        palette,
    ))
}

pub fn wrapping_pills(
    id: &'static str,
    tabs: Vec<Pill>,
    selected: usize,
    choose: impl Fn(usize, &mut Window, &mut App) + Clone + 'static,
    palette: &Palette,
) -> impl IntoElement {
    pill_row(
        id,
        tabs,
        selected,
        choose,
        PillRow {
            compact: false,
            wrap: true,
            fill: true,
            segments: false,
        },
        palette,
    )
}

struct PillRow {
    compact: bool,
    wrap: bool,
    fill: bool,
    segments: bool,
}

fn pill_row(
    id: &'static str,
    tabs: Vec<Pill>,
    selected: usize,
    choose: impl Fn(usize, &mut Window, &mut App) + Clone + 'static,
    look: PillRow,
    palette: &Palette,
) -> impl IntoElement {
    let (fill, segments) = (look.fill, look.segments);
    h_flex()
        .id(id)
        .test_support()
        .role(Role::TabList)
        .when(fill, |row| row.w_full())
        .when(!segments, |row| row.flex_wrap())
        .p(BAR_PADDING)
        .gap(PILL_GAP)
        .rounded(radii::BOX)
        .border_1()
        .border_color(palette.border)
        .bg(palette.bg)
        .children(tabs.into_iter().enumerate().map(move |(index, tab)| {
            pill(id, index, tab, selected, choose.clone(), &look, palette)
        }))
}

const BAR_PADDING: Pixels = px(2.);
const BAR_BORDER: Pixels = px(1.);
const PILL_GAP: Pixels = px(4.);
const PILL_HEIGHT: Pixels = px(26.);
const PILL_PADDING: Pixels = px(12.);
const PILL_INNER_GAP: Pixels = px(8.);
const PILL_ICON: Pixels = crate::theme::icon_size::NAV;
const PILL_TEXT: Pixels = crate::theme::font::LARGE;
const SEGMENT_PADDING: Pixels = px(8.);
const SEGMENT_INNER_GAP: Pixels = px(6.);
const SEGMENT_ICON: Pixels = crate::theme::icon_size::MEDIUM;
const SEGMENT_TEXT: Pixels = crate::theme::font::BODY;
const BADGE_TEXT: Pixels = crate::theme::font::CAPTION;
const BADGE_PADDING: Pixels = px(4.);

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PillRows {
    counts: Vec<usize>,
}

impl PillRows {
    pub fn new(tabs: &[Pill], width: Pixels, window: &Window) -> PillRows {
        let widths: Vec<Pixels> = tabs.iter().map(|tab| pill_width(tab, window)).collect();
        PillRows::fitting(&widths, width - (BAR_PADDING + BAR_BORDER) * 2.)
    }

    fn fitting(widths: &[Pixels], room: Pixels) -> PillRows {
        let mut counts = Vec::new();
        let mut used = px(0.);
        let mut count = 0;
        for &width in widths {
            if count > 0 && used + PILL_GAP + width > room {
                counts.push(count);
                count = 0;
            }
            used = if count == 0 {
                width
            } else {
                used + PILL_GAP + width
            };
            count += 1;
        }
        if count > 0 {
            counts.push(count);
        }
        PillRows {
            counts: PillRows::balanced(widths, counts),
        }
    }

    fn balanced(widths: &[Pixels], greedy: Vec<usize>) -> Vec<usize> {
        let rows = greedy.len();
        if rows < 2 {
            return greedy;
        }
        let row_width = |from: usize, to: usize| {
            widths[from..to]
                .iter()
                .copied()
                .fold(px(0.), |sum, width| sum + width)
                + PILL_GAP * (to - from - 1) as f32
        };
        let pills = widths.len();
        let mut widest = vec![vec![None::<(Pixels, usize)>; rows + 1]; pills + 1];
        widest[pills][0] = Some((px(0.), pills));
        for row in 1..=rows {
            for from in (0..pills).rev() {
                let mut best: Option<(Pixels, usize)> = None;
                for to in (from + 1..=pills).rev() {
                    let Some((rest, _)) = widest[to][row - 1] else {
                        continue;
                    };
                    let width = row_width(from, to).max(rest);
                    if best.is_none_or(|(least, _)| width < least) {
                        best = Some((width, to));
                    }
                }
                widest[from][row] = best;
            }
        }
        let mut counts = Vec::with_capacity(rows);
        let mut from = 0;
        for row in (1..=rows).rev() {
            let Some((_, to)) = widest[from][row] else {
                return greedy;
            };
            counts.push(to - from);
            from = to;
        }
        counts
    }

    pub fn height(&self) -> Pixels {
        let rows = self.counts.len().max(1) as f32;
        PILL_HEIGHT * rows + PILL_GAP * (rows - 1.) + (BAR_PADDING + BAR_BORDER) * 2.
    }
}

fn pill_width(tab: &Pill, window: &Window) -> Pixels {
    let text =
        |text: &SharedString, size: Pixels| text_width(text, size, FontWeight::MEDIUM, window);
    let mut width = PILL_PADDING * 2. + text(&tab.label, PILL_TEXT);
    if tab.icon.is_some() {
        width += PILL_ICON + PILL_INNER_GAP;
    }
    if let Some(badge) = &tab.badge {
        width += PILL_INNER_GAP + BADGE_PADDING * 2. + text(badge, BADGE_TEXT);
    }
    width.ceil()
}

pub fn text_width(
    text: &SharedString,
    size: Pixels,
    weight: FontWeight,
    window: &Window,
) -> Pixels {
    let mut style = window.text_style();
    style.font_weight = weight;
    let run = TextRun {
        len: text.len(),
        font: style.font(),
        color: style.color,
        background_color: None,
        underline: None,
        strikethrough: None,
    };
    window
        .text_system()
        .shape_line(text.clone(), size, &[run], None)
        .width
}

pub fn small_select_width(label: &str, window: &Window) -> Pixels {
    let rem = window.rem_size();
    let padding = gpui_kit::component::Size::Small.input_px();
    let border = px(1.);
    let gap = rems(0.25).to_pixels(rem);
    let caret = rems(0.875).to_pixels(rem);
    let label = text_width(
        &SharedString::from(label.to_string()),
        rems(0.875).to_pixels(rem),
        FontWeight::NORMAL,
        window,
    );
    (label + gap + caret + (padding + border) * 2.).ceil()
}

pub fn pill_bar(
    id: &'static str,
    tabs: Vec<Pill>,
    rows: &PillRows,
    selected: usize,
    choose: impl Fn(usize, &mut Window, &mut App) + Clone + 'static,
    palette: &Palette,
) -> impl IntoElement {
    let look = PillRow {
        compact: false,
        wrap: false,
        fill: true,
        segments: false,
    };
    let mut tabs = tabs.into_iter().enumerate();
    let rows = rows.counts.iter().map(|&count| {
        h_flex().w_full().gap(PILL_GAP).children(
            tabs.by_ref()
                .take(count)
                .map(|(index, tab)| pill(id, index, tab, selected, choose.clone(), &look, palette))
                .collect::<Vec<_>>(),
        )
    });
    v_flex()
        .id(id)
        .test_support()
        .role(Role::TabList)
        .w_full()
        .p(BAR_PADDING)
        .gap(PILL_GAP)
        .rounded(radii::BOX)
        .border_1()
        .border_color(palette.border)
        .bg(palette.bg)
        .children(rows.collect::<Vec<_>>())
}

fn pill<Choose: Fn(usize, &mut Window, &mut App) + 'static>(
    id: &'static str,
    index: usize,
    tab: Pill,
    selected: usize,
    choose: Choose,
    look: &PillRow,
    palette: &Palette,
) -> impl IntoElement + use<Choose> {
    let &PillRow {
        compact,
        wrap,
        fill,
        segments,
    } = look;
    let chosen = index == selected;
    let (gap, padding, icon_size, text_size) = if compact || segments {
        (
            SEGMENT_INNER_GAP,
            SEGMENT_PADDING,
            SEGMENT_ICON,
            SEGMENT_TEXT,
        )
    } else {
        (PILL_INNER_GAP, PILL_PADDING, PILL_ICON, PILL_TEXT)
    };
    let label = if segments {
        div().min_w_0().truncate().child(tab.label.clone())
    } else {
        div().child(tab.label.clone())
    };
    h_flex()
        .id((id, index))
        .test_support()
        .role(Role::Tab)
        .keyboard_focus(palette.primary)
        .aria_label(tab.label)
        .aria_selected(chosen)
        .when(segments, |tab| tab.flex_auto().min_w(PILL_HEIGHT))
        .when(fill && !wrap && !segments, |tab| tab.flex_1())
        .when(wrap, |tab| tab.flex_grow(1.))
        .justify_center()
        .gap(gap)
        .h(PILL_HEIGHT)
        .px(padding)
        .rounded(radii::BOX)
        .text_size(text_size)
        .font_weight(FontWeight::MEDIUM)
        .when(chosen, |tab| {
            tab.bg(palette.accented)
                .text_color(palette.highlighted)
                .shadow(crate::theme::elevation::inner_edge(palette.border_accented))
        })
        .when(!chosen && tab.disabled, |tab| {
            tab.text_color(palette.text_muted)
                .opacity(crate::theme::fade::SUBDUED)
        })
        .when(!chosen && !tab.disabled, |tab| {
            tab.cursor_pointer()
                .text_color(palette.text_muted)
                .pressable_text(palette.highlighted)
        })
        .when(!tab.disabled, |row| {
            row.on_click(move |_, window, cx| choose(index, window, cx))
        })
        .children(tab.icon.map(|glyph| glyph.size(icon_size).flex_none()))
        .child(label)
        .children(tab.badge.map(|badge| {
            div()
                .px(BADGE_PADDING)
                .rounded(radii::SMALL)
                .text_size(BADGE_TEXT)
                .line_height(px(16.))
                .when(chosen, |badge| {
                    badge.bg(palette.bg).text_color(palette.highlighted)
                })
                .when(!chosen, |badge| {
                    badge.bg(palette.elevated).text_color(palette.toned)
                })
                .child(badge)
        }))
}

#[cfg(test)]
mod tests {
    use super::PillRows;
    use gpui_kit::{Pixels, px};

    fn counts(widths: &[f32], room: f32) -> Vec<usize> {
        let widths: Vec<Pixels> = widths.iter().map(|&width| px(width)).collect();
        PillRows::fitting(&widths, px(room)).counts
    }

    #[gpui_kit::test]
    fn a_small_select_is_as_wide_as_its_label_padding_and_caret(cx: &mut gpui_kit::TestAppContext) {
        let window = cx.add_empty_window();
        let (short, long, none) = window.update(|window, _| {
            (
                super::small_select_width("All", window),
                super::small_select_width("All time and every speed", window),
                super::small_select_width("", window),
            )
        });
        assert_eq!(none, px(36.));
        assert!(short > none, "{short:?}");
        assert!(long > short, "{long:?} against {short:?}");
    }

    #[test]
    fn wrapped_rows_are_as_even_as_they_can_be() {
        let nine = [100.; 9];
        assert_eq!(counts(&nine, 760.), vec![5, 4]);
        assert_eq!(counts(&[100., 100., 100.], 307.), vec![2, 1]);
        assert_eq!(counts(&[300., 50., 50., 50.], 310.), vec![1, 3]);
        assert_eq!(counts(&[50., 50., 50., 300.], 310.), vec![3, 1]);
    }
}
