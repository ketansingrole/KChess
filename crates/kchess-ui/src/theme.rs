pub mod chess;
pub mod elevation;

use std::rc::Rc;

use gpui_kit::component::{Theme, ThemeConfig};
use gpui_kit::{App, Global, Hsla, Rgba, Window, WindowAppearance, rgb};
use kchess_contracts::types::{AppTheme, Appearance, ThemePalette};
use kchess_domain::theme;
use std::collections::BTreeMap;

pub(crate) type Colors = BTreeMap<String, String>;

#[expect(
    clippy::disallowed_types,
    reason = "the domain's theme rules give colors as JSON"
)]
fn resolved(colors: serde_json::Map<String, serde_json::Value>) -> Colors {
    colors
        .into_iter()
        .filter_map(|(name, color)| Some((name, color.as_str()?.to_string())))
        .collect()
}

pub fn presets() -> Vec<AppTheme> {
    serde_json::from_value(theme::presets().clone()).unwrap_or_default()
}

fn palette_colors(palette: &ThemePalette, dark: bool) -> Option<Colors> {
    let palette = serde_json::to_value(palette).ok()?;
    theme::colors(&palette, dark).map(resolved)
}

pub mod radii {
    use gpui_kit::{Pixels, px};

    pub const SMALL: Pixels = px(4.);
    pub const BOX: Pixels = px(8.);
    pub const BOARD: Pixels = BOX;
}

pub mod font {
    use gpui_kit::{FontWeight, Pixels, Styled, px};

    pub const CAPTION: Pixels = px(11.);
    pub const SMALL: Pixels = px(12.);
    pub const BODY: Pixels = px(13.);
    pub const LARGE: Pixels = px(14.);
    pub const TITLE: Pixels = px(16.);
    pub const HEADING: Pixels = px(20.);
    pub const DISPLAY: Pixels = px(28.);
    pub const HERO: Pixels = px(36.);
    pub const GIANT: Pixels = px(72.);

    pub const HEADING_WEIGHT: FontWeight = FontWeight::SEMIBOLD;
    pub const FIGURE_WEIGHT: FontWeight = FontWeight::MEDIUM;

    pub trait TextRole: Styled + Sized {
        fn text_label(self) -> Self {
            self.text_size(LARGE).font_weight(FIGURE_WEIGHT)
        }

        fn text_title(self) -> Self {
            self.text_size(TITLE).font_weight(HEADING_WEIGHT)
        }

        fn text_heading(self) -> Self {
            self.text_size(HEADING).font_weight(HEADING_WEIGHT)
        }

        fn text_display(self) -> Self {
            self.text_size(DISPLAY).font_weight(FIGURE_WEIGHT)
        }

        fn text_hero(self) -> Self {
            self.text_size(HERO).font_weight(FIGURE_WEIGHT)
        }

        fn text_giant(self) -> Self {
            self.text_size(GIANT).font_weight(FIGURE_WEIGHT)
        }
    }

    impl<E: Styled> TextRole for E {}
}

pub mod icon_size {
    use gpui_kit::{Pixels, px};

    pub const TINY: Pixels = px(12.);
    pub const SMALL: Pixels = px(14.);
    pub const MEDIUM: Pixels = px(16.);
    pub const NAV: Pixels = px(18.);
    pub const LARGE: Pixels = px(20.);
    pub const XL: Pixels = px(24.);
    pub const HUGE: Pixels = px(28.);
    pub const GIANT: Pixels = px(48.);
}

pub const DEFAULT_THEME: &str = "kchess";

const KEYS: &[(&str, &str)] = &[
    ("background", "--ui-bg"),
    ("foreground", "--ui-text"),
    ("border", "--ui-border"),
    ("input.border", "--ui-border-accented"),
    ("muted.background", "--ui-bg-elevated"),
    ("muted.foreground", "--ui-text-muted"),
    ("accent.background", "--ui-bg-elevated"),
    ("accent.foreground", "--ui-text-highlighted"),
    ("primary.background", "--ui-primary"),
    ("primary.foreground", "--ui-text-inverted"),
    ("secondary.background", "--ui-bg-elevated"),
    ("secondary.foreground", "--ui-text"),
    ("secondary.hover.background", "--ui-bg-accented"),
    ("danger.background", "--ui-error"),
    ("danger.foreground", "--ui-text-inverted"),
    ("success.background", "--ui-success"),
    ("success.foreground", "--ui-text-inverted"),
    ("warning.background", "--ui-warning"),
    ("warning.foreground", "--ui-text-inverted"),
    ("info.background", "--ui-info"),
    ("info.foreground", "--ui-text-inverted"),
    ("ring", "--ui-text"),
    ("link", "--ui-primary"),
    ("caret", "--ui-primary"),
    ("popover.background", "--ui-bg"),
    ("popover.foreground", "--ui-text"),
    ("sidebar.background", "--ui-bg"),
    ("sidebar.foreground", "--ui-text-muted"),
    ("sidebar.border", "--ui-border"),
    ("sidebar.accent.background", "--ui-bg-elevated"),
    ("sidebar.accent.foreground", "--ui-primary"),
    ("sidebar.primary.background", "--ui-primary"),
    ("sidebar.primary.foreground", "--ui-text-inverted"),
    ("title_bar.background", "--ui-bg"),
    ("title_bar.border", "--ui-border"),
    ("list.hover.background", "--ui-bg-elevated"),
    ("list.active.background", "--ui-bg-elevated"),
    ("table.hover.background", "--ui-bg-elevated"),
    ("tab_bar.background", "--ui-bg-elevated"),
    ("tab.active.background", "--ui-bg"),
    ("skeleton.background", "--ui-bg-accented"),
    ("switch.background", "--ui-border-accented"),
    ("progress.bar.background", "--ui-primary"),
    ("slider.background", "--ui-primary"),
    ("base.red", "--ui-error"),
    ("base.green", "--ui-success"),
    ("base.blue", "--ui-info"),
    ("base.yellow", "--ui-warning"),
];

