use serde::{Deserialize, Serialize};

use kchess_domain::js;
use kchess_domain::misc::patterns;
use kchess_domain::variant::VARIANTS;

use super::*;
use crate::types::{
    APPEARANCES, CLOSE_ACTIONS, COORDINATE_MODES, CoreSettings, CoreSettingsFields, ENGINE_LEVELS,
    FrontendPreferences, GamePageQuery, GamePageQueryFields, InsightsFilters,
    InsightsFiltersFields, InsightsQuery, PIECE_ANIMATIONS, PROMOTION_MODES, REVIEW_AUTO, SPEEDS,
    Settings, SettingsFields,
};

#[derive(Serialize, Debug, Clone, PartialEq, Eq, Hash, schemars::JsonSchema)]
#[serde(transparent)]
pub struct GameAccount(String);

impl TryFrom<Value> for GameAccount {
    type Error = Refusal;

    fn try_from(value: Value) -> Result<Self, Refusal> {
        let text: String = decode(value, |_| Some(USERNAME))?;
        game_account(&text, "").map(GameAccount)
    }
}

fn game_account(text: &str, path: &str) -> Result<String, Refusal> {
    let trimmed = js::trim(text);
    matches(trimmed, patterns::game_account, Some(USERNAME), path, "")?;
    Ok(trimmed.to_owned())
}

const CHESSCOM_USERNAME: crate::said::Said = crate::said::CHECK_ENTER_A_VALID_CHESS_COM_USERNAME;

#[derive(Serialize, Debug, Clone, PartialEq, Eq, Hash, schemars::JsonSchema)]
#[serde(transparent)]
pub struct ChesscomUsername(String);

impl TryFrom<Value> for ChesscomUsername {
    type Error = Refusal;

    fn try_from(value: Value) -> Result<Self, Refusal> {
        let text: String = decode(value, |_| Some(CHESSCOM_USERNAME))?;
        let trimmed = js::trim(&text);
        matches(
            trimmed,
            kchess_domain::chesscom::is_username,
            Some(CHESSCOM_USERNAME),
            "",
            "",
        )?;
        Ok(ChesscomUsername(trimmed.to_owned()))
    }
}

#[derive(Serialize, Debug, Clone, PartialEq, Eq, Hash, schemars::JsonSchema)]
#[serde(transparent)]
pub struct FriendList(Vec<String>);

impl TryFrom<Value> for FriendList {
    type Error = Refusal;

    fn try_from(value: Value) -> Result<Self, Refusal> {
        let names: Vec<String> = decode(value, |keys| match keys {
            [] => Some(crate::said::CHECK_INVALID_USERS),
            _ => Some(USERNAME),
        })?;
        let names = names
            .into_iter()
            .map(|name| check::<Username>(Value::String(name)).map(|Username(name)| name))
            .collect::<Result<Vec<_>, _>>()?;
        ensure(
            !names.is_empty(),
            Some(crate::said::CHECK_CHOOSE_AT_LEAST_ONE_PLAYER),
            "",
            String::new,
        )?;
        max_items(&names, 1000, Some(crate::said::CHECK_INVALID_USERS), "")?;
        Ok(FriendList(names))
    }
}

#[derive(Serialize, Debug, Clone, PartialEq, Eq, Hash, schemars::JsonSchema)]
#[serde(transparent)]
pub struct MessageText(String);

impl TryFrom<Value> for MessageText {
    type Error = Refusal;

    fn try_from(value: Value) -> Result<Self, Refusal> {
        let text: String = decode(value, |_| Some(crate::said::CHECK_INVALID_MESSAGE))?;
        let text = js::trim(&text);
        min_chars(text, 1, Some(crate::said::CHECK_TYPE_A_MESSAGE_FIRST), "")?;
        max_chars(
            text,
            8000,
            Some(crate::said::CHECK_MESSAGES_ARE_LIMITED_TO_8_000_CHARACTERS),
            "",
        )?;
        Ok(MessageText(text.to_owned()))
    }
}

#[derive(Serialize, Debug, Clone, PartialEq, Eq, Hash, schemars::JsonSchema)]
#[serde(transparent)]
pub struct NoteText(String);

impl TryFrom<Value> for NoteText {
    type Error = Refusal;

