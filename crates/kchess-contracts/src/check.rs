use serde::de::DeserializeOwned;
use serde::{Deserialize, Deserializer, Serialize};
use serde_json::Value;

use crate::error::CoreError;

use kchess_domain::misc::patterns;
use kchess_domain::variant::Variant;
use kchess_domain::{js, replay};

mod accounts;
mod ai;
mod broadcasts;
pub(crate) mod decoder;
mod engine;
mod gamedb;
mod library;
mod lookups;
mod notifications;
mod online;
mod puzzles;
mod reviews;
mod studies;
mod teams;
mod themes;
mod tournaments;

pub use accounts::*;
pub use ai::*;
pub use broadcasts::*;
pub use engine::{LichessEngineId, LichessEngineName};
pub use gamedb::*;
pub use library::*;
pub use lookups::*;
pub use notifications::*;
pub use online::*;
pub use puzzles::*;
pub use reviews::*;
pub use studies::*;
pub use teams::*;
pub use themes::ThemeFile;
pub use tournaments::*;

pub(crate) type Refusal = crate::said::Said;

pub(crate) const MAX_EXACT_JSON_INTEGER: u64 = 9_007_199_254_740_991;

pub fn check<T: DeserializeOwned>(value: Value) -> Result<T, Refusal> {
    decode(value, plain)
}

pub(crate) fn parse<'de, T, D>(sent: D) -> Result<T, D::Error>
where
    T: TryFrom<Value, Error = Refusal>,
    D: Deserializer<'de>,
{
    let value = kchess_domain::decode::as_sent(sent)?;
    T::try_from(value).map_err(crate::said::refused)
}

macro_rules! parsed {
    ($($ty:ty),* $(,)?) => {$(
        impl<'de> serde::Deserialize<'de> for $ty {
            fn deserialize<D: serde::Deserializer<'de>>(sent: D) -> Result<Self, D::Error> {
                $crate::check::parse(sent)
            }
        }
    )*};
}

macro_rules! shaped {
    ($($ty:ty),* $(,)?) => {$(
        impl serde::Serialize for $ty {
            fn serialize<S: serde::Serializer>(&self, written: S) -> Result<S::Ok, S::Error> {
                <$ty>::serialize(self, written)
            }
        }

        $crate::check::parsed!($ty);
    )*};
}

macro_rules! text {
    ($($name:ident),* $(,)?) => {$(
        impl $name {
            pub fn new(text: impl Into<String>) -> Result<$name, $crate::error::CoreError> {
                $name::try_from(serde_json::Value::String(text.into()))
                    .map_err($crate::error::CoreError::new)
            }

            pub fn as_str(&self) -> &str {
                &self.0
            }

            pub fn into_string(self) -> String {
                self.0
            }
        }

        impl std::ops::Deref for $name {
            type Target = str;

            fn deref(&self) -> &str {
                &self.0
            }
        }

        impl AsRef<str> for $name {
            fn as_ref(&self) -> &str {
                &self.0
            }
        }

        impl std::fmt::Display for $name {
            fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                f.write_str(&self.0)
            }
        }

        impl From<$name> for String {
            fn from(text: $name) -> String {
                text.0
            }
        }
    )*};
}

macro_rules! list {
    ($($name:ident),* $(,)?) => {$(
        impl $name {
            pub fn new<T: Into<String>>(
                items: impl IntoIterator<Item = T>,
            ) -> Result<$name, $crate::error::CoreError> {
                let items = items
                    .into_iter()
                    .map(|item| serde_json::Value::String(item.into()))
                    .collect();
                $name::try_from(serde_json::Value::Array(items))
                    .map_err($crate::error::CoreError::new)
            }

            pub fn as_slice(&self) -> &[String] {
                &self.0
            }

            pub fn into_vec(self) -> Vec<String> {
                self.0
            }
        }

        impl std::ops::Deref for $name {
            type Target = [String];

            fn deref(&self) -> &[String] {
                &self.0
            }
        }
    )*};
}

macro_rules! number {
    ($($name:ident: $ty:ty),* $(,)?) => {$(
        impl $name {
            pub fn new(number: $ty) -> Result<$name, $crate::error::CoreError> {
                $name::try_from(serde_json::json!(number)).map_err($crate::error::CoreError::new)
            }

            pub fn get(&self) -> $ty {
                self.0
            }
        }
    )*};
}