pub fn hex(text: &str) -> Hsla {
    u32::from_str_radix(text.trim_start_matches('#'), 16)
        .map(|value| rgb(value).into())
        .unwrap_or_else(|_| Rgba::default().into())
}

#[derive(Clone, Copy)]
pub struct Palette {
    pub dark: bool,
    pub high_contrast: bool,
    pub bg: Hsla,
    pub elevated: Hsla,
    pub accented: Hsla,
    pub border: Hsla,
    pub border_accented: Hsla,
    pub text: Hsla,
    pub highlighted: Hsla,
    pub toned: Hsla,
    pub text_muted: Hsla,
    pub dimmed: Hsla,
    pub inverted: Hsla,
    pub primary: Hsla,
    pub success: Hsla,
    pub warning: Hsla,
    pub error: Hsla,
    pub info: Hsla,
    pub win: Hsla,
    pub loss: Hsla,
}

impl Global for Palette {}

impl Palette {
    #[doc(hidden)]
    pub fn of(colors: &Colors, dark: bool) -> Palette {
        let c = |name: &str| colors.get(name).map(|color| hex(color)).unwrap_or_default();
        Palette {
            dark,
            high_contrast: false,
            bg: c("--ui-bg"),
            elevated: c("--ui-bg-elevated"),
            accented: c("--ui-bg-accented"),
            border: c("--ui-border"),
            border_accented: c("--ui-border-accented"),
            text: c("--ui-text"),
            highlighted: c("--ui-text-highlighted"),
            toned: c("--ui-text-toned"),
            text_muted: c("--ui-text-muted"),
            dimmed: c("--ui-text-dimmed"),
            inverted: c("--ui-text-inverted"),
            primary: c("--ui-primary"),
            success: c("--ui-success"),
            warning: c("--ui-warning"),
            error: c("--ui-error"),
            info: c("--ui-info"),
            win: c("--ui-win"),
            loss: c("--ui-loss"),
        }
    }

    pub fn pressed(&self, fill: Hsla) -> Hsla {
        if fill.a < 1. {
            fill.alpha((fill.a * 1.5).min(1.))
        } else {
            fill.blend(self.text.opacity(0.1))
        }
    }
}

pub fn judgment_color(judgment: &str, dark: bool) -> Hsla {
    let hex = match (judgment, dark) {
        ("inaccuracy", false) => 0x3d9ad6,
        ("inaccuracy", true) => 0x56b4e9,
        ("mistake", false) => 0xd48a00,
        ("mistake", true) => 0xe69f00,
        (_, false) => 0xd14848,
        (_, true) => 0xdf5353,
    };
    gpui_kit::rgb(hex).into()
}

const CATEGORICAL_LIGHT: [u32; 8] = [
    0x2a78d6, 0xeb6834, 0x1baf7a, 0xeda100, 0xe87ba4, 0x008300, 0x4a3aa7, 0xe34948,
];
const CATEGORICAL_DARK: [u32; 8] = [
    0x3987e5, 0xd95926, 0x199e70, 0xc98500, 0xd55181, 0x008300, 0x9085e9, 0xe66767,
];

pub fn categorical(slot: usize, dark: bool) -> Hsla {
    let colors = if dark {
        CATEGORICAL_DARK
    } else {
        CATEGORICAL_LIGHT
    };
    gpui_kit::rgb(colors[slot.clamp(1, 8) - 1]).into()
}

