use kchess_contracts::types::SettingsFields;

use super::Section;
use kchess_ui::text;

pub struct Toggle {
    pub id: &'static str,
    pub title: text::Message,
    pub hint: Option<text::Message>,
    pub section: Section,
    pub on: fn(&SettingsFields) -> bool,
    pub set: fn(&mut SettingsFields, bool),
    pub quick: Option<Quick>,
}

pub struct Quick {
    pub id: &'static str,
    pub label: Option<text::Message>,
    pub icon: &'static str,
    pub keywords: &'static str,
    pub page_key: Option<fn(&gpui_kit::App) -> Option<String>>,
}

impl Toggle {
    pub fn label(&self) -> text::Message {
        self.quick
            .as_ref()
            .and_then(|quick| quick.label)
            .unwrap_or(self.title)
    }
}

pub(crate) fn toggle(id: &str) -> &'static Toggle {
    TOGGLES
        .iter()
        .find(|toggle| toggle.id == id)
        .unwrap_or_else(|| panic!("no setting toggle {id:?}"))
}

pub(crate) fn titles(section: Section) -> impl Iterator<Item = text::Message> {
    TOGGLES
        .iter()
        .filter(move |toggle| toggle.section == section)
        .map(|toggle| toggle.title)
}

const fn quick(id: &'static str, icon: &'static str, keywords: &'static str) -> Option<Quick> {
    Some(Quick {
        id,
        label: None,
        icon,
        keywords,
        page_key: None,
    })
}

