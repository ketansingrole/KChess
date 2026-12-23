use crate::types::{
    Appearance, CloseAction, CoordinateMode, EngineLevel, PieceAnimation, PromotionMode,
    ReviewAuto, SettingsFields,
};

trait AsSwitch {
    fn as_switch(&self) -> Option<bool> {
        None
    }
}

impl AsSwitch for bool {
    fn as_switch(&self) -> Option<bool> {
        Some(*self)
    }
}

impl AsSwitch for String {}
impl AsSwitch for f64 {}
impl AsSwitch for Vec<EngineLevel> {}
impl AsSwitch for Appearance {}
impl AsSwitch for CloseAction {}
impl AsSwitch for CoordinateMode {}
impl AsSwitch for PieceAnimation {}
impl AsSwitch for PromotionMode {}
impl AsSwitch for ReviewAuto {}
impl AsSwitch for crate::types::SoundTheme {}
impl AsSwitch for crate::types::SpeakMoves {}
impl AsSwitch for crate::types::SpeechRate {}

macro_rules! setting_keys {
    ($($variant:ident = $stored:literal => $part:ident . $field:ident,)+) => {
        #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
        pub enum SettingKey {
            $($variant,)+
        }

        impl SettingKey {
            pub const ALL: &[SettingKey] = &[$(SettingKey::$variant),+];

            pub const fn stored_name(self) -> &'static str {
                match self {
                    $(SettingKey::$variant => $stored,)+
                }
            }

            pub fn from_stored(name: &str) -> Option<SettingKey> {
                match name {
                    $($stored => Some(SettingKey::$variant),)+
                    _ => None,
                }
            }

            pub fn same(self, a: &SettingsFields, b: &SettingsFields) -> bool {
                match self {
                    $(SettingKey::$variant => a.$part.$field == b.$part.$field,)+
                }
            }

            pub fn copy(self, from: &SettingsFields, to: &mut SettingsFields) {
                match self {
                    $(SettingKey::$variant => to.$part.$field = from.$part.$field.clone(),)+
                }
            }

            pub fn switch(self, settings: &SettingsFields) -> Option<bool> {
                match self {
                    $(SettingKey::$variant => settings.$part.$field.as_switch(),)+
                }
            }
        }
    };
}