pub fn tint(color: Hsla, step: Tint) -> Hsla {
    color.opacity(step.share())
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tint {
    Wash,
    Faint,
    Light,
    Soft,
    Medium,
    Strong,
    Heavy,
}

impl Tint {
    pub fn share(self) -> f32 {
        match self {
            Tint::Wash => 0.04,
            Tint::Faint => 0.1,
            Tint::Light => 0.16,
            Tint::Soft => 0.24,
            Tint::Medium => 0.32,
            Tint::Strong => 0.4,
            Tint::Heavy => 0.6,
        }
    }
}

pub mod fade {
    pub const SUBDUED: f32 = 0.75;
    pub const DISABLED: f32 = 0.5;
}

pub fn data_color(hex: u32) -> Hsla {
    rgb(hex).into()
}

pub fn paper() -> Hsla {
    rgb(0xffffff).into()
}

pub fn medal(place: usize) -> Hsla {
    rgb(match place {
        0 => 0xd4a017,
        1 => 0x9e9e9e,
        _ => 0xb0703c,
    })
    .into()
}

pub(crate) fn is_dark(appearance: Appearance, window: &Window) -> bool {
    match appearance {
        Appearance::Light => false,
        Appearance::Dark => true,
        Appearance::System => matches!(
            window.appearance(),
            WindowAppearance::Dark | WindowAppearance::VibrantDark
        ),
    }
}

fn palette(theme: &AppTheme, dark: bool) -> Option<&ThemePalette> {
    if dark {
        theme.dark.as_ref().or(theme.light.as_ref())
    } else {
        theme.light.as_ref().or(theme.dark.as_ref())
    }
}

fn latest_custom_over_preset<'a>(
    custom: &'a [AppTheme],
    presets: &'a [AppTheme],
    id: &str,
) -> Option<&'a AppTheme> {
    custom
        .iter()
        .rev()
        .chain(presets.iter())
        .find(|theme| theme.id == id)
}

pub fn colors(id: &str, custom: &[AppTheme], dark: bool) -> Colors {
    if id != DEFAULT_THEME {
        let presets = presets();
        if let Some(resolved) = latest_custom_over_preset(custom, &presets, id)
            .and_then(|theme| palette(theme, dark))
            .and_then(|palette| palette_colors(palette, dark))
        {
            return resolved;
        }
    }
    resolved(theme::default_colors(dark))
}

pub struct ThemeChoice {
    pub appearance: Appearance,
    pub light: String,
    pub dark: String,
    pub custom: Vec<AppTheme>,
}

pub fn apply(window: &mut Window, cx: &mut App, choice: &ThemeChoice) {
    let dark = is_dark(choice.appearance, window);
    let chosen = if crate::contrast::high(cx) {
        crate::contrast::HIGH_CONTRAST_THEME
    } else if dark {
        &choice.dark
    } else {
        &choice.light
    };
    let resolved = colors(chosen, &choice.custom, dark);
    cx.set_global(Palette {
        high_contrast: chosen == crate::contrast::HIGH_CONTRAST_THEME,
        ..Palette::of(&resolved, dark)
    });
    match kit_config(&resolved, dark) {
        Ok(config) => {
            let theme = Theme::global_mut(cx);
            theme.apply_config(&Rc::new(config));
            theme.focus_ring = true;
            window.refresh();
        }
        Err(error) => crate::log(
            cx,
            kchess_contracts::Level::Error,
            "theme",
            &format!("GPUI Kit refused the theme: {error}"),
        ),
    }
}

pub(crate) const OVERLAY: [&str; 2] = ["#00000059", "#00000099"];

fn kit_config(resolved: &Colors, dark: bool) -> serde_json::Result<ThemeConfig> {
    use serde_json::json;
    let mut colors = serde_json::Map::new();
    for (key, name) in KEYS {
        if let Some(value) = resolved.get(*name) {
            colors.insert((*key).to_string(), json!(value));
        }
    }
    colors.insert("overlay".into(), json!(OVERLAY[usize::from(dark)]));
    serde_json::from_value(json!({
        "name": "KChess",
        "mode": if dark { "dark" } else { "light" },
        "radius": f32::from(radii::BOX) as usize,
        "radius.lg": f32::from(radii::BOX) as usize,
        "shadow": false,
        "colors": colors,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Blank;

    impl gpui_kit::Render for Blank {
        fn render(
            &mut self,
            _: &mut gpui_kit::Window,
            _: &mut gpui_kit::Context<Self>,
        ) -> impl gpui_kit::IntoElement {
            gpui_kit::div()
        }
    }

    #[gpui_kit::test]
    fn focus_is_a_neutral_ring(cx: &mut gpui_kit::TestAppContext) {
        use gpui_kit::AppContext as _;
        cx.update(gpui_kit::init);
        let window = cx.add_window(|_, _| Blank);
        for appearance in [Appearance::Light, Appearance::Dark] {
            let choice = ThemeChoice {
                appearance,
                light: "kchess".into(),
                dark: "kchess".into(),
                custom: Vec::new(),
            };
            cx.update_window(window.into(), |_, window, cx| apply(window, cx, &choice))
                .unwrap();
            let (glow, ring, palette) = cx.read(|cx| {
                let theme = Theme::global(cx);
                (theme.focus_ring, theme.ring, *cx.global::<Palette>())
            });
            assert!(glow, "{appearance:?}: a ring around a focused control");
            assert_eq!(ring, palette.text, "{appearance:?}");
            assert_ne!(ring, palette.primary, "{appearance:?}");
        }
    }
}
