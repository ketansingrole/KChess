use serde::{Deserialize, Serialize};

use kchess_domain::misc::constants::{
    ARENA_CLOCK_MINUTES, ARENA_DURATIONS, ARENA_INCREMENTS, ARENA_WAIT_MINUTES,
    CORRESPONDENCE_DAYS, TV_CHANNELS,
};
use kchess_domain::misc::patterns;
use kchess_domain::variant::{VARIANTS, Variant};

use super::*;
use crate::types::{
    BulkClock, BulkPair, BulkRule, CHALLENGE_COLORS, ChallengeColor, NewArena, NewArenaFields,
    NewBulkPairing, NewBulkPairingFields, OnlineOptions, WatchTarget, WatchTargetFields,
};

fn text_or(value: Value, msg: crate::said::Said) -> Result<String, Refusal> {
    decode::<String>(value, plain).map_err(|_| msg)
}

fn one_of_numbers(n: f64, options: &[f64], msg: Msg, path: &str) -> Result<(), Refusal> {
    ensure(options.contains(&n), msg, path, || {
        let listed: Vec<String> = options.iter().map(f64::to_string).collect();
        format!("one of {}", listed.join(", "))
    })
}

macro_rules! text_newtype {
    ($(#[$meta:meta])* $name:ident) => {
        $(#[$meta])*
        #[derive(Serialize, Debug, Clone, PartialEq, Eq, Hash, schemars::JsonSchema)]
        #[serde(transparent)]
        pub struct $name(String);
    };
}

text_newtype!(FullFen);
text_newtype!(TournamentId);
text_newtype!(
    #[derive(Default)]
    TournamentPassword
);
text_newtype!(ChatText);
text_newtype!(BroadcastQuery);
text_newtype!(VoiceAudio);
text_newtype!(SpokenWords);

impl TryFrom<Value> for FullFen {
    type Error = Refusal;

    fn try_from(value: Value) -> Result<Self, Refusal> {
        const INVALID: crate::said::Said = crate::said::CHECK_INVALID_POSITION;
        let text = text_or(value, INVALID)?;
        fen(&text, Some(INVALID), Some(INVALID), "")?;
        Ok(FullFen(text))
    }
}

impl TryFrom<Value> for TournamentId {
    type Error = Refusal;

    fn try_from(value: Value) -> Result<Self, Refusal> {
        const INVALID: crate::said::Said = crate::said::CHECK_INVALID_TOURNAMENT;
        let text = text_or(value, INVALID)?;
        matches(&text, patterns::lichess_id, Some(INVALID), "", "")?;
        Ok(TournamentId(text))
    }
}

impl TryFrom<Value> for TournamentPassword {
    type Error = Refusal;

    fn try_from(value: Value) -> Result<Self, Refusal> {
        const INVALID: crate::said::Said = crate::said::CHECK_INVALID_PASSWORD;
        let text = text_or(value, INVALID)?;
        max_chars(&text, 100, Some(INVALID), "")?;
        Ok(TournamentPassword(text))
    }
}

impl TryFrom<Value> for ChatText {
    type Error = Refusal;

    fn try_from(value: Value) -> Result<Self, Refusal> {
        let text = text_or(value, crate::said::CHECK_INVALID_MESSAGE)?;
        let text = js::trim(&text);
        min_chars(text, 1, Some(crate::said::CHECK_TYPE_A_MESSAGE_FIRST), "")?;
        let too_long = Some(crate::said::CHECK_CHAT_MESSAGES_ARE_LIMITED_TO_140_CHARACTERS);
        max_chars(text, 140, too_long, "")?;
        Ok(ChatText(text.to_owned()))
    }
}

impl TryFrom<Value> for BroadcastQuery {
    type Error = Refusal;

    fn try_from(value: Value) -> Result<Self, Refusal> {
        let text: String = decode(value, plain)?;
        let text = js::trim(&text);
        max_chars(text, 100, None, "")?;
        Ok(BroadcastQuery(text.to_owned()))
    }
}

impl TryFrom<Value> for SpokenWords {
    type Error = Refusal;

    fn try_from(value: Value) -> Result<Self, Refusal> {
        const INVALID: crate::said::Said = crate::said::CHECK_INVALID_VOICE_SETTING;
        let words = text_or(value, INVALID)?;
        max_chars(&words, 200, Some(INVALID), "")?;
        ensure(
            words.starts_with(char::is_alphanumeric),
            Some(INVALID),
            "",
            || "words that start with a letter or digit".into(),
        )?;
        Ok(SpokenWords(words))
    }
}

impl TryFrom<Value> for VoiceAudio {
    type Error = Refusal;

    fn try_from(value: Value) -> Result<Self, Refusal> {
        const INVALID: crate::said::Said = crate::said::CHECK_INVALID_AUDIO;
        const HELPER_FRAME_BYTES: usize = 1 << 20;
        let audio = text_or(value, INVALID)?;
        let base64 = |b: u8| b.is_ascii_alphanumeric() || matches!(b, b'+' | b'/' | b'=');
        ensure(
            audio.len().is_multiple_of(4)
                && audio.len() <= HELPER_FRAME_BYTES / 3 * 4
                && audio.bytes().all(base64),
            Some(INVALID),
            "",
            || "base64 audio".into(),
        )?;
        Ok(VoiceAudio(audio))
    }
}

#[derive(Serialize, Debug, Clone, PartialEq, Eq, schemars::JsonSchema)]
#[serde(transparent)]
pub struct PresenceUsers(Vec<String>);

impl TryFrom<Value> for PresenceUsers {
    type Error = Refusal;

    fn try_from(value: Value) -> Result<Self, Refusal> {
        const INVALID: crate::said::Said = crate::said::CHECK_INVALID_USERS;
        let names: Vec<String> = decode(value, |keys| match keys {
            [] => Some(INVALID),
            _ => Some(USERNAME),
        })?;
        let names = names
            .iter()
            .map(|name| username(name))
            .collect::<Result<Vec<_>, _>>()?;
        max_items(&names, 50, Some(INVALID), "")?;
        Ok(PresenceUsers(names))
    }
}

#[derive(Serialize, Debug, Clone, PartialEq, Eq, schemars::JsonSchema)]
#[serde(transparent)]
pub struct StreamUsers(Vec<String>);

impl TryFrom<Value> for StreamUsers {
    type Error = Refusal;

    fn try_from(value: Value) -> Result<Self, Refusal> {
        const INVALID: crate::said::Said = crate::said::CHECK_INVALID_USERS;
        let names: Vec<String> = decode(value, |keys| match keys {
            [] => Some(INVALID),
            _ => Some(USERNAME),
        })?;
        let names = names
            .iter()
            .map(|name| username(name))
            .collect::<Result<Vec<_>, _>>()?;
        within(names.len(), 1, 300, Some(INVALID), "")?;
        Ok(StreamUsers(names))
    }
}

#[derive(Serialize, Debug, Clone, PartialEq, Eq, schemars::JsonSchema)]
#[serde(transparent)]
pub struct TvChannelKey(String);

impl TryFrom<Value> for TvChannelKey {
    type Error = Refusal;

    fn try_from(value: Value) -> Result<Self, Refusal> {
        const INVALID: crate::said::Said = crate::said::CHECK_INVALID_TV_CHANNEL;
        let key = text_or(value, INVALID)?;
        let channels: Vec<&str> = TV_CHANNELS.iter().map(|(key, _)| *key).collect();
        one_of(&key, &channels, Some(INVALID), "")?;
        Ok(TvChannelKey(key))
    }
}

#[derive(Serialize, Debug, Clone, PartialEq, Eq, schemars::JsonSchema)]
#[serde(transparent)]
pub struct VoiceGrammar(Vec<String>);

impl TryFrom<Value> for VoiceGrammar {
    type Error = Refusal;

    fn try_from(value: Value) -> Result<Self, Refusal> {
        const INVALID: crate::said::Said = crate::said::CHECK_INVALID_VOICE_GRAMMAR;
        let phrases: Vec<String> = decode(value, plain).map_err(|_| INVALID.clone())?;
        within(phrases.len(), 1, 4096, Some(INVALID), "")?;
        for phrase in &phrases {
            max_chars(phrase, 200, Some(INVALID), "")?;
        }
        Ok(VoiceGrammar(phrases))
    }
}

#[derive(Serialize, Debug, Clone, Copy, PartialEq, schemars::JsonSchema)]
#[serde(transparent)]
pub struct SampleRate(f64);

impl TryFrom<Value> for SampleRate {
    type Error = Refusal;

    fn try_from(value: Value) -> Result<Self, Refusal> {
        const INVALID: crate::said::Said = crate::said::CHECK_INVALID_SAMPLE_RATE;
        let rate: f64 = decode(value, plain).map_err(|_| INVALID.clone())?;
        ensure(rate.is_finite(), Some(INVALID), "", || {
            "a finite number".into()
        })?;
        within(rate, 8_000.0, 192_000.0, Some(INVALID), "")?;
        Ok(SampleRate(rate))
    }
}

pub type WatchSession = Bounded<1, 4_294_967_295>;

pub type StandingPage = Bounded<1, 200>;

impl TryFrom<Value> for WatchTarget {
    type Error = Refusal;

    fn try_from(value: Value) -> Result<Self, Refusal> {
        let mut channels: Vec<&str> = TV_CHANNELS.iter().map(|(key, _)| *key).collect();
        channels.push(crate::types::FEATURED_CHANNEL);
        watch_target(value, &channels)
    }
}

pub fn watch_target(value: Value, channels: &[&str]) -> Result<WatchTarget, Refusal> {
    let invalid = || crate::said::CHECK_INVALID_GAME_TO_WATCH;
    if !is_object(&value) {
        return Err(invalid());
    }
    if let Some(channel) = value.get("channel").and_then(Value::as_str)
        && channels.contains(&channel)
    {
        return Ok(WatchTarget(WatchTargetFields::Channel(channel.to_owned())));
    }
    match value.get("gameId").and_then(Value::as_str) {
        Some(id) => {
            matches(
                id,
                patterns::game_id,
                Some(crate::said::CHECK_INVALID_GAME_ID),
                "",
                "",
            )?;
            Ok(WatchTarget(WatchTargetFields::Game(id.to_owned())))
        }
        None => Err(invalid()),
    }
}

#[derive(Deserialize, schemars::JsonSchema)]
#[serde(expecting = "an object")]
#[serde(rename_all = "camelCase")]
struct SentOnlineOptions {
    minutes: u64,
    increment: u64,
    color: String,
    rated: bool,
    days: Option<u64>,
    variant: Option<String>,
    fen: Option<String>,
    account: Option<String>,
    target: Option<String>,
    ai_level: Option<u64>,
}

impl TryFrom<Value> for OnlineGameOptions {
    type Error = Refusal;

    fn try_from(value: Value) -> Result<Self, Refusal> {
        let sent: SentOnlineOptions = decode(value, |keys| match keys {
            [] => Some(crate::said::CHECK_INVALID_GAME_OPTIONS),
            ["minutes"] => Some(crate::said::CHECK_INVALID_TIME_CONTROL),
            ["increment"] => Some(crate::said::CHECK_INVALID_INCREMENT),
            ["color"] => Some(crate::said::CHECK_INVALID_COLOUR),
            ["rated"] => Some(crate::said::CHECK_INVALID_RATED_OPTION),
            ["days"] => Some(crate::said::CHECK_INVALID_DAYS_PER_MOVE),
            ["variant"] => Some(crate::said::CHECK_INVALID_VARIANT),
            ["fen"] => Some(crate::said::CHECK_INVALID_POSITION),
            ["account"] => Some(USERNAME),
            ["target"] => Some(crate::said::CHECK_INVALID_OPPONENT),
            ["aiLevel"] => Some(crate::said::CHECK_INVALID_COMPUTER_LEVEL),
            _ => None,
        })?;
        within(
            sent.minutes,
            1,
            180,
            Some(crate::said::CHECK_INVALID_TIME_CONTROL),
            "",
        )?;
        within(
            sent.increment,
            0,
            180,
            Some(crate::said::CHECK_INVALID_INCREMENT),
            "",
        )?;
        let color = Some(crate::said::CHECK_INVALID_COLOUR);
        one_of(&sent.color, CHALLENGE_COLORS, color.clone(), "")?;
        let color: ChallengeColor = picked(Value::String(sent.color), CHALLENGE_COLORS, color)?;
        if let Some(days) = sent.days {
            let msg = Some(crate::said::CHECK_INVALID_DAYS_PER_MOVE);
            one_of_numbers(days as f64, &CORRESPONDENCE_DAYS, msg, "")?;
        }
        let variant = match &sent.variant {
            Some(key) => {
                one_of(key, VARIANTS, Some(crate::said::CHECK_INVALID_VARIANT), "")?;
                Variant::from_key(key)
            }
            None => None,
        };
        if let Some(position) = &sent.fen {
            fen(
                position,
                None,
                Some(crate::said::CHECK_INVALID_POSITION),
                "fen",
            )?;
        }
        let account = sent.account.as_deref().map(username).transpose()?;
        let target = match &sent.target {
            Some(target) => {
                let target = js::trim(target);
                let valid = target.is_empty() || patterns::username(target);
                ensure(valid, Some(USERNAME), "", String::new)?;
                (!target.is_empty()).then(|| target.to_owned())
            }
            None => None,
        };
        if let Some(level) = sent.ai_level {
            within(
                level,
                1,
                8,
                Some(crate::said::CHECK_INVALID_COMPUTER_LEVEL),
                "",
            )?;
            ensure(
                target.is_none(),
                Some(crate::said::CHECK_INVALID_OPPONENT),
                "",
                String::new,
            )?;
        }
        let small =
            |n: u64| u32::try_from(n).map_err(|error| crate::said::Said::data(error.to_string()));
        Ok(OnlineGameOptions(OnlineOptions {
            minutes: small(sent.minutes)?,
            increment: small(sent.increment)?,
            days: sent.days.map(small).transpose()?,
            variant,
            fen: sent.fen,
            color,
            rated: sent.rated,
            target,
            account,
            ai_level: sent.ai_level.map(|level| level as u8),
        }))
    }
}

#[derive(Serialize, Debug, Clone, PartialEq, schemars::JsonSchema)]
#[serde(transparent)]
pub struct OnlineGameOptions(OnlineOptions);

impl OnlineGameOptions {
    pub fn new(options: OnlineOptions) -> Result<OnlineGameOptions, CoreError> {
        let sent = serde_json::to_value(options)
            .map_err(|cause| CoreError::wrap(crate::said::COULD_NOT_CHECK_THE_GAME, cause))?;
        OnlineGameOptions::try_from(sent).map_err(CoreError::new)
    }

    pub fn options(&self) -> &OnlineOptions {
        &self.0
    }

    pub fn into_options(self) -> OnlineOptions {
        self.0
    }
}

#[derive(Deserialize, schemars::JsonSchema)]
#[serde(expecting = "an object")]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct SentArena {
    name: Option<String>,
    clock_time: f64,
    clock_increment: f64,
    minutes: f64,
    wait_minutes: Option<f64>,
    start_date: Option<f64>,
    variant: String,
    rated: bool,
    password: Option<String>,
    description: Option<String>,
}

impl TryFrom<Value> for NewArena {
    type Error = Refusal;

    fn try_from(value: Value) -> Result<Self, Refusal> {
        let sent: SentArena = decode(value, |keys| match keys {
            ["clockTime"] => Some(crate::said::CHECK_INVALID_CLOCK),
            ["clockIncrement"] => Some(crate::said::CHECK_INVALID_INCREMENT),
            ["minutes"] => Some(crate::said::CHECK_INVALID_DURATION),
            ["waitMinutes"] => Some(crate::said::CHECK_INVALID_START),
            ["variant"] => Some(crate::said::CHECK_INVALID_VARIANT),
            _ => None,
        })?;
        let name = match &sent.name {
            Some(name) => {
                let name = js::trim(name);
                let too_long = Some(crate::said::CHECK_ARENA_NAMES_ARE_LIMITED_TO_30_CHARACTERS);
                max_chars(name, 30, too_long, "name")?;
                let punctuation =
                    Some(crate::said::CHECK_USE_LETTERS_NUMBERS_AND_SIMPLE_PUNCTUATION);
                matches(name, patterns::arena_name, punctuation, "name", "")?;
                Some(name.to_owned())
            }
            None => None,
        };
        let clock = Some(crate::said::CHECK_INVALID_CLOCK);
        one_of_numbers(sent.clock_time, ARENA_CLOCK_MINUTES, clock, "clockTime")?;
        let increment = Some(crate::said::CHECK_INVALID_INCREMENT);
        one_of_numbers(
            sent.clock_increment,
            ARENA_INCREMENTS,
            increment,
            "clockIncrement",
        )?;
        let duration = Some(crate::said::CHECK_INVALID_DURATION);
        one_of_numbers(sent.minutes, ARENA_DURATIONS, duration, "minutes")?;
        if let Some(wait) = sent.wait_minutes {
            let start = Some(crate::said::CHECK_INVALID_START);
            one_of_numbers(wait, ARENA_WAIT_MINUTES, start, "waitMinutes")?;
        }
        if let Some(start) = sent.start_date {
            let ok = start.is_finite() && start.fract() == 0.0 && start >= 0.0;
            ensure(ok, None, "startDate", || "a time in milliseconds".into())?;
        }
        one_of(
            &sent.variant,
            VARIANTS,
            Some(crate::said::CHECK_INVALID_VARIANT),
            "variant",
        )?;
        let variant = Variant::from_key(&sent.variant).ok_or(crate::said::CHECK_INVALID_VARIANT)?;
        if let Some(password) = &sent.password {
            max_chars(password, 60, None, "password")?;
        }
        if let Some(description) = &sent.description {
            max_chars(description, 2000, None, "description")?;
        }
        Ok(NewArena(NewArenaFields {
            name,
            clock_time: sent.clock_time,
            clock_increment: sent.clock_increment,
            minutes: sent.minutes,
            wait_minutes: sent.wait_minutes,
            start_date: sent.start_date.map(|start| start as i64),
            variant,
            rated: sent.rated,
            password: sent.password,
            description: sent.description,
        }))
    }
}

#[derive(Deserialize, schemars::JsonSchema)]
#[serde(expecting = "an object")]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct SentBulkPairing {
    pairs: Vec<BulkPair>,
    clock: Option<BulkClock>,
    days: Option<u32>,
    rated: bool,
    variant: String,
    fen: Option<String>,
    pair_at: Option<i64>,
    start_clocks_at: Option<i64>,
    message: Option<String>,
    #[serde(default)]
    rules: Vec<BulkRule>,
}

