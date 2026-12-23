use std::borrow::Cow;
use std::collections::BTreeMap;
use std::fmt;
use std::sync::OnceLock;

use fluent_bundle::concurrent::FluentBundle;
use fluent_bundle::{FluentArgs, FluentResource, FluentValue};
use serde::{Deserialize, Serialize};

mod words;

thread_local! {
    static REFUSED: std::cell::RefCell<Option<Said>> = const { std::cell::RefCell::new(None) };
}

pub fn refused<E: serde::de::Error>(refusal: Said) -> E {
    REFUSED.with(|refused| *refused.borrow_mut() = Some(refusal.clone()));
    E::custom(refusal)
}

pub fn take_refused(message: &str) -> Option<Said> {
    REFUSED
        .with(|refused| refused.borrow_mut().take())
        .filter(|refusal| refusal.english() == message)
}

pub use words::*;

pub const ENGLISH: &str = include_str!("said/en-GB.ftl");
pub const GERMAN: &str = include_str!("said/de.ftl");
pub const ARABIC: &str = include_str!("said/ar.ftl");
pub const SPANISH: &str = include_str!("said/es.ftl");
pub const FRENCH: &str = include_str!("said/fr.ftl");
pub const PORTUGUESE: &str = include_str!("said/pt.ftl");
pub const RUSSIAN: &str = include_str!("said/ru.ftl");
pub const HINDI: &str = include_str!("said/hi.ftl");

const TRANSLATIONS: [(&str, &str); 7] = [
    ("de", GERMAN),
    ("ar", ARABIC),
    ("es", SPANISH),
    ("fr", FRENCH),
    ("pt", PORTUGUESE),
    ("ru", RUSSIAN),
    ("hi", HINDI),
];

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
pub struct Said {
    pub id: Cow<'static, str>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub args: BTreeMap<Cow<'static, str>, Arg>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(untagged)]
pub enum Arg {
    Number(f64),
    Text(String),
    Said(Box<Said>),
}

impl Said {
    pub const fn of(id: &'static str) -> Said {
        Said {
            id: Cow::Borrowed(id),
            args: BTreeMap::new(),
        }
    }

    pub fn data(text: impl Into<String>) -> Said {
        Said::of(DATA_ID).with("text", Arg::Text(text.into()))
    }

    #[must_use]
    pub fn with(mut self, name: &'static str, value: impl Into<Arg>) -> Said {
        self.args.insert(Cow::Borrowed(name), value.into());
        self
    }

    pub fn is_data(&self) -> bool {
        self.id == DATA_ID
    }

    pub fn english(&self) -> String {
        self.written(Written::English)
    }

    pub fn in_language(&self, accept_language: &str) -> String {
        self.written(Written::chosen(accept_language))
    }

    fn written(&self, language: Written) -> String {
        let bundle = language.bundle();
        let Some(pattern) = bundle
            .get_message(&self.id)
            .and_then(|message| message.value())
        else {
            return self.data_text().unwrap_or(&self.id).to_string();
        };
        let args = self.fluent_args(&|said| said.written(language));
        let mut errors = Vec::new();
        bundle
            .format_pattern(pattern, Some(&args), &mut errors)
            .into_owned()
    }

    pub fn fluent_args(&self, nested: &dyn Fn(&Said) -> String) -> FluentArgs<'static> {
        let mut args = FluentArgs::with_capacity(self.args.len());
        for (name, value) in &self.args {
            let value = match value {
                Arg::Number(number) => FluentValue::from(*number),
                Arg::Text(text) => FluentValue::from(text.clone()),
                Arg::Said(said) => FluentValue::from(nested(said)),
            };
            args.set(name.clone(), value);
        }
        args
    }

    pub fn data_text(&self) -> Option<&str> {
        match self.args.get("text") {
            Some(Arg::Text(text)) if self.is_data() => Some(text),
            _ => None,
        }
    }
}

const DATA_ID: &str = "said-data";

#[derive(Deserialize)]
#[serde(untagged)]
enum AsWritten {
    Said(Said),
    Text(String),
}

pub fn or_text<'de, D: serde::Deserializer<'de>>(read: D) -> Result<Said, D::Error> {
    Ok(match AsWritten::deserialize(read)? {
        AsWritten::Said(said) => said,
        AsWritten::Text(text) => Said::data(text),
    })
}

pub fn some_or_text<'de, D: serde::Deserializer<'de>>(read: D) -> Result<Option<Said>, D::Error> {
    Ok(match Option::<AsWritten>::deserialize(read)? {
        Some(AsWritten::Said(said)) => Some(said),
        Some(AsWritten::Text(text)) if !text.is_empty() => Some(Said::data(text)),
        _ => None,
    })
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Written {
    English,
    Translated(usize),
}

pub fn chosen_language(accept_language: &str) -> &'static str {
    match Written::chosen(accept_language) {
        Written::English => "en-GB",
        Written::Translated(at) => TRANSLATIONS[at].0,
    }
}

