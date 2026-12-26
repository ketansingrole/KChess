use std::borrow::Cow;
use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;
use std::sync::atomic::{AtomicU8, Ordering};

use fluent_bundle::types::{FluentNumber, FluentNumberOptions};
use fluent_bundle::{FluentArgs, FluentBundle, FluentResource, FluentValue};
use gpui_kit::{IntoElement, SharedString};
use unic_langid::LanguageIdentifier;

macro_rules! labels {
    ($($name:ident = $id:literal;)*) => {
        $(pub const $name: Message = Message::from_catalog($id);)*
        pub const LABELS: &[Message] = &[$($name),*];
    };
}

macro_rules! messages {
    ($(fn $name:ident($($arg:ident: $type:ty),+) = $id:literal;)*) => {
        $(pub fn $name($($arg: $type),+) -> String {
            format($id, Some(&arguments([$((stringify!($arg), Argument::value($arg))),+])))
        })*
        pub const MESSAGES: &[(&str, &[&str])] = &[$(($id, &[$(stringify!($arg)),+])),*];

        pub mod said {
            #[allow(unused_imports)]
            use super::*;
            $(pub fn $name($($arg: $type),+) -> kchess_contracts::said::Said {
                kchess_contracts::said::Said::of($id)
                    $(.with(stringify!($arg), crate::text::kept_argument(Argument::value($arg))))+
            })*
        }
    };
}

macro_rules! areas {
    ($($area:ident),* $(,)?) => {
        $(pub mod $area;)*
        pub const AREAS: &[Area] = &[
            Area {
                labels: LABELS,
                messages: MESSAGES,
                catalog: include_str!("text/en-GB.ftl"),
                translations: [include_str!("text/de.ftl"), include_str!("text/ar.ftl"), include_str!("text/es.ftl"), include_str!("text/fr.ftl"), include_str!("text/pt.ftl"), include_str!("text/ru.ftl"), include_str!("text/hi.ftl")],
            },
            Area {
                labels: &[],
                messages: kchess_contracts::said::MESSAGES,
                catalog: kchess_contracts::said::ENGLISH,
                translations: [
                    kchess_contracts::said::GERMAN,
                    kchess_contracts::said::ARABIC,
                    kchess_contracts::said::SPANISH,
                    kchess_contracts::said::FRENCH,
                    kchess_contracts::said::PORTUGUESE,
                    kchess_contracts::said::RUSSIAN,
                    kchess_contracts::said::HINDI,
                ],
            },
            $(Area {
                labels: $area::LABELS,
                messages: $area::MESSAGES,
                catalog: include_str!(concat!("text/en-GB/", stringify!($area), ".ftl")),
                translations: [
                    include_str!(concat!("text/de/", stringify!($area), ".ftl")),
                    include_str!(concat!("text/ar/", stringify!($area), ".ftl")),
                    include_str!(concat!("text/es/", stringify!($area), ".ftl")),
                    include_str!(concat!("text/fr/", stringify!($area), ".ftl")),
                    include_str!(concat!("text/pt/", stringify!($area), ".ftl")),
                    include_str!(concat!("text/ru/", stringify!($area), ".ftl")),
                    include_str!(concat!("text/hi/", stringify!($area), ".ftl")),
                ],
            }),*
        ];
    };
}

mod messages;

pub use messages::*;

areas! {
    analysis,
    app,
    audio,
    board,
    books,
    computer,
    data,
    database,
    editor,
    explorer,
    friends,
    history,
    insights,
    local,
    nav,
    online,
    openings,
    players,
    practice,
    puzzles,
    reader,
    services,
    settings,
    studies,
    teams,
    tournaments,
    ui,
    watch,
}

fn known_speed(name: &str) -> Option<Message> {
    match name.to_ascii_lowercase().as_str() {
        "ultrabullet" => Some(SPEED_ULTRABULLET),
        "bullet" => Some(SPEED_BULLET),
        "blitz" => Some(SPEED_BLITZ),
        "rapid" => Some(SPEED_RAPID),
        "classical" => Some(SPEED_CLASSICAL),
        "correspondence" => Some(SPEED_CORRESPONDENCE),
        _ => kchess_domain::variant::Variant::ALL
            .iter()
            .find(|variant| variant.label().eq_ignore_ascii_case(name))
            .map(|variant| variant_named(*variant)),
    }
}