impl TryFrom<Value> for NewBulkPairing {
    type Error = Refusal;

    fn try_from(value: Value) -> Result<Self, Refusal> {
        let sent: SentBulkPairing = decode(value, |keys| match keys {
            ["pairs", ..] => Some(crate::said::CHECK_INVALID_PAIRINGS),
            ["clock", ..] => Some(crate::said::CHECK_INVALID_CLOCK),
            ["days"] => Some(crate::said::CHECK_INVALID_DAYS),
            ["variant"] => Some(crate::said::CHECK_INVALID_VARIANT),
            ["rules", ..] => Some(crate::said::CHECK_INVALID_RULE),
            _ => None,
        })?;
        ensure(
            (1..=500).contains(&sent.pairs.len()),
            Some(crate::said::CHECK_PAIR_1_TO_500_GAMES),
            "pairs",
            || "1 to 500 pairs".into(),
        )?;
        let correspondence = sent.days.is_some();
        let mut players = Vec::new();
        let mut pairs = Vec::new();
        for pair in &sent.pairs {
            let white = username(&pair.white)?;
            let black = username(&pair.black)?;
            ensure(
                !white.eq_ignore_ascii_case(&black),
                Some(crate::said::CHECK_A_PLAYER_CANT_PLAY_THEMSELVES),
                "pairs",
                || "two players".into(),
            )?;
            for name in [&white, &black] {
                let twice = players
                    .iter()
                    .any(|known: &String| known.eq_ignore_ascii_case(name));
                ensure(
                    !twice || correspondence,
                    Some(crate::said::CHECK_EACH_PLAYER_PLAYS_ONE_GAME),
                    "pairs",
                    || "each player once".into(),
                )?;
                players.push(name.clone());
            }
            pairs.push(BulkPair { white, black });
        }
        match (sent.clock, sent.days) {
            (Some(clock), None) => ensure(
                clock.limit <= 10_800 && clock.increment <= 60 && clock.limit + clock.increment > 0,
                Some(crate::said::CHECK_INVALID_CLOCK),
                "clock",
                || "a clock".into(),
            )?,
            (None, Some(days)) => one_of_numbers(
                f64::from(days),
                &CORRESPONDENCE_DAYS,
                Some(crate::said::CHECK_INVALID_DAYS),
                "days",
            )?,
            _ => return Err(crate::said::CHECK_CHOOSE_A_CLOCK_OR_DAYS_PER_MOVE),
        }
        one_of(
            &sent.variant,
            VARIANTS,
            Some(crate::said::CHECK_INVALID_VARIANT),
            "variant",
        )?;
        let variant = Variant::from_key(&sent.variant).ok_or(crate::said::CHECK_INVALID_VARIANT)?;
        if let Some(fen) = &sent.fen {
            Fen::try_from(Value::String(fen.clone()))?;
        }
        for time in [sent.pair_at, sent.start_clocks_at].into_iter().flatten() {
            ensure(time >= 0, None, "pairAt", || {
                "a time in milliseconds".into()
            })?;
        }
        if let Some(message) = &sent.message {
            max_chars(message, 400, None, "message")?;
            ensure(
                message.contains("{game}") || message == "{noMessage}",
                Some(crate::said::CHECK_THE_MESSAGE_NEEDS_GAME_WHERE_THE_GAMES_LINK),
                "message",
                || "{game}".into(),
            )?;
        }
        let mut rules = sent.rules;
        rules.dedup();
        Ok(NewBulkPairing(NewBulkPairingFields {
            pairs,
            clock: sent.clock,
            days: sent.days,
            rated: sent.rated,
            variant,
            fen: sent.fen,
            pair_at: sent.pair_at,
            start_clocks_at: sent.start_clocks_at,
            message: sent.message,
            rules,
        }))
    }
}

parsed!(
    FullFen,
    TournamentId,
    TournamentPassword,
    ChatText,
    BroadcastQuery,
    VoiceAudio,
    SpokenWords,
    PresenceUsers,
    StreamUsers,
    TvChannelKey,
    VoiceGrammar,
    SampleRate,
    WatchTarget,
    OnlineGameOptions,
    NewArena,
    NewBulkPairing
);

text!(TvChannelKey);

list!(PresenceUsers, StreamUsers, VoiceGrammar);

text!(
    FullFen,
    TournamentId,
    TournamentPassword,
    ChatText,
    BroadcastQuery,
    VoiceAudio,
    SpokenWords
);

number!(SampleRate: f64);

value!(
    NewArena: NewArenaFields,
    NewBulkPairing: NewBulkPairingFields,
    WatchTarget: WatchTargetFields
);