macro_rules! value {
    ($($name:ident: $ty:ty),* $(,)?) => {$(
        impl $name {
            pub fn new(value: $ty) -> Result<$name, $crate::error::CoreError> {
                let sent = serde_json::to_value(&value).map_err(|cause| {
                    $crate::error::CoreError::wrap($crate::said::CHECK_COULD_NOT_CHECK_THE_ARGUMENT, cause)
                })?;
                $name::try_from(sent).map_err($crate::error::CoreError::new)
            }

            pub fn get(&self) -> &$ty {
                &self.0
            }

            pub fn into_inner(self) -> $ty {
                self.0
            }
        }

        impl std::ops::Deref for $name {
            type Target = $ty;

            fn deref(&self) -> &$ty {
                &self.0
            }
        }
    )*};
}

pub(crate) use {list, number, parsed, shaped, text, value};

pub(crate) type Msg = Option<crate::said::Said>;

pub fn decode<T: DeserializeOwned>(
    value: Value,
    messages: fn(&[&str]) -> Msg,
) -> Result<T, Refusal> {
    decoder::decode(value).map_err(|error| refusal(&error, messages))
}

fn refusal(error: &decoder::Error, messages: fn(&[&str]) -> Msg) -> Refusal {
    match messages(&error.keys()) {
        Some(message) => message,
        None => match &error.refusal {
            Some(refusal) if error.path.is_empty() => refusal.clone(),
            Some(refusal) => crate::said::check_refused_at(error.path_text(), refusal),
            None => crate::said::Said::data(error.to_string()),
        },
    }
}

pub(crate) fn serde_refusal(path: &str, error: impl std::fmt::Display) -> Refusal {
    let text = format!("{path}: {error}");
    crate::said::Said::data(text)
}

pub(crate) fn plain(_: &[&str]) -> Msg {
    None
}

pub(crate) fn is_object(value: &Value) -> bool {
    value.is_object() || value.is_array()
}

fn reject(msg: Msg, path: &str, expected: &str) -> Refusal {
    match msg {
        Some(message) => message,
        None if path.is_empty() => crate::said::check_invalid_value(expected),
        None => crate::said::check_invalid_value_at(path, expected),
    }
}

pub(crate) fn ensure(
    ok: bool,
    msg: Msg,
    path: &str,
    expected: impl FnOnce() -> String,
) -> Result<(), Refusal> {
    if ok {
        Ok(())
    } else {
        Err(reject(msg, path, &expected()))
    }
}

pub(crate) fn max_chars(text: &str, max: usize, msg: Msg, path: &str) -> Result<(), Refusal> {
    ensure(js::utf16_len(text) <= max, msg, path, || {
        format!("at most {max} characters")
    })
}

pub(crate) fn min_chars(text: &str, min: usize, msg: Msg, path: &str) -> Result<(), Refusal> {
    ensure(js::utf16_len(text) >= min, msg, path, || match min {
        1 => "at least 1 character".into(),
        _ => format!("at least {min} characters"),
    })
}

pub(crate) fn max_items<T>(items: &[T], max: usize, msg: Msg, path: &str) -> Result<(), Refusal> {
    ensure(items.len() <= max, msg, path, || {
        format!("at most {max} items")
    })
}

pub(crate) fn within<N: PartialOrd + std::fmt::Display>(
    n: N,
    min: N,
    max: N,
    msg: Msg,
    path: &str,
) -> Result<(), Refusal> {
    let ok = n >= min && n <= max;
    ensure(ok, msg, path, || format!("a number from {min} to {max}"))
}

pub(crate) fn one_of(text: &str, options: &[&str], msg: Msg, path: &str) -> Result<(), Refusal> {
    ensure(options.contains(&text), msg, path, || {
        format!("one of {}", options.join(", "))
    })
}

pub(crate) fn matches(
    text: &str,
    test: fn(&str) -> bool,
    msg: Msg,
    path: &str,
    what: &str,
) -> Result<(), Refusal> {
    ensure(test(text), msg, path, || what.to_owned())
}

pub(crate) fn picked<T: DeserializeOwned>(
    value: Value,
    options: &[&str],
    msg: Msg,
) -> Result<T, Refusal> {
    let text: String = decode(value, plain).map_err(|error| msg.clone().unwrap_or(error))?;
    one_of(&text, options, msg, "")?;
    wire(text)
}