pub fn speed_of(speed: kchess_domain::perf::Speed) -> Message {
    use kchess_domain::perf::Speed;
    match speed {
        Speed::UltraBullet => SPEED_ULTRABULLET,
        Speed::Bullet => SPEED_BULLET,
        Speed::Blitz => SPEED_BLITZ,
        Speed::Rapid => SPEED_RAPID,
        Speed::Classical => SPEED_CLASSICAL,
        Speed::Correspondence => SPEED_CORRESPONDENCE,
    }
}

pub fn chesscom_speed_named(speed: kchess_contracts::types::ChesscomSpeed) -> Message {
    use kchess_contracts::types::ChesscomSpeed;
    match speed {
        ChesscomSpeed::Bullet => SPEED_BULLET,
        ChesscomSpeed::Blitz => SPEED_BLITZ,
        ChesscomSpeed::Rapid => SPEED_RAPID,
        ChesscomSpeed::Daily => database::DAILY,
        ChesscomSpeed::Daily960 => SPEED_DAILY_960,
    }
}

pub fn perf_named(perf: kchess_domain::perf::Perf) -> Message {
    use kchess_domain::perf::Perf;
    match perf {
        Perf::Speed(speed) => speed_of(speed),
        Perf::Variant(variant) => variant_named(variant),
    }
}

pub fn variant_named(variant: kchess_domain::variant::Variant) -> Message {
    use kchess_domain::variant::Variant;
    match variant {
        Variant::Standard => VARIANT_STANDARD,
        Variant::Chess960 => VARIANT_CHESS960,
        Variant::KingOfTheHill => VARIANT_KING_OF_THE_HILL,
        Variant::ThreeCheck => VARIANT_THREE_CHECK,
        Variant::Antichess => VARIANT_ANTICHESS,
        Variant::Atomic => VARIANT_ATOMIC,
        Variant::Horde => VARIANT_HORDE,
        Variant::RacingKings => VARIANT_RACING_KINGS,
        Variant::Crazyhouse => VARIANT_CRAZYHOUSE,
    }
}

pub fn variant_hint(variant: kchess_domain::variant::Variant) -> Message {
    use kchess_domain::variant::Variant;
    match variant {
        Variant::Standard => VARIANT_STANDARD_HINT,
        Variant::Chess960 => VARIANT_CHESS960_HINT,
        Variant::KingOfTheHill => VARIANT_KING_OF_THE_HILL_HINT,
        Variant::ThreeCheck => VARIANT_THREE_CHECK_HINT,
        Variant::Antichess => VARIANT_ANTICHESS_HINT,
        Variant::Atomic => VARIANT_ATOMIC_HINT,
        Variant::Horde => VARIANT_HORDE_HINT,
        Variant::RacingKings => VARIANT_RACING_KINGS_HINT,
        Variant::Crazyhouse => VARIANT_CRAZYHOUSE_HINT,
    }
}

pub fn variant_key_named(key: &str) -> SharedString {
    kchess_domain::variant::Variant::from_key(key).map_or_else(
        || SharedString::from(key.to_string()),
        |variant| variant_named(variant).text(),
    )
}

pub fn side_title(color: kchess_domain::color::Color) -> Message {
    match color {
        kchess_domain::color::Color::White => SIDE_WHITE,
        kchess_domain::color::Color::Black => SIDE_BLACK,
    }
}

pub fn side_named(color: kchess_domain::color::Color) -> Message {
    match color {
        kchess_domain::color::Color::White => SIDE_WHITE_LOWER,
        kchess_domain::color::Color::Black => SIDE_BLACK_LOWER,
    }
}

pub fn piece_named(name: &'static str) -> Message {
    match name {
        "pawn" => PIECE_PAWN,
        "knight" => PIECE_KNIGHT,
        "bishop" => PIECE_BISHOP,
        "rook" => PIECE_ROOK,
        "queen" => PIECE_QUEEN,
        "king" => PIECE_KING,
        _ => Message::verbatim(name),
    }
}