    fn try_from(value: Value) -> Result<Self, Refusal> {
        let text: String = decode(value, |_| Some(crate::said::CHECK_INVALID_NOTE))?;
        let text = js::trim(&text);
        min_chars(text, 1, Some(crate::said::CHECK_TYPE_A_NOTE_FIRST), "")?;
        max_chars(
            text,
            2000,
            Some(crate::said::CHECK_NOTES_ARE_LIMITED_TO_2_000_CHARACTERS),
            "",
        )?;
        Ok(NoteText(text.to_owned()))
    }
}

#[derive(Serialize, Debug, Clone, Copy, PartialEq, Eq, Hash, schemars::JsonSchema)]
#[serde(transparent)]
pub struct FideId(u64);

impl TryFrom<Value> for FideId {
    type Error = Refusal;

    fn try_from(value: Value) -> Result<Self, Refusal> {
        const INVALID: crate::said::Said = crate::said::CHECK_INVALID_FIDE_ID;
        let id: u64 = decode(value, |_| Some(INVALID))?;
        within(id, 1, 999_999_999, Some(INVALID), "")?;
        Ok(FideId(id))
    }
}

#[derive(Serialize, Debug, Clone, PartialEq, Eq, Hash, schemars::JsonSchema)]
#[serde(transparent)]
pub struct FideQuery(String);

impl TryFrom<Value> for FideQuery {
    type Error = Refusal;

    fn try_from(value: Value) -> Result<Self, Refusal> {
        const INVALID: crate::said::Said = crate::said::CHECK_INVALID_SEARCH;
        let text: String = decode(value, |_| Some(INVALID))?;
        let text = js::trim(&text);
        max_chars(text, 100, Some(INVALID), "")?;
        ensure(
            !text.chars().any(char::is_control),
            Some(INVALID),
            "",
            String::new,
        )?;
        Ok(FideQuery(text.to_owned()))
    }
}

const NOTIFY: crate::said::Said = crate::said::CHECK_INVALID_NOTIFICATION_SETTING;

fn settings_messages(keys: &[&str]) -> Msg {
    Some(match keys {
        ["appearance"] => crate::said::CHECK_INVALID_APPEARANCE,
        ["boardTheme"] => crate::said::CHECK_INVALID_BOARD_THEME,
        ["lightTheme" | "darkTheme"] => crate::said::CHECK_INVALID_COLOUR_THEME,
        ["pieceSet"] => crate::said::CHECK_INVALID_PIECE_SET,
        ["pieceAnimation"] => crate::said::CHECK_INVALID_PIECE_ANIMATION,
        ["coordinates"] => crate::said::CHECK_INVALID_COORDINATES_MODE,
        ["soundEnabled" | "speakResults"] => crate::said::CHECK_INVALID_SOUND_SETTING,
        ["soundVolume"] => crate::said::CHECK_INVALID_SOUND_VOLUME,
        ["enginePath"] => crate::said::CHECK_INVALID_ENGINE_PATH,
        ["premove" | "premoveQueue"] => crate::said::CHECK_INVALID_PREMOVE_SETTING,
        ["promotion"] => crate::said::CHECK_INVALID_PROMOTION_SETTING,
        ["showLegalMoves"] => crate::said::CHECK_INVALID_LEGAL_MOVES_SETTING,
        ["highlightMoves"] => crate::said::CHECK_INVALID_HIGHLIGHT_SETTING,
        ["reduceMotion"] => crate::said::CHECK_INVALID_MOTION_SETTING,
        ["voicePushToTalk" | "voiceConfirmMoves" | "voiceHistory"] => {
            crate::said::CHECK_INVALID_VOICE_SETTING
        }
        ["updateAutoCheck" | "updateAutoDownload" | "updateInstallOnQuit" | "updateShowNotes"] => {
            crate::said::CHECK_INVALID_UPDATE_SETTING
        }
        ["engineLevels"] => crate::said::CHECK_INVALID_COMPUTER_LEVELS,
        ["engineLevels", "[]"] => crate::said::CHECK_INVALID_ENGINE_LEVEL,
        ["reviewAuto" | "reviewOnBattery"] => crate::said::CHECK_INVALID_REVIEW_SETTING,
        ["receiveChallenges"] => crate::said::CHECK_INVALID_CHALLENGE_SETTING,
        ["onlineChat"] => crate::said::CHECK_INVALID_CHAT_SETTING,
        ["correspondencePoll"] => crate::said::CHECK_INVALID_CORRESPONDENCE_CHECK_INTERVAL,
        ["zenMode"] => crate::said::CHECK_INVALID_ZEN_MODE_SETTING,
        ["blindfold"] => crate::said::CHECK_INVALID_BLINDFOLD_SETTING,
        ["cloudEval"] => crate::said::CHECK_INVALID_CLOUD_EVALUATION_SETTING,
        ["showOpeningName"] => crate::said::CHECK_INVALID_OPENING_NAME_SETTING,
        ["swipeNavigation" | "swipeIndicator"] => crate::said::CHECK_INVALID_SWIPE_SETTING,
        ["puzzleAutoNext"] => crate::said::CHECK_INVALID_PUZZLE_SETTING,
        ["confirmCorrespondence" | "confirmEveryMove"] => {
            crate::said::CHECK_INVALID_MOVE_CONFIRMATION_SETTING
        }
        ["figurineNotation"] => crate::said::CHECK_INVALID_NOTATION_SETTING,
        ["openAtLogin" | "closeAction" | "showTrayIcon"] => {
            crate::said::CHECK_INVALID_BACKGROUND_SETTING
        }
        ["notificationsEnabled"] => NOTIFY,
        [key] if key.starts_with("notify") => NOTIFY,
        _ => crate::said::CHECK_INVALID_SETTINGS,
    })
}

