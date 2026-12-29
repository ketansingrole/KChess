use crate::types::{
    Appearance, CloseAction, CoordinateMode, CoreSettingsFields, FrontendPreferences,
    PieceAnimation, PieceChoices, PiecesBy, PromotionMode, ReviewAuto, Settings, SettingsFields,
};
use kchess_domain::training::engine_levels;

const DEFAULT_CORRESPONDENCE_POLL_MINUTES: f64 = 5.0;
const DEFAULT_SOUND_VOLUME: f64 = 0.7;
pub(crate) const OWN_BOARD_LIGHT: &str = "#d9e4f2";
pub(crate) const OWN_BOARD_DARK: &str = "#5b7ba8";

pub fn default_settings() -> Settings {
    let engine_levels = engine_levels::default_levels().to_vec();
    Settings(SettingsFields {
        core: CoreSettingsFields {
            engine_path: String::new(),
            second_engine_path: String::new(),
            voice_history: true,
            engine_levels,
            review_auto: ReviewAuto::Recent,
            review_on_battery: false,
            receive_challenges: true,
            online_chat: true,
            correspondence_poll: DEFAULT_CORRESPONDENCE_POLL_MINUTES,
            cloud_eval: false,
        },
        frontend: FrontendPreferences {
            appearance: Appearance::System,
            board_theme: "brown".into(),
            light_theme: "kchess".into(),
            dark_theme: "kchess".into(),
            piece_set: "cburnett".into(),
            piece_animation: PieceAnimation::Normal,
            coordinates: CoordinateMode::Inside,
            sound_enabled: true,
            sound_volume: DEFAULT_SOUND_VOLUME,
            sound_theme: crate::types::SoundTheme::Standard,
            premove: true,
            promotion: PromotionMode::Premove,
            show_legal_moves: true,
            notifications_enabled: true,
            notify_active: false,
            notify_background: true,
            notify_opponent_move: true,
            notify_low_time: true,
            notify_game_events: true,
            notify_computer_move: true,
            notify_sound: false,
            voice_push_to_talk: false,
            voice_confirm_moves: true,
            update_auto_check: true,
            update_auto_download: true,
            update_install_on_quit: true,
            notify_challenges: true,
            notify_following: true,
            zen_mode: false,
            blindfold: false,
            show_opening_name: true,
            swipe_navigation: true,
            swipe_indicator: true,
            puzzle_auto_next: false,
            confirm_correspondence: true,
            figurine_notation: false,
            open_at_login: false,
            close_action: CloseAction::Default,
            show_tray_icon: true,
            update_show_notes: true,
            highlight_moves: true,
            premove_queue: false,
            reduce_motion: false,
            confirm_every_move: false,
            speak_moves: crate::types::SpeakMoves::Off,
            speech_rate: crate::types::SpeechRate::Normal,
            speak_results: true,
            own_board_light: OWN_BOARD_LIGHT.into(),
            own_board_dark: OWN_BOARD_DARK.into(),
            own_board_picture: String::new(),
            own_board_squares: true,
            pieces_by: PiecesBy::Color,
            own_pieces: PieceChoices::default(),
        },
    })
}

#[cfg(test)]
mod tests {
    use crate::types::{CoreSettings, ReviewAuto, Settings};

    #[test]
    fn the_defaults_pass_their_check() {
        let defaults = super::default_settings();
        assert_eq!(Settings::new(defaults.get().clone()), Ok(defaults.clone()));
        assert_eq!(
            CoreSettings::new(defaults.core.clone()),
            Ok(defaults.core())
        );
    }

    #[test]
    fn checked_settings_hold_checked_core_settings() {
        let mut fields = super::default_settings().into_inner();
        fields.core.engine_levels.reverse();
        fields.core.review_auto = ReviewAuto::All;
        fields.core.correspondence_poll = 30.0;
        fields.frontend.sound_volume = 3.0;
        let settings = Settings::new(fields).expect("edited settings pass their check");
        assert_eq!(settings.frontend.sound_volume, 1.0);
        assert_eq!(
            CoreSettings::new(settings.core.clone()),
            Ok(settings.core())
        );
    }

    #[test]
    fn settings_their_check_refuses_are_not_made() {
        let mut fields = super::default_settings().into_inner();
        fields.core.engine_levels.clear();
        assert_eq!(
            Settings::new(fields.clone()).map_err(|refused| refused.message),
            Err("Keep at least one computer level.".to_owned())
        );
        assert_eq!(
            CoreSettings::new(fields.core).map_err(|refused| refused.message),
            Err("Keep at least one computer level.".to_owned())
        );
    }
}