pub fn speed_named(name: &'static str) -> Message {
    known_speed(name).unwrap_or(Message::verbatim(name))
}

pub fn speed_text(name: &str) -> SharedString {
    known_speed(name).map_or_else(|| SharedString::from(name.to_string()), Message::text)
}

pub struct Area {
    pub labels: &'static [Message],
    pub messages: &'static [(&'static str, &'static [&'static str])],
    pub catalog: &'static str,
    pub translations: [&'static str; Language::TRANSLATED.len()],
}

impl Area {
    pub fn translation(&self, language: Language) -> Option<&'static str> {
        let at = Language::TRANSLATED
            .iter()
            .position(|translated| *translated == language)?;
        self.translations.get(at).copied()
    }
}
pub const CATALOG_LANGUAGE: &str = "en-GB";
pub const PSEUDO_LOCALE_VARIABLE: &str = "KCHESS_PSEUDO_LOCALE";
pub const LANGUAGE_VARIABLE: &str = "KCHESS_LANGUAGE";
pub const RIGHT_TO_LEFT_MARK: char = '\u{200F}';
pub const PSEUDO_GROWTH: f32 = 0.4;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Language {
    English,
    Pseudo,
    PseudoRightToLeft,
    German,
    Arabic,
    Spanish,
    French,
    Portuguese,
    Russian,
    Hindi,
}

impl Language {
    const fn code(self) -> u8 {
        match self {
            Language::English => 0,
            Language::Pseudo => 1,
            Language::PseudoRightToLeft => 2,
            Language::German => 3,
            Language::Arabic => 4,
            Language::Spanish => 5,
            Language::French => 6,
            Language::Portuguese => 7,
            Language::Russian => 8,
            Language::Hindi => 9,
        }
    }

    const fn from_code(code: u8) -> Self {
        match code {
            1 => Language::Pseudo,
            2 => Language::PseudoRightToLeft,
            3 => Language::German,
            4 => Language::Arabic,
            5 => Language::Spanish,
            6 => Language::French,
            7 => Language::Portuguese,
            8 => Language::Russian,
            9 => Language::Hindi,
            _ => Language::English,
        }
    }

    pub const fn is_right_to_left(self) -> bool {
        matches!(self, Language::PseudoRightToLeft | Language::Arabic)
    }

    pub const TRANSLATED: [Language; 7] = [
        Language::German,
        Language::Arabic,
        Language::Spanish,
        Language::French,
        Language::Portuguese,
        Language::Russian,
        Language::Hindi,
    ];

    pub const CHOOSABLE: [Language; 8] = [
        Language::English,
        Language::German,
        Language::Arabic,
        Language::Spanish,
        Language::French,
        Language::Portuguese,
        Language::Russian,
        Language::Hindi,
    ];

    pub const fn tag(self) -> &'static str {
        match self {
            Language::English | Language::Pseudo | Language::PseudoRightToLeft => CATALOG_LANGUAGE,
            Language::German => "de",
            Language::Arabic => "ar",
            Language::Spanish => "es",
            Language::French => "fr",
            Language::Portuguese => "pt",
            Language::Russian => "ru",
            Language::Hindi => "hi",
        }
    }

    pub const fn own_name(self) -> Message {
        Message::verbatim(match self {
            Language::English | Language::Pseudo | Language::PseudoRightToLeft => "English (UK)",
            Language::German => "Deutsch",
            Language::Arabic => "العربية",
            Language::Spanish => "Español",
            Language::French => "Français",
            Language::Portuguese => "Português (Brasil)",
            Language::Russian => "Русский",
            Language::Hindi => "हिन्दी",
        })
    }

    pub fn of_tag(tag: &str) -> Option<Language> {
        let language = tag.split(['-', '_', '.']).next()?.to_ascii_lowercase();
        match language.as_str() {
            "en" => Some(Language::English),
            "de" => Some(Language::German),
            "ar" => Some(Language::Arabic),
            "es" => Some(Language::Spanish),
            "fr" => Some(Language::French),
            "pt" => Some(Language::Portuguese),
            "ru" => Some(Language::Russian),
            "hi" => Some(Language::Hindi),
            _ => None,
        }
    }
}