fn chosen<T: serde::de::DeserializeOwned>(text: String) -> Result<T, Refusal> {
    serde_json::from_value(serde_json::Value::String(text))
        .map_err(|error| crate::said::Said::data(error.to_string()))
}

#[derive(Deserialize, schemars::JsonSchema)]
#[serde(expecting = "an object")]
#[serde(rename_all = "camelCase")]
struct SentCoreSettings {
    engine_path: String,
    #[serde(default)]
    second_engine_path: String,
    engine_levels: Vec<String>,
    review_auto: String,
    review_on_battery: bool,
    receive_challenges: bool,
    online_chat: bool,
    correspondence_poll: u64,
    cloud_eval: bool,
    voice_history: bool,
}

fn core_settings(sent: SentCoreSettings) -> Result<CoreSettingsFields, Refusal> {
    for path in [&sent.engine_path, &sent.second_engine_path] {
        max_chars(path, 4096, Some(crate::said::CHECK_INVALID_ENGINE_PATH), "")?;
    }
    for level in &sent.engine_levels {
        one_of(
            level,
            ENGINE_LEVELS,
            Some(crate::said::CHECK_INVALID_ENGINE_LEVEL),
            "",
        )?;
    }
    ensure(
        !sent.engine_levels.is_empty(),
        Some(crate::said::CHECK_KEEP_AT_LEAST_ONE_COMPUTER_LEVEL),
        "",
        String::new,
    )?;
    let engine_levels = ENGINE_LEVELS
        .iter()
        .filter(|level| sent.engine_levels.iter().any(|chosen| chosen == *level))
        .map(|level| chosen((*level).to_owned()))
        .collect::<Result<_, _>>()?;
    one_of(
        &sent.review_auto,
        REVIEW_AUTO,
        Some(crate::said::CHECK_INVALID_REVIEW_SETTING),
        "",
    )?;
    let poll = Some(crate::said::CHECK_INVALID_CORRESPONDENCE_CHECK_INTERVAL);
    within(sent.correspondence_poll, 0, 120, poll, "")?;
    Ok(CoreSettingsFields {
        engine_path: sent.engine_path,
        second_engine_path: sent.second_engine_path,
        voice_history: sent.voice_history,
        engine_levels,
        review_auto: chosen(sent.review_auto)?,
        review_on_battery: sent.review_on_battery,
        receive_challenges: sent.receive_challenges,
        online_chat: sent.online_chat,
        correspondence_poll: sent.correspondence_poll as f64,
        cloud_eval: sent.cloud_eval,
    })
}

impl TryFrom<Value> for CoreSettings {
    type Error = Refusal;

    fn try_from(value: Value) -> Result<Self, Refusal> {
        core_settings(decode(value, settings_messages)?).map(CoreSettings)
    }
}