pub static TOGGLES: [Toggle; 38] = [
    Toggle {
        id: "legal-moves",
        title: text::settings::SHOW_POSSIBLE_MOVES,
        hint: None,
        section: Section::Gameplay,
        on: |s| s.frontend.show_legal_moves,
        set: |s, on| s.frontend.show_legal_moves = on,
        quick: quick("showLegalMoves", "locate", "legal dots hints"),
    },
    Toggle {
        id: "highlight-moves",
        title: text::settings::HIGHLIGHT_THE_LAST_MOVE_AND_CHECK,
        hint: None,
        section: Section::Gameplay,
        on: |s| s.frontend.highlight_moves,
        set: |s, on| s.frontend.highlight_moves = on,
        quick: None,
    },
    Toggle {
        id: "premove",
        title: text::settings::PREMOVES,
        hint: Some(text::settings::PLAYS_YOUR_QUEUED_MOVE_AUTOMATICALLY_WHEN),
        section: Section::Gameplay,
        on: |s| s.frontend.premove,
        set: |s, on| s.frontend.premove = on,
        quick: quick("premove", "fast-forward", "queue move"),
    },
    Toggle {
        id: "premove-queue",
        title: text::settings::SEVERAL_PREMOVES_IN_A_ROW,
        hint: Some(text::settings::EACH_PREMOVE_ADDS_TO_THE_LINE),
        section: Section::Gameplay,
        on: |s| s.frontend.premove_queue,
        set: |s, on| s.frontend.premove_queue = on,
        quick: None,
    },
    Toggle {
        id: "reduce-motion",
        title: text::settings::REDUCE_MOTION,
        hint: Some(text::settings::PIECES_AND_PANELS_APPEAR_AT_REST),
        section: Section::Appearance,
        on: |s| s.frontend.reduce_motion,
        set: |s, on| s.frontend.reduce_motion = on,
        quick: quick("reduceMotion", "turtle", "animation accessibility still"),
    },
    Toggle {
        id: "confirm-move",
        title: text::settings::CONFIRM_CORRESPONDENCE_MOVES,
        hint: None,
        section: Section::Gameplay,
        on: |s| s.frontend.confirm_correspondence,
        set: |s, on| s.frontend.confirm_correspondence = on,
        quick: None,
    },
    Toggle {
        id: "confirm-every-move",
        title: text::settings::CONFIRM_EVERY_ONLINE_MOVE,
        hint: Some(text::settings::EACH_MOVE_WAITS_FOR_CONFIRM_OR),
        section: Section::Gameplay,
        on: |s| s.frontend.confirm_every_move,
        set: |s, on| s.frontend.confirm_every_move = on,
        quick: None,
    },
    Toggle {
        id: "opening-names",
        title: text::settings::SHOW_OPENING_NAMES,
        hint: None,
        section: Section::Gameplay,
        on: |s| s.frontend.show_opening_name,
        set: |s, on| s.frontend.show_opening_name = on,
        quick: quick("showOpeningName", "book-marked", "eco"),
    },
    Toggle {
        id: "blindfold",
        title: text::settings::BLINDFOLD,
        hint: Some(text::settings::HIDE_PIECES_WHILE_PLAYING),
        section: Section::Gameplay,
        on: |s| s.frontend.blindfold,
        set: |s, on| s.frontend.blindfold = on,
        quick: quick("blindfold", "eye-off", "hide pieces"),
    },
    Toggle {
        id: "zen-mode",
        title: text::settings::ZEN_MODE,
        hint: Some(text::settings::BOARD_AND_GAME_CONTROLS_ONLY_Z),
        section: Section::Gameplay,
        on: |s| s.frontend.zen_mode,
        set: |s, on| s.frontend.zen_mode = on,
        quick: Some(Quick {
            id: "zenMode",
            label: None,
            icon: "minimize",
            keywords: "focus distraction",
            page_key: Some(|cx| kchess_ui::keys::keys(&kchess_ui_board::ToggleZen, cx)),
        }),
    },
    Toggle {
        id: "puzzle-next",
        title: text::settings::NEXT_PUZZLE_AFTER_SOLVING,
        hint: None,
        section: Section::Gameplay,
        on: |s| s.frontend.puzzle_auto_next,
        set: |s, on| s.frontend.puzzle_auto_next = on,
        quick: None,
    },
    Toggle {
        id: "swipe-navigation",
        title: text::settings::TWO_FINGER_SWIPE,
        hint: Some(text::settings::GO_BACK_AND_FORWARD_WITH_A),
        section: Section::Gestures,
        on: |s| s.frontend.swipe_navigation,
        set: |s, on| s.frontend.swipe_navigation = on,
        quick: quick("swipeNavigation", "hand", "gesture trackpad back forward"),
    },
    Toggle {
        id: "swipe-indicator",
        title: text::settings::SWIPE_FEEDBACK,
        hint: Some(text::settings::SHOW_AN_EDGE_HINT_THAT_FOLLOWS),
        section: Section::Gestures,
        on: |s| s.frontend.swipe_indicator,
        set: |s, on| s.frontend.swipe_indicator = on,
        quick: None,
    },
    Toggle {
        id: "receive-challenges",
        title: text::settings::RECEIVE_CHALLENGES,
        hint: None,
        section: Section::Online,
        on: |s| s.core.receive_challenges,
        set: |s, on| s.core.receive_challenges = on,
        quick: None,
    },
    Toggle {
        id: "online-chat",
        title: text::settings::GAME_CHAT,
        hint: None,
        section: Section::Online,
        on: |s| s.core.online_chat,
        set: |s, on| s.core.online_chat = on,
        quick: None,
    },
    Toggle {
        id: "cloud-eval",
        title: text::settings::LICHESS_CLOUD_EVALUATION,
        hint: Some(text::settings::SENDS_ANALYSED_POSITIONS_TO_LICHESS_PAUSED),
        section: Section::Analysis,
        on: |s| s.core.cloud_eval,
        set: |s, on| s.core.cloud_eval = on,
        quick: quick("cloudEval", "cloud", "analysis engine"),
    },
    Toggle {
        id: "sound",
        title: text::settings::GAME_SOUNDS,
        hint: None,
        section: Section::Sound,
        on: |s| s.frontend.sound_enabled,
        set: |s, on| s.frontend.sound_enabled = on,
        quick: Some(Quick {
            id: "soundEnabled",
            label: Some(text::settings::SOUND),
            icon: "volume-2",
            keywords: "mute audio",
            page_key: None,
        }),
    },
    Toggle {
        id: "speak-results",
        title: text::settings::SPEAK_GAME_RESULTS,
        hint: None,
        section: Section::Sound,
        on: |s| s.frontend.speak_results,
        set: |s, on| s.frontend.speak_results = on,
        quick: None,
    },
    Toggle {
        id: "notifications",
        title: text::settings::DESKTOP_NOTIFICATIONS,
        hint: None,
        section: Section::Notifications,
        on: |s| s.frontend.notifications_enabled,
        set: |s, on| s.frontend.notifications_enabled = on,
        quick: Some(Quick {
            id: "notificationsEnabled",
            label: Some(text::settings::NOTIFICATIONS),
            icon: "bell",
            keywords: "alerts",
            page_key: None,
        }),
    },
    Toggle {
        id: "show-tray",
        title: if cfg!(target_os = "macos") {
            text::settings::SHOW_IN_MENU_BAR
        } else {
            text::settings::SHOW_IN_SYSTEM_TRAY
        },
        hint: if cfg!(target_os = "macos") {
            None
        } else {
            Some(text::settings::WHEN_OFF_CLOSING_THE_WINDOW_QUITS)
        },
        section: Section::Notifications,
        on: |s| s.frontend.show_tray_icon,
        set: |s, on| s.frontend.show_tray_icon = on,
        quick: None,
    },
    Toggle {
        id: "open-at-login",
        title: text::settings::OPEN_KCHESS_WHEN_YOU_LOG_IN,
        hint: Some(text::settings::WITHOUT_A_WINDOW_WHEN_IT_KEEPS),
        section: Section::Notifications,
        on: |s| s.frontend.open_at_login,
        set: |s, on| s.frontend.open_at_login = on,
        quick: None,
    },
    Toggle {
        id: "notify-active",
        title: text::settings::WHILE_IM_USING_KCHESS,
        hint: None,
        section: Section::Notifications,
        on: |s| s.frontend.notify_active,
        set: |s, on| s.frontend.notify_active = on,
        quick: None,
    },
    Toggle {
        id: "notify-background",
        title: text::settings::WHILE_KCHESS_IS_IN_THE_BACKGROUND,
        hint: None,
        section: Section::Notifications,
        on: |s| s.frontend.notify_background,
        set: |s, on| s.frontend.notify_background = on,
        quick: None,
    },
    Toggle {
        id: "notify-opponent",
        title: text::settings::OPPONENT_MOVES,
        hint: None,
        section: Section::Notifications,
        on: |s| s.frontend.notify_opponent_move,
        set: |s, on| s.frontend.notify_opponent_move = on,
        quick: None,
    },
    Toggle {
        id: "notify-low-time",
        title: text::settings::LOW_ON_TIME,
        hint: None,
        section: Section::Notifications,
        on: |s| s.frontend.notify_low_time,
        set: |s, on| s.frontend.notify_low_time = on,
        quick: None,
    },
    Toggle {
        id: "notify-games",
        title: text::settings::GAME_START_AND_RESULT,
        hint: None,
        section: Section::Notifications,
        on: |s| s.frontend.notify_game_events,
        set: |s, on| s.frontend.notify_game_events = on,
        quick: None,
    },
    Toggle {
        id: "notify-computer",
        title: text::settings::COMPUTER_MOVES,
        hint: None,
        section: Section::Notifications,
        on: |s| s.frontend.notify_computer_move,
        set: |s, on| s.frontend.notify_computer_move = on,
        quick: None,
    },
    Toggle {
        id: "notify-challenges",
        title: text::settings::CHALLENGES,
        hint: None,
        section: Section::Notifications,
        on: |s| s.frontend.notify_challenges,
        set: |s, on| s.frontend.notify_challenges = on,
        quick: None,
    },
    Toggle {
        id: "notify-following",
        title: text::settings::FOLLOWING_STARTS_A_GAME,
        hint: None,
        section: Section::Notifications,
        on: |s| s.frontend.notify_following,
        set: |s, on| s.frontend.notify_following = on,
        quick: None,
    },
    Toggle {
        id: "notify-sound",
        title: text::settings::SYSTEM_SOUND,
        hint: Some(text::settings::FOR_SYSTEM_NOTIFICATIONS),
        section: Section::Notifications,
        on: |s| s.frontend.notify_sound,
        set: |s, on| s.frontend.notify_sound = on,
        quick: None,
    },
    Toggle {
        id: "voice-confirm",
        title: text::settings::CONFIRM_SPOKEN_MOVES,
        hint: Some(text::settings::SAY_CONFIRM_BEFORE_PLAYING_THE_MOVE),
        section: Section::Voice,
        on: |s| s.frontend.voice_confirm_moves,
        set: |s, on| s.frontend.voice_confirm_moves = on,
        quick: None,
    },
    Toggle {
        id: "voice-push-to-talk",
        title: text::settings::HOLD_TO_SPEAK,
        hint: Some(text::settings::HOLD_SPACE_OR_THE_ON_SCREEN),
        section: Section::Voice,
        on: |s| s.frontend.voice_push_to_talk,
        set: |s, on| s.frontend.voice_push_to_talk = on,
        quick: None,
    },
    Toggle {
        id: "voice-history",
        title: text::settings::KEEP_VOICE_HISTORY,
        hint: Some(text::settings::SAVES_RECOGNISED_TEXT_ON_THIS_DEVICE),
        section: Section::Voice,
        on: |s| s.core.voice_history,
        set: |s, on| s.core.voice_history = on,
        quick: None,
    },
    Toggle {
        id: "review-battery",
        title: text::settings::ALSO_ON_BATTERY_POWER,
        hint: Some(text::settings::USES_MORE_POWER_REVIEWS_OTHERWISE_WAIT),
        section: Section::Engine,
        on: |s| s.core.review_on_battery,
        set: |s, on| s.core.review_on_battery = on,
        quick: None,
    },
    Toggle {
        id: "update-auto-check",
        title: text::settings::AUTOMATICALLY_CHECK_FOR_UPDATES,
        hint: Some(text::settings::ON_STARTUP_AND_EVERY_SIX_HOURS),
        section: Section::Updates,
        on: |s| s.frontend.update_auto_check,
        set: |s, on| s.frontend.update_auto_check = on,
        quick: None,
    },
    Toggle {
        id: "update-auto-download",
        title: text::settings::DOWNLOAD_UPDATES_IN_THE_BACKGROUND,
        hint: Some(text::settings::TURNING_THIS_OFF_DOES_NOT_CANCEL),
        section: Section::Updates,
        on: |s| s.frontend.update_auto_download,
        set: |s, on| s.frontend.update_auto_download = on,
        quick: None,
    },
    Toggle {
        id: "update-install-on-quit",
        title: text::settings::INSTALL_UPDATES_WHEN_I_QUIT,
        hint: Some(text::settings::KCHESS_WILL_NOT_QUIT_OR_RESTART),
        section: Section::Updates,
        on: |s| s.frontend.update_install_on_quit,
        set: |s, on| s.frontend.update_install_on_quit = on,
        quick: None,
    },
    Toggle {
        id: "update-show-notes",
        title: text::settings::SHOW_WHATS_NEW_WITH_UPDATES,
        hint: None,
        section: Section::Updates,
        on: |s| s.frontend.update_show_notes,
        set: |s, on| s.frontend.update_show_notes = on,
        quick: None,
    },
];