static CHOSEN: AtomicU8 = AtomicU8::new(Language::English.code());

thread_local! {
    static ON_THIS_THREAD: std::cell::Cell<Option<Language>> = const { std::cell::Cell::new(None) };
    static LOADED: RefCell<Option<Loaded>> = const { RefCell::new(None) };
}

struct Loaded {
    language: Language,
    bundle: Rc<FluentBundle<FluentResource>>,
    labels: HashMap<&'static str, SharedString>,
}

thread_local! {
    static KEPT: RefCell<HashMap<(Language, &'static str), &'static str>> = RefCell::new(HashMap::new());
}

pub fn use_language(language: Language) {
    if ON_THIS_THREAD.with(std::cell::Cell::get).is_some() {
        ON_THIS_THREAD.with(|chosen| chosen.set(Some(language)));
    } else {
        CHOSEN.store(language.code(), Ordering::Release);
    }
}

pub fn language_on_this_thread() -> Option<Language> {
    ON_THIS_THREAD.with(std::cell::Cell::get)
}

pub fn use_language_on_this_thread(language: Option<Language>) {
    ON_THIS_THREAD.with(|chosen| chosen.set(language));
}

pub fn language() -> Language {
    ON_THIS_THREAD
        .with(std::cell::Cell::get)
        .unwrap_or_else(|| Language::from_code(CHOSEN.load(Ordering::Acquire)))
}

pub fn follow_environment() {
    follow(None);
}

pub fn follow(chosen: Option<Language>) -> bool {
    let before = language();
    use_language(
        pseudo_from_environment()
            .or(chosen)
            .or_else(system_language)
            .unwrap_or(Language::English),
    );
    crate::locale::refresh();
    language() != before
}

static FIXED_SYSTEM_LANGUAGE: std::sync::OnceLock<Language> = std::sync::OnceLock::new();

pub fn fix_system_language(language: Language) {
    let _ = FIXED_SYSTEM_LANGUAGE.set(language);
}

pub fn system_language() -> Option<Language> {
    if let Some(fixed) = FIXED_SYSTEM_LANGUAGE.get() {
        return Some(*fixed);
    }
    if let Some(chosen) = kchess_host::dev_override(LANGUAGE_VARIABLE) {
        return Language::of_tag(&chosen.to_string_lossy());
    }
    Language::of_tag(crate::locale::display_language()?.id.language.as_str())
}

fn pseudo_from_environment() -> Option<Language> {
    let chosen = kchess_host::dev_override(PSEUDO_LOCALE_VARIABLE)?;
    match chosen.to_string_lossy().as_ref() {
        "0" | "false" => None,
        "rtl" => Some(Language::PseudoRightToLeft),
        _ => Some(Language::Pseudo),
    }
}

pub fn bundle(language: Language) -> Option<FluentBundle<FluentResource>> {
    let language_id: LanguageIdentifier = language.tag().parse().ok()?;
    let mut bundle = FluentBundle::new(vec![language_id]);
    bundle.set_use_isolating(language.is_right_to_left());
    bundle.set_formatter(Some(number));
    match language {
        Language::Pseudo => bundle.set_transform(Some(pseudo_text)),
        Language::PseudoRightToLeft => bundle.set_transform(Some(pseudo_right_to_left_text)),
        _ => {}
    }
    for area in AREAS {
        let resource = FluentResource::try_new(area.catalog.to_string()).ok()?;
        bundle.add_resource(resource).ok()?;
    }
    for translation in AREAS.iter().filter_map(|area| area.translation(language)) {
        let resource = FluentResource::try_new(translation.to_string())
            .unwrap_or_else(|(readable, _)| readable);
        bundle.add_resource_overriding(resource);
    }
    Some(bundle)
}

fn with_loaded<T>(read: impl FnOnce(&mut Loaded) -> T) -> Option<T> {
    let language = language();
    LOADED.with(|loaded| {
        let mut loaded = loaded.borrow_mut();
        if loaded
            .as_ref()
            .is_none_or(|loaded| loaded.language != language)
        {
            *loaded = Some(Loaded {
                language,
                bundle: Rc::new(bundle(language)?),
                labels: HashMap::new(),
            });
        }
        loaded.as_mut().map(read)
    })
}

pub fn format(id: &str, args: Option<&FluentArgs>) -> String {
    let language = language();
    let bundle = with_loaded(|loaded| loaded.bundle.clone());
    let written = bundle.and_then(|bundle| {
        let pattern = bundle.get_message(id)?.value()?;
        let mut errors = Vec::new();
        Some(
            bundle
                .format_pattern(pattern, args, &mut errors)
                .into_owned(),
        )
    });
    let written = written.unwrap_or_else(|| id.to_string());
    match language {
        Language::Pseudo => format!("[{written}]"),
        Language::PseudoRightToLeft => {
            format!("{RIGHT_TO_LEFT_MARK}[{written}]{RIGHT_TO_LEFT_MARK}")
        }
        _ => written,
    }
}

pub fn kept_argument(value: FluentValue<'static>) -> kchess_contracts::said::Arg {
    match value {
        FluentValue::Number(number) => kchess_contracts::said::Arg::Number(number.value),
        FluentValue::String(text) => kchess_contracts::said::Arg::Text(text.into_owned()),
        _ => kchess_contracts::said::Arg::Text(String::new()),
    }
}

pub fn said(message: &kchess_contracts::said::Said) -> String {
    let args = message.fluent_args(&said);
    format(&message.id, Some(&args))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Message {
    id: &'static str,
    verbatim: bool,
}

impl Message {
    const fn from_catalog(id: &'static str) -> Self {
        Message {
            id,
            verbatim: false,
        }
    }

    pub const fn verbatim(text: &'static str) -> Self {
        Message {
            id: text,
            verbatim: true,
        }
    }

    pub const fn id(self) -> &'static str {
        self.id
    }

    pub fn text(self) -> SharedString {
        if self.verbatim {
            return SharedString::new_static(self.id);
        }
        let cached = with_loaded(|loaded| loaded.labels.get(self.id).cloned()).flatten();
        if let Some(text) = cached {
            return text;
        }
        let text = SharedString::from(format(self.id, None));
        with_loaded(|loaded| loaded.labels.insert(self.id, text.clone()));
        text
    }

    pub fn heading(self) -> SharedString {
        self.text().to_uppercase().into()
    }

    pub fn as_str(self) -> &'static str {
        if self.verbatim {
            return self.id;
        }
        let key = (language(), self.id);
        if let Some(kept) = KEPT.with(|kept| kept.borrow().get(&key).copied()) {
            return kept;
        }
        let kept: &'static str = String::leak(self.text().to_string());
        KEPT.with(|all| all.borrow_mut().insert(key, kept));
        kept
    }
}

