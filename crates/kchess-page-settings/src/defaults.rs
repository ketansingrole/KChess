use std::sync::LazyLock;

use gpui_kit::component::Sizable as _;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::*;
use kchess_contracts::types::SettingsFields;
use kchess_ui::text;
use kchess_ui_app::settings::SettingKey;

use super::{Section, SectionExt as _, TOGGLES, Toggle};
use kchess_ui::icon;

const OTHERS: [(SettingKey, kchess_ui::text::Message, Section); 25] = [
    (
        SettingKey::Appearance,
        text::settings::APPEARANCE,
        Section::Themes,
    ),
    (
        SettingKey::LightTheme,
        text::settings::LIGHT_MODE_THEME,
        Section::Themes,
    ),
    (
        SettingKey::DarkTheme,
        text::settings::DARK_MODE_THEME,
        Section::Themes,
    ),
    (
        SettingKey::BoardTheme,
        text::settings::BOARD_THEME,
        Section::Appearance,
    ),
    (
        SettingKey::PieceSet,
        text::settings::PIECE_SET,
        Section::Appearance,
    ),
    (
        SettingKey::OwnBoardLight,
        text::settings::LIGHT_SQUARES,
        Section::Appearance,
    ),
    (
        SettingKey::OwnBoardDark,
        text::settings::DARK_SQUARES,
        Section::Appearance,
    ),
    (
        SettingKey::OwnBoardPicture,
        text::settings::MY_PICTURE,
        Section::Appearance,
    ),
    (
        SettingKey::OwnBoardSquares,
        text::settings::DRAW_SQUARES_OVER_IT,
        Section::Appearance,
    ),
    (
        SettingKey::PiecesBy,
        text::settings::EACH_PIECE,
        Section::Appearance,
    ),
    (
        SettingKey::OwnPieces,
        text::settings::EACH_PIECE,
        Section::Appearance,
    ),
    (
        SettingKey::PieceAnimation,
        text::settings::PIECE_ANIMATION,
        Section::Appearance,
    ),
    (
        SettingKey::Coordinates,
        text::settings::BOARD_COORDINATES,
        Section::Appearance,
    ),
    (
        SettingKey::FigurineNotation,
        text::settings::PIECE_NOTATION,
        Section::Appearance,
    ),
    (
        SettingKey::SoundTheme,
        text::settings::SOUND_THEME,
        Section::Sound,
    ),
    (
        SettingKey::SoundVolume,
        text::settings::VOLUME,
        Section::Sound,
    ),
    (
        SettingKey::SpeakMoves,
        text::settings::SPEAK_MOVES,
        Section::Sound,
    ),
    (
        SettingKey::SpeechRate,
        text::settings::SPEECH_SPEED,
        Section::Sound,
    ),
    (
        SettingKey::Promotion,
        text::settings::PAWN_PROMOTION,
        Section::Gameplay,
    ),
    (
        SettingKey::EngineLevels,
        text::settings::COMPUTER_LEVELS,
        Section::Gameplay,
    ),
    (
        SettingKey::CorrespondencePoll,
        text::settings::CHECK_CORRESPONDENCE_GAMES,
        Section::Online,
    ),
    (
        SettingKey::EnginePath,
        text::settings::ENGINE,
        Section::Engine,
    ),
    (
        SettingKey::SecondEnginePath,
        text::analysis::SECOND_ENGINE,
        Section::Engine,
    ),
    (
        SettingKey::CloseAction,
        text::settings::WHEN_YOU_CLOSE_THE_WINDOW,
        Section::Notifications,
    ),
    (
        SettingKey::ReviewAuto,
        text::settings::REVIEW_MY_GAMES_AUTOMATICALLY,
        Section::Engine,
    ),
];

const KEPT: [SettingKey; 2] = [SettingKey::EnginePath, SettingKey::SecondEnginePath];

static DEFAULTS: LazyLock<SettingsFields> =
    LazyLock::new(|| kchess_contracts::defaults::default_settings().into_inner());

static TOGGLE_KEYS: LazyLock<Vec<Option<SettingKey>>> =
    LazyLock::new(|| TOGGLES.iter().map(flipped_key).collect());

fn flipped_key(toggle: &Toggle) -> Option<SettingKey> {
    let defaults = &*DEFAULTS;
    let mut flipped = defaults.clone();
    (toggle.set)(&mut flipped, !(toggle.on)(defaults));
    match crate::settings::changes(defaults, &flipped).as_slice() {
        [change] => Some(change.key),
        _ => None,
    }
}

fn toggles() -> impl Iterator<Item = (&'static Toggle, Option<SettingKey>)> {
    TOGGLES.iter().zip(TOGGLE_KEYS.iter().copied())
}

pub fn name(key: SettingKey) -> Option<(&'static str, bool)> {
    toggles()
        .find(|(_, of)| *of == Some(key))
        .map(|(toggle, _)| (toggle.label().as_str(), true))
        .or_else(|| {
            OTHERS
                .iter()
                .find(|(other, _, _)| *other == key)
                .map(|(_, name, _)| (name.as_str(), false))
        })
}