pub(crate) fn wire<T: DeserializeOwned>(text: String) -> Result<T, Refusal> {
    serde_json::from_value(Value::String(text))
        .map_err(|error| crate::said::Said::data(error.to_string()))
}

pub(crate) fn file_path(
    value: Value,
    extensions: &[&str],
    msg: crate::said::Said,
) -> Result<String, Refusal> {
    let path: String = decode(value, plain).map_err(|_| msg.clone())?;
    let lower = path.to_ascii_lowercase();
    ensure(
        std::path::Path::new(&path).is_absolute()
            && path.len() <= 4096
            && !path.contains('\0')
            && extensions
                .iter()
                .any(|extension| lower.ends_with(extension)),
        Some(msg),
        "",
        String::new,
    )?;
    Ok(path)
}

#[derive(Serialize, Debug, Clone, Copy, PartialEq, Eq, Hash, schemars::JsonSchema)]
#[serde(transparent)]
#[schemars(inline)]
pub struct Bounded<const MIN: u64, const MAX: u64>(u64);

impl<const MIN: u64, const MAX: u64> TryFrom<Value> for Bounded<MIN, MAX> {
    type Error = Refusal;

    fn try_from(value: Value) -> Result<Self, Refusal> {
        let n: u64 = decode(value, plain)?;
        within(n, MIN, MAX, None, "")?;
        Ok(Bounded(n))
    }
}

impl<const MIN: u64, const MAX: u64> Bounded<MIN, MAX> {
    pub fn new(number: u64) -> Result<Self, CoreError> {
        Self::try_from(Value::from(number)).map_err(CoreError::new)
    }

    pub fn get(&self) -> u64 {
        self.0
    }
}

impl<'de, const MIN: u64, const MAX: u64> Deserialize<'de> for Bounded<MIN, MAX> {
    fn deserialize<D: Deserializer<'de>>(sent: D) -> Result<Self, D::Error> {
        parse(sent)
    }
}

pub type AnalysisClient = Bounded<1, MAX_EXACT_JSON_INTEGER>;

pub type Rating = Bounded<400, 3000>;

pub(crate) fn fen(text: &str, length: Msg, msg: Msg, path: &str) -> Result<(), Refusal> {
    max_chars(text, 100, length, path)?;
    matches(text, patterns::fen, msg, path, "a FEN position")
}

pub(crate) fn engine_position(text: &str) -> Result<(), Refusal> {
    if kchess_domain::position::fen_problem(text)
        == Some(kchess_domain::position::FenProblem::TooManyPieces)
    {
        return Err(crate::said::CHECK_EACH_SIDE_CAN_HAVE_AT_MOST_16_PIECES);
    }
    Ok(())
}

pub(crate) fn other_variant(variant: Option<Variant>) -> Option<Variant> {
    variant.filter(|variant| !variant.standard_rules())
}

pub(crate) fn analysis_position(text: &str, variant: Option<Variant>) -> Result<(), Refusal> {
    if let Some(variant) = other_variant(variant) {
        max_chars(text, 120, None, "fen")?;
        return match replay::replay_setup::<&str>(variant, text, &[]) {
            Some(_) => Ok(()),
            None => Err(crate::said::CHECK_INVALID_POSITION),
        };
    }
    fen(text, None, Some(crate::said::CHECK_INVALID_POSITION), "fen")?;
    engine_position(text)?;
    if replay::fen_after(text, &[] as &[&str], 0).is_none() {
        return Err(crate::said::CHECK_INVALID_ANALYSIS_POSITION_OR_MOVE_HISTORY);
    }
    Ok(())
}

#[derive(Serialize, Debug, Clone, PartialEq, Eq, Hash, schemars::JsonSchema)]
#[serde(transparent)]
pub struct Fen(String);

impl TryFrom<Value> for Fen {
    type Error = Refusal;

    fn try_from(value: Value) -> Result<Self, Refusal> {
        decode(value, |_| Some(crate::said::CHECK_INVALID_POSITION)).map(Fen)
    }
}

#[derive(Serialize, Debug, Clone, PartialEq, Eq, Hash, schemars::JsonSchema)]
#[serde(transparent)]
pub struct Position(String);

impl TryFrom<Value> for Position {
    type Error = Refusal;