impl std::fmt::Display for Message {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.text())
    }
}

impl From<Message> for SharedString {
    fn from(message: Message) -> Self {
        message.text()
    }
}

impl From<Message> for String {
    fn from(message: Message) -> Self {
        message.text().to_string()
    }
}

impl IntoElement for Message {
    type Element = SharedString;

    fn into_element(self) -> Self::Element {
        self.text()
    }
}

pub trait Argument {
    fn value(self) -> FluentValue<'static>;
}

macro_rules! numbers {
    ($($number:ty),*) => {
        $(impl Argument for $number {
            fn value(self) -> FluentValue<'static> {
                FluentValue::from(self)
            }
        })*
    };
}

numbers!(u8, u16, u32, u64, usize, i32, i64);

impl<T: std::fmt::Display + ?Sized> Argument for &T {
    fn value(self) -> FluentValue<'static> {
        FluentValue::String(Cow::Owned(self.to_string()))
    }
}

impl Argument for String {
    fn value(self) -> FluentValue<'static> {
        FluentValue::String(Cow::Owned(self))
    }
}

impl Argument for SharedString {
    fn value(self) -> FluentValue<'static> {
        FluentValue::String(Cow::Owned(self.to_string()))
    }
}

impl Argument for Message {
    fn value(self) -> FluentValue<'static> {
        FluentValue::String(Cow::Owned(self.text().to_string()))
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Count(pub u64);

impl Count {
    pub fn of(value: f64) -> Count {
        Count(value.max(0.).round() as u64)
    }
}

impl From<u64> for Count {
    fn from(count: u64) -> Self {
        Count(count)
    }
}

impl From<usize> for Count {
    fn from(count: usize) -> Self {
        Count(count as u64)
    }
}

impl From<u32> for Count {
    fn from(count: u32) -> Self {
        Count(u64::from(count))
    }
}

impl Argument for Count {
    fn value(self) -> FluentValue<'static> {
        FluentValue::from(self.0)
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Decimal {
    pub value: f64,
    pub fraction_digits: u8,
}

impl Decimal {
    pub const fn new(value: f64, fraction_digits: u8) -> Self {
        Self {
            value,
            fraction_digits,
        }
    }
}

impl Argument for Decimal {
    fn value(self) -> FluentValue<'static> {
        let digits = usize::from(self.fraction_digits);
        FluentValue::Number(FluentNumber::new(
            self.value,
            FluentNumberOptions {
                minimum_fraction_digits: Some(digits),
                maximum_fraction_digits: Some(digits),
                ..FluentNumberOptions::default()
            },
        ))
    }
}

pub fn arguments<const N: usize>(
    values: [(&'static str, FluentValue<'static>); N],
) -> FluentArgs<'static> {
    let mut args = FluentArgs::with_capacity(N);
    for (name, value) in values {
        args.set(name, value);
    }
    args
}