fn section_keys(section: Section) -> Vec<SettingKey> {
    toggles()
        .filter(|(toggle, _)| toggle.section == section)
        .filter_map(|(_, key)| key)
        .chain(
            OTHERS
                .iter()
                .filter(|(_, _, of)| *of == section)
                .map(|(key, _, _)| *key),
        )
        .filter(|key| !KEPT.contains(key))
        .collect()
}

pub(crate) fn toggle_key(id: &str) -> Option<SettingKey> {
    toggles()
        .find(|(toggle, _)| toggle.id == id)
        .and_then(|(_, key)| key)
}

pub(crate) struct Reset<'a> {
    settings: &'a SettingsFields,
    key: SettingKey,
    describe: Box<dyn FnOnce(&SettingsFields) -> SharedString>,
}

impl<'a> Reset<'a> {
    pub(crate) fn new(
        key: SettingKey,
        settings: &'a SettingsFields,
        describe: impl FnOnce(&SettingsFields) -> SharedString + 'static,
    ) -> Self {
        debug_assert!(name(key).is_some(), "no stored setting {key:?}");
        Reset {
            settings,
            key,
            describe: Box::new(describe),
        }
    }

    pub(crate) fn toggle(toggle: &'static Toggle, settings: &'a SettingsFields) -> Option<Self> {
        let on = toggle.on;
        let key = toggle_key(toggle.id)?;
        Some(Reset::new(key, settings, move |defaults| {
            SharedString::new_static(if on(defaults) {
                text::settings::ON.as_str()
            } else {
                text::settings::OFF.as_str()
            })
        }))
    }

    pub(crate) fn button(self, title: &str) -> Option<AnyElement> {
        let Reset {
            settings,
            key,
            describe,
        } = self;
        if KEPT.contains(&key) || is_default(key, settings) {
            return None;
        }
        let default = describe(&DEFAULTS);
        Some(
            crate::widgets::setting_reset_button(
                SharedString::from(format!("reset-{}", key.stored_name())),
                text::settings::reset_to_default(&default).into(),
                text::settings::reset_to_default_2(title, &default).into(),
                move |_, _, cx| {
                    let (defaults, keys) = (DEFAULTS.clone(), [key]);
                    crate::settings::change(cx, move |settings| {
                        *settings = crate::settings::reset(settings, &defaults, &keys);
                    });
                },
            )
            .into_any_element(),
        )
    }
}

pub fn is_default(key: SettingKey, settings: &SettingsFields) -> bool {
    key.same(settings, &DEFAULTS)
}

pub fn restore(section: Section, settings: &SettingsFields) -> Option<impl IntoElement> {
    let keys = section_keys(section);
    if keys.iter().all(|key| is_default(*key, settings)) {
        return None;
    }
    let defaults = DEFAULTS.clone();
    Some(
        Button::new("restore-defaults")
            .ghost()
            .small()
            .icon(icon("rotate-ccw"))
            .label(text::settings::RESTORE_DEFAULTS)
            .accessibility_label(SharedString::from(text::settings::restore_defaults_2(
                section.label(),
            )))
            .on_click(move |_, _, cx| {
                let (defaults, keys) = (defaults.clone(), keys.clone());
                crate::settings::change(cx, move |settings| {
                    *settings = crate::settings::reset(settings, &defaults, &keys);
                });
            }),
    )
}

#[cfg(test)]
mod tests {
    use super::{KEPT, OTHERS, Section, SettingKey, TOGGLES, flipped_key, name, section_keys};
    use std::collections::BTreeSet;

    #[test]
    fn every_setting_is_named_and_restored_with_one_category() {
        let toggled: Vec<SettingKey> = TOGGLES
            .iter()
            .map(|toggle| flipped_key(toggle).unwrap_or_else(|| panic!("{} sets one", toggle.id)))
            .collect();
        let others: Vec<SettingKey> = OTHERS.iter().map(|(key, _, _)| *key).collect();
        let all: BTreeSet<&str> = toggled
            .iter()
            .chain(&others)
            .map(|key| key.stored_name())
            .collect();
        assert_eq!(
            all.len(),
            toggled.len() + others.len(),
            "a setting named twice"
        );
        let stored: BTreeSet<&str> = SettingKey::ALL
            .iter()
            .map(|key| key.stored_name())
            .collect();
        assert_eq!(all, stored);
        for key in SettingKey::ALL {
            assert!(name(*key).is_some(), "{key:?} has no name");
        }
        let restored: Vec<SettingKey> = Section::ALL
            .iter()
            .copied()
            .flat_map(section_keys)
            .collect();
        let expected = SettingKey::ALL
            .iter()
            .filter(|key| !KEPT.contains(key))
            .count();
        assert_eq!(restored.len(), expected, "{restored:?}");
    }
}
