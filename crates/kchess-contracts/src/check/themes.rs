use serde::{Deserialize, Serialize};

use kchess_domain::js;
use kchess_domain::misc::patterns;

use super::*;
use crate::types::{AppTheme, ThemePalette};

const HEX: crate::said::Said = crate::said::CHECK_COLOURS_MUST_BE_HEX_LIKE_1A2B3C;
const NAME: crate::said::Said = crate::said::CHECK_A_THEME_NEEDS_A_NAME;

#[derive(Deserialize, schemars::JsonSchema)]
#[serde(expecting = "an object")]
struct SentTheme {
    id: String,
    name: String,
    light: Option<ThemePalette>,
    dark: Option<ThemePalette>,
}

fn hex_colours(palette: &ThemePalette) -> Result<(), Refusal> {
    let optional = [
        &palette.muted,
        &palette.elevated,
        &palette.accented,
        &palette.border,
        &palette.text_muted,
        &palette.success,
        &palette.warning,
        &palette.error,
        &palette.info,
    ];
    [&palette.bg, &palette.text, &palette.primary]
        .into_iter()
        .chain(optional.into_iter().flatten())
        .try_for_each(|color| matches(color, patterns::hex_color, Some(HEX), "", ""))
}

impl TryFrom<Value> for ThemeFile {
    type Error = Refusal;

    fn try_from(value: Value) -> Result<Self, Refusal> {
        let sent: SentTheme = decode(value, |keys| match keys {
            [] => Some(crate::said::CHECK_A_THEME_FILE_MUST_BE_A_JSON_OBJECT),
            ["id"] => Some(crate::said::CHECK_A_THEME_NEEDS_AN_ID),
            ["name"] => Some(NAME),
            ["light" | "dark", _] => Some(HEX),
            _ => None,
        })?;
        let id = Some(crate::said::CHECK_THE_ID_MUST_BE_1_32_CHARACTERS_A);
        matches(&sent.id, patterns::theme_id, id, "", "")?;
        let name = js::trim(&sent.name).to_owned();
        min_chars(&name, 1, Some(NAME), "")?;
        max_chars(&name, 40, Some(crate::said::CHECK_THE_NAME_IS_TOO_LONG), "")?;
        let (light, dark) = (sent.light, sent.dark);
        light.iter().chain(&dark).try_for_each(hex_colours)?;
        let palette = Some(crate::said::CHECK_ADD_A_DARK_OR_LIGHT_PALETTE);
        ensure(light.is_some() || dark.is_some(), palette, "", String::new)?;
        Ok(ThemeFile(AppTheme {
            id: sent.id,
            name,
            light,
            dark,
            custom: None,
        }))
    }
}

#[derive(Serialize, Debug, Clone, PartialEq, schemars::JsonSchema)]
#[serde(transparent)]
pub struct ThemeFile(AppTheme);

impl ThemeFile {
    pub fn into_theme(self) -> AppTheme {
        self.0
    }
}

parsed!(ThemeFile);