fn number<M>(value: &FluentValue, _: &M) -> Option<String> {
    let FluentValue::Number(number) = value else {
        return None;
    };
    let digits = number
        .options
        .maximum_fraction_digits
        .or(number.options.minimum_fraction_digits)
        .unwrap_or(0);
    Some(crate::locale::decimal(
        number.value,
        u8::try_from(digits).ok()?,
    ))
}

pub fn pseudo_text(text: &str) -> Cow<'_, str> {
    let length = text.chars().count();
    let mut extra = (length as f32 * PSEUDO_GROWTH).ceil() as usize;
    let mut written = String::with_capacity(text.len() * 3);
    for letter in text.chars() {
        let accented = accented(letter);
        written.push(accented);
        if extra > 0 && "aeiouyAEIOUY".contains(letter) {
            written.push(accented);
            extra -= 1;
        }
    }
    written.extend(std::iter::repeat_n('~', extra));
    Cow::Owned(written)
}

pub fn pseudo_right_to_left_text(text: &str) -> Cow<'_, str> {
    Cow::Owned(pseudo_text(text).chars().rev().collect())
}

fn accented(letter: char) -> char {
    const PLAIN: &str = "abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ";
    const ACCENTED: [char; 52] = [
        'å', 'ƀ', 'ç', 'ð', 'é', 'ƒ', 'ĝ', 'ĥ', 'î', 'ĵ', 'ķ', 'ļ', 'ɱ', 'ñ', 'ö', 'þ', 'ǫ', 'ŕ',
        'š', 'ţ', 'û', 'ṽ', 'ŵ', 'ẋ', 'ý', 'ž', 'Å', 'Ɓ', 'Ç', 'Ð', 'É', 'Ƒ', 'Ĝ', 'Ĥ', 'Î', 'Ĵ',
        'Ķ', 'Ļ', 'Ṁ', 'Ñ', 'Ö', 'Þ', 'Ǫ', 'Ŕ', 'Š', 'Ţ', 'Û', 'Ṽ', 'Ŵ', 'Ẋ', 'Ý', 'Ž',
    ];
    PLAIN
        .find(letter)
        .and_then(|at| ACCENTED.get(at).copied())
        .unwrap_or(letter)
}

#[cfg(test)]
mod tests;

impl From<Message> for kchess_contracts::said::Said {
    fn from(message: Message) -> Self {
        if message.verbatim {
            kchess_contracts::said::Said::data(message.id)
        } else {
            kchess_contracts::said::Said::of(message.id)
        }
    }
}