impl Written {
    fn chosen(accept_language: &str) -> Written {
        accept_language
            .split(',')
            .filter_map(|range| range.split(';').next())
            .map(|tag| tag.trim().to_ascii_lowercase())
            .find_map(|tag| match tag.split('-').next()? {
                "en" => Some(Written::English),
                language => TRANSLATIONS
                    .iter()
                    .position(|(translated, _)| *translated == language)
                    .map(Written::Translated),
            })
            .unwrap_or(Written::English)
    }

    fn bundle(self) -> &'static FluentBundle<FluentResource> {
        static ENGLISH_BUNDLE: OnceLock<FluentBundle<FluentResource>> = OnceLock::new();
        static TRANSLATED: [OnceLock<FluentBundle<FluentResource>>; TRANSLATIONS.len()] =
            [const { OnceLock::new() }; TRANSLATIONS.len()];
        match self {
            Written::English => ENGLISH_BUNDLE.get_or_init(|| bundle("en-GB", None)),
            Written::Translated(at) => TRANSLATED[at].get_or_init(|| {
                let (tag, translation) = TRANSLATIONS[at];
                bundle(tag, Some(translation))
            }),
        }
    }
}

fn bundle(tag: &str, translation: Option<&str>) -> FluentBundle<FluentResource> {
    let mut bundle = FluentBundle::new_concurrent(vec![
        tag.parse::<unic_langid::LanguageIdentifier>()
            .unwrap_or_default(),
    ]);
    bundle.set_use_isolating(false);
    for source in std::iter::once(ENGLISH).chain(translation) {
        let resource =
            FluentResource::try_new(source.to_string()).unwrap_or_else(|(readable, _)| readable);
        bundle.add_resource_overriding(resource);
    }
    bundle
}

impl fmt::Display for Said {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.english())
    }
}

impl From<Said> for Arg {
    fn from(said: Said) -> Arg {
        Arg::Said(Box::new(said))
    }
}

impl From<&Said> for Arg {
    fn from(said: &Said) -> Arg {
        Arg::Said(Box::new(said.clone()))
    }
}

impl From<String> for Arg {
    fn from(text: String) -> Arg {
        Arg::Text(text)
    }
}

impl From<&String> for Arg {
    fn from(text: &String) -> Arg {
        Arg::Text(text.clone())
    }
}

impl From<&str> for Arg {
    fn from(text: &str) -> Arg {
        Arg::Text(text.to_string())
    }
}

impl From<Cow<'_, str>> for Arg {
    fn from(text: Cow<'_, str>) -> Arg {
        Arg::Text(text.into_owned())
    }
}

impl From<f64> for Arg {
    fn from(number: f64) -> Arg {
        Arg::Number(number)
    }
}

macro_rules! numbers {
    ($($number:ty),*) => {
        $(impl From<$number> for Arg {
            #[allow(clippy::cast_precision_loss, clippy::cast_lossless)]
            fn from(number: $number) -> Arg {
                Arg::Number(number as f64)
            }
        })*
    };
}

numbers!(u8, u16, u32, u64, usize, i8, i16, i32, i64, isize, f32);

macro_rules! said {
    ($(const $name:ident = $id:literal;)* $(fn $function:ident($($arg:ident),+) = $fid:literal;)*) => {
        $(pub const $name: crate::said::Said = crate::said::Said::of($id);)*
        $(pub fn $function($($arg: impl Into<crate::said::Arg>),+) -> crate::said::Said {
            crate::said::Said::of($fid)$(.with(stringify!($arg), $arg))+
        })*
        pub const MESSAGES: &[(&str, &[&str])] = &[("said-data", &["text"]), $(($id, &[]),)* $(($fid, &[$(stringify!($arg)),+])),*];
    };
}

pub(crate) use said;

pub fn listed(items: impl IntoIterator<Item = Said>) -> Said {
    let mut items: Vec<Said> = items.into_iter().collect();
    let Some(mut said) = items.pop() else {
        return Said::data(String::new());
    };
    while let Some(before) = items.pop() {
        said = both(before, said);
    }
    said
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn counts_choose_their_plural_and_read_as_whole_numbers() {
        assert_eq!(activity_wins(1u64).english(), "1 win");
        assert_eq!(activity_wins(3u64).english(), "3 wins");
        assert_eq!(
            activity_played_games(
                2u64,
                "Blitz",
                comma_listed_pair(activity_wins(1u64), activity_draws(1u64))
            )
            .english(),
            "Played 2 Blitz games: 1 win, 1 draw"
        );
    }

    #[test]
    fn a_message_is_written_in_the_language_asked_for() {
        let won = you_won("checkmate");
        assert_eq!(won.english(), "You won by checkmate");
        assert_eq!(
            won.in_language("de-AT, en"),
            "Du hast durch Schachmatt gewonnen"
        );
        assert_eq!(GAME_OVER.in_language("ar"), "انتهت المباراة");
        assert_eq!(GAME_OVER.in_language("ja"), "Game over");
    }

    #[test]
    fn data_reads_as_it_was_given() {
        assert_eq!(
            Said::data("Lichess's own reason").english(),
            "Lichess's own reason"
        );
    }
}