setting_keys! {
    EnginePath = "enginePath" => core.engine_path,
    SecondEnginePath = "secondEnginePath" => core.second_engine_path,
    VoiceHistory = "voiceHistory" => core.voice_history,
    EngineLevels = "engineLevels" => core.engine_levels,
    ReviewAuto = "reviewAuto" => core.review_auto,
    ReviewOnBattery = "reviewOnBattery" => core.review_on_battery,
    ReceiveChallenges = "receiveChallenges" => core.receive_challenges,
    OnlineChat = "onlineChat" => core.online_chat,
    CorrespondencePoll = "correspondencePoll" => core.correspondence_poll,
    CloudEval = "cloudEval" => core.cloud_eval,
    Appearance = "appearance" => frontend.appearance,
    BoardTheme = "boardTheme" => frontend.board_theme,
    LightTheme = "lightTheme" => frontend.light_theme,
    DarkTheme = "darkTheme" => frontend.dark_theme,
    PieceSet = "pieceSet" => frontend.piece_set,
    PieceAnimation = "pieceAnimation" => frontend.piece_animation,
    Coordinates = "coordinates" => frontend.coordinates,
    SoundEnabled = "soundEnabled" => frontend.sound_enabled,
    SoundVolume = "soundVolume" => frontend.sound_volume,
    SoundTheme = "soundTheme" => frontend.sound_theme,
    Premove = "premove" => frontend.premove,
    Promotion = "promotion" => frontend.promotion,
    ShowLegalMoves = "showLegalMoves" => frontend.show_legal_moves,
    NotificationsEnabled = "notificationsEnabled" => frontend.notifications_enabled,
    NotifyActive = "notifyActive" => frontend.notify_active,
    NotifyBackground = "notifyBackground" => frontend.notify_background,
    NotifyOpponentMove = "notifyOpponentMove" => frontend.notify_opponent_move,
    NotifyLowTime = "notifyLowTime" => frontend.notify_low_time,
    NotifyGameEvents = "notifyGameEvents" => frontend.notify_game_events,
    NotifyComputerMove = "notifyComputerMove" => frontend.notify_computer_move,
    NotifySound = "notifySound" => frontend.notify_sound,
    VoicePushToTalk = "voicePushToTalk" => frontend.voice_push_to_talk,
    VoiceConfirmMoves = "voiceConfirmMoves" => frontend.voice_confirm_moves,
    UpdateAutoCheck = "updateAutoCheck" => frontend.update_auto_check,
    UpdateAutoDownload = "updateAutoDownload" => frontend.update_auto_download,
    UpdateInstallOnQuit = "updateInstallOnQuit" => frontend.update_install_on_quit,
    NotifyChallenges = "notifyChallenges" => frontend.notify_challenges,
    NotifyFollowing = "notifyFollowing" => frontend.notify_following,
    ZenMode = "zenMode" => frontend.zen_mode,
    Blindfold = "blindfold" => frontend.blindfold,
    ShowOpeningName = "showOpeningName" => frontend.show_opening_name,
    SwipeNavigation = "swipeNavigation" => frontend.swipe_navigation,
    SwipeIndicator = "swipeIndicator" => frontend.swipe_indicator,
    PuzzleAutoNext = "puzzleAutoNext" => frontend.puzzle_auto_next,
    ConfirmCorrespondence = "confirmCorrespondence" => frontend.confirm_correspondence,
    FigurineNotation = "figurineNotation" => frontend.figurine_notation,
    OpenAtLogin = "openAtLogin" => frontend.open_at_login,
    CloseAction = "closeAction" => frontend.close_action,
    ShowTrayIcon = "showTrayIcon" => frontend.show_tray_icon,
    UpdateShowNotes = "updateShowNotes" => frontend.update_show_notes,
    HighlightMoves = "highlightMoves" => frontend.highlight_moves,
    PremoveQueue = "premoveQueue" => frontend.premove_queue,
    ReduceMotion = "reduceMotion" => frontend.reduce_motion,
    ConfirmEveryMove = "confirmEveryMove" => frontend.confirm_every_move,
    SpeakMoves = "speakMoves" => frontend.speak_moves,
    SpeechRate = "speechRate" => frontend.speech_rate,
    SpeakResults = "speakResults" => frontend.speak_results,
}

pub fn changed(
    before: &SettingsFields,
    after: &SettingsFields,
) -> impl Iterator<Item = SettingKey> {
    SettingKey::ALL
        .iter()
        .copied()
        .filter(move |key| !key.same(before, after))
}

#[cfg(test)]
mod tests {
    use super::SettingKey;

    #[test]
    fn every_stored_setting_is_one_key_in_stored_order() {
        let defaults = crate::defaults::default_settings();
        let mut filled = defaults.clone().into_inner();
        filled.core.second_engine_path = "/engines/second".into();
        let stored = serde_json::to_value(&filled).expect("settings as JSON");
        let names: Vec<&str> = stored
            .as_object()
            .expect("settings are an object")
            .keys()
            .map(String::as_str)
            .collect();
        let keys: Vec<&str> = SettingKey::ALL
            .iter()
            .map(|key| key.stored_name())
            .collect();
        assert_eq!(keys, names);
        for key in SettingKey::ALL {
            assert_eq!(SettingKey::from_stored(key.stored_name()), Some(*key));
        }
        assert_eq!(
            SettingKey::SoundEnabled.switch(&defaults),
            Some(defaults.frontend.sound_enabled)
        );
        assert_eq!(SettingKey::SoundVolume.switch(&defaults), None);
    }

    #[test]
    fn a_copied_setting_changes_alone() {
        let defaults = crate::defaults::default_settings().into_inner();
        let mut other = defaults.clone();
        other.frontend.sound_volume = 0.25;
        other.frontend.zen_mode = !defaults.frontend.zen_mode;
        let mut copied = defaults.clone();
        SettingKey::SoundVolume.copy(&other, &mut copied);
        assert_eq!(
            super::changed(&defaults, &copied).collect::<Vec<_>>(),
            [SettingKey::SoundVolume]
        );
        assert_eq!(
            super::changed(&defaults, &other).collect::<Vec<_>>(),
            [SettingKey::SoundVolume, SettingKey::ZenMode]
        );
    }
}