    fn try_from(value: Value) -> Result<Self, Refusal> {
        let Fen(text) = Fen::try_from(value)?;
        analysis_position(&text, None)?;
        Ok(Position(text))
    }
}

const USERNAME: crate::said::Said = crate::said::CHECK_ENTER_A_VALID_LICHESS_USERNAME;

#[derive(Serialize, Debug, Clone, PartialEq, Eq, Hash, schemars::JsonSchema)]
#[serde(transparent)]
pub struct Username(String);

impl TryFrom<Value> for Username {
    type Error = Refusal;

    fn try_from(value: Value) -> Result<Self, Refusal> {
        let text: String = decode(value, |_| Some(USERNAME))?;
        username(&text).map(Username)
    }
}

pub(crate) fn username(text: &str) -> Result<String, Refusal> {
    let trimmed = js::trim(text);
    matches(trimmed, patterns::username, Some(USERNAME), "", "")?;
    Ok(trimmed.to_owned())
}

pub(crate) fn usernames(value: Value) -> Result<Vec<String>, Refusal> {
    let names: Vec<String> = decode(value, |keys| match keys {
        [] => Some(crate::said::CHECK_INVALID_USERS),
        _ => Some(USERNAME),
    })?;
    names.iter().map(|name| username(name)).collect()
}

#[derive(Serialize, Debug, Clone, PartialEq, Eq, Hash, Default, schemars::JsonSchema)]
#[serde(transparent)]
pub struct OptionalAccount(String);

impl TryFrom<Value> for OptionalAccount {
    type Error = Refusal;

    fn try_from(value: Value) -> Result<Self, Refusal> {
        let text: String = decode(value, |_| Some(crate::said::CHECK_INVALID_ACCOUNT))?;
        if text.is_empty() {
            return Ok(OptionalAccount(text));
        }
        Username::try_from(Value::String(text)).map(|Username(name)| OptionalAccount(name))
    }
}

#[derive(Serialize, Debug, Clone, PartialEq, Eq, Hash, schemars::JsonSchema)]
#[serde(transparent)]
pub struct LichessId(String);

impl TryFrom<Value> for LichessId {
    type Error = Refusal;

    fn try_from(value: Value) -> Result<Self, Refusal> {
        const INVALID: crate::said::Said = crate::said::CHECK_INVALID_ID;
        let text: String = decode(value, |_| Some(INVALID))?;
        matches(&text, patterns::lichess_id, Some(INVALID), "", "")?;
        Ok(LichessId(text))
    }
}

pub const LICHESS_PICTURE_HOSTS: [&str; 3] =
    ["image.lichess.org", "image.lichess1.org", "lichess.org"];

pub fn is_lichess_picture(url: &str) -> bool {
    url.strip_prefix("https://")
        .and_then(|rest| rest.split(['/', '?', '#']).next())
        .is_some_and(|host| LICHESS_PICTURE_HOSTS.contains(&host))
}

#[derive(Serialize, Debug, Clone, PartialEq, Eq, Hash, schemars::JsonSchema)]
#[serde(transparent)]
pub struct LichessPictureUrl(String);

impl TryFrom<Value> for LichessPictureUrl {
    type Error = Refusal;

    fn try_from(value: Value) -> Result<Self, Refusal> {
        const INVALID: crate::said::Said = crate::said::CHECK_NOT_A_PICTURE_ON_LICHESS;
        let text: String = decode(value, |_| Some(INVALID))?;
        max_chars(&text, 2000, Some(INVALID), "")?;
        ensure(is_lichess_picture(&text), Some(INVALID), "", || {
            "an https address on Lichess".into()
        })?;
        Ok(LichessPictureUrl(text))
    }
}

pub(crate) fn uci(text: &str) -> Result<(), Refusal> {
    matches(
        text,
        patterns::uci_move,
        Some(crate::said::CHECK_INVALID_MOVE),
        "",
        "",
    )
}

#[derive(Serialize, Debug, Clone, PartialEq, Eq, Hash, schemars::JsonSchema)]
#[serde(transparent)]
pub struct Uci(String);

impl TryFrom<Value> for Uci {
    type Error = Refusal;

    fn try_from(value: Value) -> Result<Self, Refusal> {
        let text: String = decode(value, |_| Some(crate::said::CHECK_INVALID_MOVE))?;
        uci(&text)?;
        Ok(Uci(text))
    }
}

