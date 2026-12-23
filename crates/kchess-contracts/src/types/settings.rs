use super::*;

wire_enum!(#[doc = "Where board coordinates are shown."] CoordinateMode, COORDINATE_MODES {
    None = "none",
    Inside = "inside",
    Outside = "outside",
    Squares = "squares",
});

wire_enum!(#[doc = "How a pawn reaching the last rank is promoted: always ask, always to a queen, or a queen only when premoving."] PromotionMode, PROMOTION_MODES {
    Ask = "ask",
    Queen = "queen",
    Premove = "premove",
});

wire_enum!(#[doc = "Which set of Lichess clips plays for moves and game events."] SoundTheme, SOUND_THEMES {
    Standard = "standard",
    Piano = "piano",
    Nes = "nes",
    Sfx = "sfx",
    Futuristic = "futuristic",
});

wire_enum!(#[doc = "Whose moves KChess says aloud."] SpeakMoves, SPEAK_MOVES {
    Off = "off",
    Opponent = "opponent",
    All = "all",
});

wire_enum!(#[doc = "How fast KChess speaks."] SpeechRate, SPEECH_RATES {
    Slow = "slow",
    Normal = "normal",
    Fast = "fast",
});

wire_enum!(#[doc = "The language KChess speaks."] SpeechLanguage, SPEECH_LANGUAGES {
    English = "en",
    German = "de",
    Arabic = "ar",
    Spanish = "es",
    French = "fr",
    Portuguese = "pt",
    Russian = "ru",
    Hindi = "hi",
});

wire_enum!(#[doc = "How long a piece takes to slide to its square."] PieceAnimation, PIECE_ANIMATIONS {
    None = "none",
    Fast = "fast",
    Normal = "normal",
    Slow = "slow",
});

wire_enum!(#[doc = "What closing KChess's last window does: `default` as the platform's apps do (keep running on macOS, quit elsewhere), `background` keeps it running for notifications, `quit` quits."] CloseAction, CLOSE_ACTIONS {
    Default = "default",
    Background = "background",
    Quit = "quit",
});

wire_enum!(#[doc = "Which games are reviewed automatically."] ReviewAuto, REVIEW_AUTO {
    Off = "off",
    Recent = "recent",
    All = "all",
});

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct ThemePalette {
    pub bg: String,
    pub text: String,
    pub primary: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub muted: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub elevated: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub accented: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub border: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text_muted: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub success: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub warning: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub info: Option<String>,
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct AppTheme {
    pub id: String,
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub light: Option<ThemePalette>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dark: Option<ThemePalette>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub custom: Option<bool>,
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct CustomThemeReport {
    pub themes: Vec<AppTheme>,
    pub dir: String,
    pub problems: Vec<crate::said::Said>,
}

#[derive(Serialize, Debug, Clone, PartialEq, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
#[schemars(rename = "CoreSettings")]
pub struct CoreSettingsFields {
    pub engine_path: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub second_engine_path: String,
    pub voice_history: bool,
    pub engine_levels: Vec<EngineLevel>,
    pub review_auto: ReviewAuto,
    pub review_on_battery: bool,
    pub receive_challenges: bool,
    pub online_chat: bool,
    pub correspondence_poll: f64,
    pub cloud_eval: bool,
}

#[derive(Serialize, Debug, Clone, PartialEq, schemars::JsonSchema)]
#[serde(transparent)]
pub struct CoreSettings(pub(crate) CoreSettingsFields);

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct FrontendPreferences {
    pub appearance: Appearance,
    pub board_theme: String,
    pub light_theme: String,
    pub dark_theme: String,
    pub piece_set: String,
    pub piece_animation: PieceAnimation,
    pub coordinates: CoordinateMode,
    pub sound_enabled: bool,
    pub sound_volume: f64,
    pub sound_theme: SoundTheme,
    pub premove: bool,
    pub promotion: PromotionMode,
    pub show_legal_moves: bool,
    pub notifications_enabled: bool,
    pub notify_active: bool,
    pub notify_background: bool,
    pub notify_opponent_move: bool,
    pub notify_low_time: bool,
    pub notify_game_events: bool,
    pub notify_computer_move: bool,
    pub notify_sound: bool,
    pub voice_push_to_talk: bool,
    pub voice_confirm_moves: bool,
    pub update_auto_check: bool,
    pub update_auto_download: bool,
    pub update_install_on_quit: bool,
    pub notify_challenges: bool,
    pub notify_following: bool,
    pub zen_mode: bool,
    pub blindfold: bool,
    pub show_opening_name: bool,
    pub swipe_navigation: bool,
    pub swipe_indicator: bool,
    pub puzzle_auto_next: bool,
    pub confirm_correspondence: bool,
    pub figurine_notation: bool,
    pub open_at_login: bool,
    pub close_action: CloseAction,
    pub show_tray_icon: bool,
    pub update_show_notes: bool,
    pub highlight_moves: bool,
    pub premove_queue: bool,
    pub reduce_motion: bool,
    pub confirm_every_move: bool,
    pub speak_moves: SpeakMoves,
    pub speech_rate: SpeechRate,
    pub speak_results: bool,
}

#[derive(Serialize, Debug, Clone, PartialEq, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
#[schemars(rename = "Settings")]
pub struct SettingsFields {
    #[serde(flatten)]
    pub core: CoreSettingsFields,
    #[serde(flatten)]
    pub frontend: FrontendPreferences,
}

#[derive(Serialize, Debug, Clone, PartialEq, schemars::JsonSchema)]
#[serde(transparent)]
pub struct Settings(pub(crate) SettingsFields);

impl Settings {
    pub fn core(&self) -> CoreSettings {
        CoreSettings(self.0.core.clone())
    }
}