#[derive(Deserialize, schemars::JsonSchema)]
#[serde(expecting = "an object")]
#[serde(rename_all = "camelCase")]
struct SentSettings {
    appearance: String,
    board_theme: String,
    light_theme: String,
    dark_theme: String,
    piece_set: String,
    piece_animation: String,
    coordinates: String,
    sound_enabled: bool,
    sound_volume: f64,
    #[serde(default = "standard_sounds")]
    sound_theme: String,
    engine_path: String,
    #[serde(default)]
    second_engine_path: String,
    premove: bool,
    promotion: String,
    show_legal_moves: bool,
    notifications_enabled: bool,
    notify_active: bool,
    notify_background: bool,
    notify_opponent_move: bool,
    notify_low_time: bool,
    notify_game_events: bool,
    notify_computer_move: bool,
    notify_sound: bool,
    voice_push_to_talk: bool,
    voice_confirm_moves: bool,
    voice_history: bool,
    update_auto_check: bool,
    update_auto_download: bool,
    update_install_on_quit: bool,
    engine_levels: Vec<String>,
    review_auto: String,
    review_on_battery: bool,
    receive_challenges: bool,
    notify_challenges: bool,
    online_chat: bool,
    correspondence_poll: u64,
    zen_mode: bool,
    blindfold: bool,
    cloud_eval: bool,
    show_opening_name: bool,
    swipe_navigation: bool,
    swipe_indicator: bool,
    puzzle_auto_next: bool,
    #[serde(default = "on")]
    confirm_correspondence: bool,
    #[serde(default)]
    figurine_notation: bool,
    #[serde(default)]
    open_at_login: bool,
    #[serde(default = "platform_close")]
    close_action: String,
    #[serde(default = "on")]
    show_tray_icon: bool,
    #[serde(default = "on")]
    update_show_notes: bool,
    #[serde(default = "on")]
    highlight_moves: bool,
    #[serde(default)]
    premove_queue: bool,
    #[serde(default)]
    reduce_motion: bool,
    #[serde(default)]
    confirm_every_move: bool,
    #[serde(default = "silent")]
    speak_moves: String,
    #[serde(default = "normal_rate")]
    speech_rate: String,
    #[serde(default = "on")]
    speak_results: bool,
    #[serde(default = "on")]
    notify_following: bool,
}

fn on() -> bool {
    true
}

fn platform_close() -> String {
    "default".into()
}

fn standard_sounds() -> String {
    crate::types::SoundTheme::Standard.as_str().into()
}

fn silent() -> String {
    crate::types::SpeakMoves::Off.as_str().into()
}

fn normal_rate() -> String {
    crate::types::SpeechRate::Normal.as_str().into()
}

fn theme_setting(id: &str, msg: crate::said::Said) -> Result<(), Refusal> {
    matches(id, patterns::theme_id, Some(msg), "", "")
}

#[derive(Serialize, Debug, Clone, PartialEq, Eq, Hash, schemars::JsonSchema)]
#[serde(transparent)]
pub struct SettingsFilePath(String);

impl TryFrom<Value> for SettingsFilePath {
    type Error = Refusal;

    fn try_from(value: Value) -> Result<Self, Refusal> {
        const PATH: crate::said::Said = crate::said::CHECK_CHOOSE_A_JSON_FILE;
        let path: String = decode(value, |_| Some(PATH))?;
        ensure(
            std::path::Path::new(&path).is_absolute()
                && path.len() <= 4096
                && !path.contains('\0')
                && path.to_ascii_lowercase().ends_with(".json"),
            Some(PATH),
            "",
            String::new,
        )?;
        Ok(SettingsFilePath(path))
    }
}

#[derive(Serialize, Debug, Clone, PartialEq, Eq, Hash, schemars::JsonSchema)]
#[serde(transparent)]
pub struct EnginePath(String);

impl TryFrom<Value> for EnginePath {
    type Error = Refusal;

    fn try_from(value: Value) -> Result<Self, Refusal> {
        const PATH: crate::said::Said = crate::said::CHECK_INVALID_ENGINE_PATH;
        let path: String = decode(value, |_| Some(PATH))?;
        max_chars(&path, 4096, Some(PATH), "")?;
        Ok(EnginePath(path))
    }
}

impl TryFrom<Value> for Settings {
    type Error = Refusal;