const GAME_ID: crate::said::Said = crate::said::CHECK_INVALID_GAME_ID;

#[derive(Serialize, Debug, Clone, PartialEq, Eq, Hash, schemars::JsonSchema)]
#[serde(transparent)]
pub struct GameId(String);

impl TryFrom<Value> for GameId {
    type Error = Refusal;

    fn try_from(value: Value) -> Result<Self, Refusal> {
        let text: String = decode(value, |_| Some(GAME_ID))?;
        matches(&text, patterns::game_id, Some(GAME_ID), "", "")?;
        Ok(GameId(text))
    }
}

#[derive(Serialize, Debug, Clone, PartialEq, Eq, Hash, schemars::JsonSchema)]
#[serde(transparent)]
pub struct PgnText(String);

impl TryFrom<Value> for PgnText {
    type Error = Refusal;

    fn try_from(value: Value) -> Result<Self, Refusal> {
        pgn_text_of_at_most(value, 500_000).map(PgnText)
    }
}

pub(crate) fn pgn_text_of_at_most(value: Value, max: usize) -> Result<String, Refusal> {
    let text: String = decode(value, plain)?;
    min_chars(&text, 1, None, "")?;
    max_chars(&text, max, None, "")?;
    ensure(!text.trim().is_empty(), None, "", || "some text".into())?;
    Ok(text)
}

#[derive(Serialize, Debug, Clone, PartialEq, Eq, Hash, schemars::JsonSchema)]
#[serde(transparent)]
pub struct ReviewKey(String);

impl TryFrom<Value> for ReviewKey {
    type Error = Refusal;

    fn try_from(value: Value) -> Result<Self, Refusal> {
        const INVALID: crate::said::Said = crate::said::CHECK_INVALID_REVIEW;
        let key: String = decode(value, |_| Some(INVALID))?;
        matches(&key, patterns::review_key, Some(INVALID), "", "")?;
        Ok(ReviewKey(key))
    }
}

#[derive(Serialize, Debug, Clone, PartialEq, Eq, Hash, schemars::JsonSchema)]
#[serde(transparent)]
pub struct LibraryId(String);

impl TryFrom<Value> for LibraryId {
    type Error = Refusal;

    fn try_from(value: Value) -> Result<Self, Refusal> {
        let id: String = decode(value, plain)?;
        min_chars(&id, 1, None, "")?;
        max_chars(&id, 80, None, "")?;
        Ok(LibraryId(id))
    }
}

#[cfg(test)]
fn checked<T: DeserializeOwned + Serialize>(value: Value) -> Result<Value, Refusal> {
    check::<T>(value).map(|kept| serde_json::to_value(kept).expect("writes"))
}

parsed!(
    Fen,
    Position,
    Username,
    OptionalAccount,
    LichessId,
    LichessPictureUrl,
    Uci,
    GameId,
    PgnText,
    ReviewKey,
    LibraryId
);

text!(
    Fen,
    Position,
    Username,
    OptionalAccount,
    LichessId,
    LichessPictureUrl,
    Uci,
    GameId,
    PgnText,
    ReviewKey,
    LibraryId
);

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn a_move_and_a_game_id_are_kept_as_sent() {
        assert_eq!(checked::<Uci>(json!("e7e8q")), Ok(json!("e7e8q")));
        assert_eq!(
            checked::<Uci>(json!("e9")),
            Err(crate::said::CHECK_INVALID_MOVE)
        );
        assert_eq!(checked::<GameId>(json!("abcd1234")), Ok(json!("abcd1234")));
        assert_eq!(checked::<GameId>(json!("cc-l42")), Ok(json!("cc-l42")));
        assert_eq!(checked::<GameId>(json!("ab")), Err(GAME_ID));
    }

    #[test]
    fn a_position_is_checked_by_its_variant_s_rules() {
        let zh = "rnb1kbnr/ppp1pppp/8/3q4/8/8/PPPP1PPP/RNBQKBNR[Pp] w KQkq - 0 3";
        assert_eq!(analysis_position(zh, Some(Variant::Crazyhouse)), Ok(()));
        assert_eq!(
            analysis_position(zh, None),
            Err(crate::said::CHECK_INVALID_POSITION)
        );
        assert_eq!(
            check::<Position>(json!(1)),
            Err(crate::said::CHECK_INVALID_POSITION)
        );
    }
}