    fn try_from(value: Value) -> Result<Self, Refusal> {
        let s: SentSettings = decode(value, settings_messages)?;
        one_of(
            &s.appearance,
            APPEARANCES,
            Some(crate::said::CHECK_INVALID_APPEARANCE),
            "",
        )?;
        theme_setting(&s.board_theme, crate::said::CHECK_INVALID_BOARD_THEME)?;
        theme_setting(&s.light_theme, crate::said::CHECK_INVALID_COLOUR_THEME)?;
        theme_setting(&s.dark_theme, crate::said::CHECK_INVALID_COLOUR_THEME)?;
        theme_setting(&s.piece_set, crate::said::CHECK_INVALID_PIECE_SET)?;
        let animation = Some(crate::said::CHECK_INVALID_PIECE_ANIMATION);
        one_of(&s.piece_animation, PIECE_ANIMATIONS, animation, "")?;
        let coordinates = Some(crate::said::CHECK_INVALID_COORDINATES_MODE);
        one_of(&s.coordinates, COORDINATE_MODES, coordinates, "")?;
        ensure(
            s.sound_volume.is_finite(),
            Some(crate::said::CHECK_INVALID_SOUND_VOLUME),
            "",
            String::new,
        )?;
        let promotion = Some(crate::said::CHECK_INVALID_PROMOTION_SETTING);
        let core = SentCoreSettings {
            engine_path: s.engine_path,
            second_engine_path: s.second_engine_path,
            engine_levels: s.engine_levels,
            review_auto: s.review_auto,
            review_on_battery: s.review_on_battery,
            receive_challenges: s.receive_challenges,
            online_chat: s.online_chat,
            correspondence_poll: s.correspondence_poll,
            cloud_eval: s.cloud_eval,
            voice_history: s.voice_history,
        };
        max_chars(
            &core.engine_path,
            4096,
            Some(crate::said::CHECK_INVALID_ENGINE_PATH),
            "",
        )?;
        one_of(&s.promotion, PROMOTION_MODES, promotion, "")?;
        let close = Some(crate::said::CHECK_INVALID_BACKGROUND_SETTING);
        one_of(&s.close_action, CLOSE_ACTIONS, close, "")?;
        Ok(Settings(SettingsFields {
            core: core_settings(core)?,
            frontend: FrontendPreferences {
                appearance: chosen(s.appearance)?,
                board_theme: s.board_theme,
                light_theme: s.light_theme,
                dark_theme: s.dark_theme,
                piece_set: s.piece_set,
                piece_animation: chosen(s.piece_animation)?,
                coordinates: chosen(s.coordinates)?,
                sound_enabled: s.sound_enabled,
                sound_volume: s.sound_volume.clamp(0.0, 1.0),
                sound_theme: chosen(s.sound_theme)?,
                premove: s.premove,
                promotion: chosen(s.promotion)?,
                show_legal_moves: s.show_legal_moves,
                notifications_enabled: s.notifications_enabled,
                notify_active: s.notify_active,
                notify_background: s.notify_background,
                notify_opponent_move: s.notify_opponent_move,
                notify_low_time: s.notify_low_time,
                notify_game_events: s.notify_game_events,
                notify_computer_move: s.notify_computer_move,
                notify_sound: s.notify_sound,
                voice_push_to_talk: s.voice_push_to_talk,
                voice_confirm_moves: s.voice_confirm_moves,
                update_auto_check: s.update_auto_check,
                update_auto_download: s.update_auto_download,
                update_install_on_quit: s.update_install_on_quit,
                notify_challenges: s.notify_challenges,
                zen_mode: s.zen_mode,
                blindfold: s.blindfold,
                show_opening_name: s.show_opening_name,
                swipe_navigation: s.swipe_navigation,
                swipe_indicator: s.swipe_indicator,
                puzzle_auto_next: s.puzzle_auto_next,
                confirm_correspondence: s.confirm_correspondence,
                figurine_notation: s.figurine_notation,
                open_at_login: s.open_at_login,
                close_action: chosen(s.close_action)?,
                show_tray_icon: s.show_tray_icon,
                update_show_notes: s.update_show_notes,
                highlight_moves: s.highlight_moves,
                premove_queue: s.premove_queue,
                reduce_motion: s.reduce_motion,
                confirm_every_move: s.confirm_every_move,
                speak_moves: chosen(s.speak_moves)?,
                speech_rate: chosen(s.speech_rate)?,
                speak_results: s.speak_results,
                notify_following: s.notify_following,
            },
        }))
    }
}

const GAME_SEARCH: crate::said::Said = crate::said::CHECK_INVALID_GAME_SEARCH;

impl TryFrom<Value> for GamePageQuery {
    type Error = Refusal;

    fn try_from(value: Value) -> Result<Self, Refusal> {
        let mut query: GamePageQueryFields = decode(value, |keys| match keys {
            ["account"] => Some(USERNAME),
            ["offset"] => Some(crate::said::CHECK_INVALID_GAME_OFFSET),
            ["limit"] => Some(crate::said::CHECK_INVALID_GAME_PAGE_SIZE),
            ["search"] => Some(GAME_SEARCH),
            _ => None,
        })?;
        if let Some(account) = &query.account {
            query.account = Some(game_account(account, "account")?);
        }
        if let Some(search) = query.search.take() {
            let search = search.trim();
            if search.chars().count() > 100 {
                return Err(GAME_SEARCH);
            }
            query.search = (!search.is_empty()).then(|| search.to_string());
        }
        within(
            query.offset,
            0,
            MAX_EXACT_JSON_INTEGER,
            Some(crate::said::CHECK_INVALID_GAME_OFFSET),
            "",
        )?;
        within(
            query.limit,
            1,
            100,
            Some(crate::said::CHECK_INVALID_GAME_PAGE_SIZE),
            "",
        )?;
        Ok(GamePageQuery(query))
    }
}

#[derive(Deserialize, schemars::JsonSchema)]
#[serde(expecting = "an object")]
struct SentInsightsQuery {
    account: String,
    speed: Option<String>,
    rated: Option<bool>,
    days: Option<u64>,
    variant: Option<String>,
}

impl TryFrom<Value> for InsightsQuery {
    type Error = Refusal;

    fn try_from(value: Value) -> Result<Self, Refusal> {
        let sent: SentInsightsQuery = decode(value, |keys| match keys {
            [] => Some(crate::said::CHECK_INVALID_INSIGHTS_FILTER),
            ["account"] => Some(USERNAME),
            ["days"] => Some(crate::said::CHECK_INVALID_PERIOD),
            _ => None,
        })?;
        let account = game_account(&sent.account, "account")?;
        let filters = insights_filters(sent.speed, sent.rated, sent.days, sent.variant)?;
        Ok(InsightsQuery(filters.of(&account)))
    }
}

#[derive(Deserialize, schemars::JsonSchema)]
#[serde(expecting = "an object")]
struct SentInsightsFilters {
    speed: Option<String>,
    rated: Option<bool>,
    days: Option<u64>,
    variant: Option<String>,
}

impl TryFrom<Value> for InsightsFilters {
    type Error = Refusal;

    fn try_from(value: Value) -> Result<Self, Refusal> {
        let sent: SentInsightsFilters = decode(value, |keys| match keys {
            [] => Some(crate::said::CHECK_INVALID_INSIGHTS_FILTER),
            ["days"] => Some(crate::said::CHECK_INVALID_PERIOD),
            _ => None,
        })?;
        insights_filters(sent.speed, sent.rated, sent.days, sent.variant).map(InsightsFilters)
    }
}

fn insights_filters(
    speed: Option<String>,
    rated: Option<bool>,
    days: Option<u64>,
    variant: Option<String>,
) -> Result<InsightsFiltersFields, Refusal> {
    let speed = match speed {
        Some(speed) => {
            one_of(&speed, SPEEDS, None, "speed")?;
            Some(chosen(speed)?)
        }
        None => None,
    };
    if let Some(days) = days {
        within(
            days,
            1,
            3650,
            Some(crate::said::CHECK_INVALID_PERIOD),
            "days",
        )?;
    }
    let variant = match variant {
        Some(key) => {
            one_of(
                &key,
                VARIANTS,
                Some(crate::said::CHECK_INVALID_VARIANT),
                "variant",
            )?;
            kchess_domain::variant::Variant::from_key(&key)
        }
        None => None,
    };
    Ok(InsightsFiltersFields {
        speed,
        rated,
        days,
        variant,
    })
}

parsed!(
    GameAccount,
    ChesscomUsername,
    FriendList,
    MessageText,
    NoteText,
    FideId,
    FideQuery,
    CoreSettings,
    SettingsFilePath,
    EnginePath,
    Settings,
    InsightsQuery,
    InsightsFilters,
    GamePageQuery
);

text!(
    GameAccount,
    ChesscomUsername,
    MessageText,
    NoteText,
    FideQuery,
    SettingsFilePath,
    EnginePath
);

list!(FriendList);

number!(FideId: u64);

value!(
    CoreSettings: CoreSettingsFields,
    Settings: SettingsFields,
    GamePageQuery: GamePageQueryFields,
    InsightsQuery: crate::types::InsightsQueryFields,
    InsightsFilters: InsightsFiltersFields
);
