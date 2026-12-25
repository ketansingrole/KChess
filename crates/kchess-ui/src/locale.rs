use std::cell::RefCell;
use std::rc::Rc;
use std::sync::RwLock;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

use fixed_decimal::Decimal;
use icu_calendar::{Date, Gregorian};
use icu_datetime::FixedCalendarDateTimeFormatter;
use icu_datetime::fieldsets::{E, MD, MDT, T, YM, YMD, YMDT};
use icu_datetime::options::{TimePrecision, YearStyle};
use icu_decimal::DecimalFormatter;
use icu_locale_core::extensions::unicode::{Value, key};
use icu_locale_core::{Locale, locale};
use icu_plurals::{PluralCategory, PluralRules};
use icu_time::{DateTime, Time};

pub const TEXT_LANGUAGE: Locale = locale!("en");
pub const UNREAD: Locale = locale!("en-US");

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Form {
    Date,
    NumericDate,
    MonthDay,
    MonthYear,
    LongMonthYear,
    Weekday,
    Time,
    DayTime,
    DateTime,
}

pub const FORMS: [Form; 9] = [
    Form::Date,
    Form::NumericDate,
    Form::MonthDay,
    Form::MonthYear,
    Form::LongMonthYear,
    Form::Weekday,
    Form::Time,
    Form::DayTime,
    Form::DateTime,
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HourCycle {
    Twelve,
    TwentyFour,
}

type Formatter<F> = FixedCalendarDateTimeFormatter<Gregorian, F>;

pub struct Formats {
    locale: Locale,
    date: Formatter<YMD>,
    numeric_date: Formatter<YMD>,
    month_day: Formatter<MD>,
    month_year: Formatter<YM>,
    long_month_year: Formatter<YM>,
    weekday: Formatter<E>,
    time: Formatter<T>,
    day_time: Formatter<MDT>,
    date_time: Formatter<YMDT>,
    numbers: DecimalFormatter,
    plurals: PluralRules,
    text_plurals: PluralRules,
}

impl Formats {
    pub fn new(locale: Locale) -> Option<Self> {
        Some(Self {
            date: Formatter::try_new((&locale).into(), YMD::medium()).ok()?,
            numeric_date: Formatter::try_new(
                (&locale).into(),
                YMD::short().with_year_style(YearStyle::Full),
            )
            .ok()?,
            month_day: Formatter::try_new((&locale).into(), MD::medium()).ok()?,
            month_year: Formatter::try_new((&locale).into(), YM::medium()).ok()?,
            long_month_year: Formatter::try_new((&locale).into(), YM::long()).ok()?,
            weekday: Formatter::try_new((&locale).into(), E::long()).ok()?,
            time: Formatter::try_new((&locale).into(), T::hm()).ok()?,
            day_time: Formatter::try_new(
                (&locale).into(),
                MDT::medium().with_time_precision(TimePrecision::Minute),
            )
            .ok()?,
            date_time: Formatter::try_new(
                (&locale).into(),
                YMDT::medium().with_time_precision(TimePrecision::Minute),
            )
            .ok()?,
            numbers: DecimalFormatter::try_new((&locale).into(), Default::default()).ok()?,
            plurals: PluralRules::try_new_cardinal((&locale).into()).ok()?,
            text_plurals: PluralRules::try_new_cardinal((&text_language()).into()).ok()?,
            locale,
        })
    }

    pub fn locale(&self) -> &Locale {
        &self.locale
    }

    pub fn format(&self, form: Form, at: jiff::civil::DateTime) -> Option<String> {
        let at = gregorian(at)?;
        Some(match form {
            Form::Date => self.date.format(&at).to_string(),
            Form::NumericDate => self.numeric_date.format(&at).to_string(),
            Form::MonthDay => self.month_day.format(&at).to_string(),
            Form::MonthYear => self.month_year.format(&at).to_string(),
            Form::LongMonthYear => self.long_month_year.format(&at).to_string(),
            Form::Weekday => self.weekday.format(&at).to_string(),
            Form::Time => self.time.format(&at).to_string(),
            Form::DayTime => self.day_time.format(&at).to_string(),
            Form::DateTime => self.date_time.format(&at).to_string(),
        })
    }

    pub fn count(&self, count: u64) -> String {
        self.numbers.format(&Decimal::from(count)).to_string()
    }

    pub fn decimal(&self, value: f64, fraction_digits: u8) -> String {
        let scale = 10f64.powi(i32::from(fraction_digits));
        let scaled = (value * scale).round() as i64;
        let mut exact = Decimal::from(scaled);
        exact.multiply_pow10(-i16::from(fraction_digits));
        self.numbers.format(&exact).to_string()
    }

    pub fn plural(&self, count: u64) -> PluralCategory {
        self.plurals.category_for(count)
    }

    pub fn text_plural(&self, count: u64) -> PluralCategory {
        self.text_plurals.category_for(count)
    }
}

fn gregorian(at: jiff::civil::DateTime) -> Option<DateTime<Gregorian>> {
    let date = Date::try_new_gregorian(
        i32::from(at.year()),
        u8::try_from(at.month()).ok()?,
        u8::try_from(at.day()).ok()?,
    )
    .ok()?;
    let time = Time::try_new(
        u8::try_from(at.hour()).ok()?,
        u8::try_from(at.minute()).ok()?,
        u8::try_from(at.second()).ok()?,
        0,
    )
    .ok()?;
    Some(DateTime { date, time })
}

static CHOSEN: RwLock<Option<Locale>> = RwLock::new(None);
static GENERATION: AtomicU64 = AtomicU64::new(0);

thread_local! {
    static CACHE: RefCell<Option<(u64, Rc<Formats>)>> = const { RefCell::new(None) };
}

static FOLLOWING_SYSTEM: AtomicBool = AtomicBool::new(false);

pub fn follow_system() {
    FOLLOWING_SYSTEM.store(true, Ordering::Release);
    refresh();
}

pub fn refresh() {
    if FOLLOWING_SYSTEM.load(Ordering::Acquire) {
        use_locale(system().map_or(UNREAD, in_text_language));
    }
}

pub fn text_language() -> Locale {
    match crate::text::language() {
        crate::text::Language::German => locale!("de"),
        crate::text::Language::Arabic => locale!("ar-u-nu-latn"),
        crate::text::Language::Spanish => locale!("es"),
        crate::text::Language::French => locale!("fr"),
        crate::text::Language::Portuguese => locale!("pt"),
        crate::text::Language::Russian => locale!("ru"),
        crate::text::Language::Hindi => locale!("hi-u-nu-latn"),
        crate::text::Language::English
        | crate::text::Language::Pseudo
        | crate::text::Language::PseudoRightToLeft => TEXT_LANGUAGE,
    }
}

pub fn in_text_language(region: Locale) -> Locale {
    let language = text_language();
    if region.id.language == language.id.language || region.id.region.is_none() {
        return region;
    }
    let mut written = language;
    written.id.region = region.id.region;
    if !region.extensions.unicode.is_empty() {
        written.extensions.unicode = region.extensions.unicode;
    }
    written
}

pub fn use_locale(locale: Locale) {
    if let Ok(mut chosen) = CHOSEN.write()
        && chosen.as_ref() != Some(&locale)
    {
        *chosen = Some(locale);
        GENERATION.fetch_add(1, Ordering::AcqRel);
    }
}

pub fn current() -> Option<Rc<Formats>> {
    let generation = GENERATION.load(Ordering::Acquire);
    CACHE.with(|cache| {
        if let Some((built, formats)) = cache.borrow().as_ref()
            && *built == generation
        {
            return Some(formats.clone());
        }
        let locale = CHOSEN
            .read()
            .ok()
            .and_then(|chosen| chosen.clone())
            .unwrap_or(UNREAD);
        let formats = Rc::new(Formats::new(locale).or_else(|| Formats::new(UNREAD))?);
        *cache.borrow_mut() = Some((generation, formats.clone()));
        Some(formats)
    })
}

pub fn format(form: Form, at: jiff::civil::DateTime) -> String {
    current()
        .and_then(|formats| formats.format(form, at))
        .unwrap_or_else(|| at.date().to_string())
}

pub fn count(count: u64) -> String {
    current().map_or_else(|| count.to_string(), |formats| formats.count(count))
}

pub fn decimal(value: f64, fraction_digits: u8) -> String {
    current().map_or_else(
        || format!("{value:.*}", usize::from(fraction_digits)),
        |formats| formats.decimal(value, fraction_digits),
    )
}

pub fn from_posix(name: &str) -> Option<Locale> {
    let name = name.split(['.', '@']).next()?.trim();
    if name.is_empty() || name == "C" || name == "POSIX" {
        return None;
    }
    Locale::try_from_str(&name.replace('_', "-")).ok()
}

pub fn from_apple(identifier: &str) -> Option<Locale> {
    let (name, keywords) = identifier.split_once('@').unwrap_or((identifier, ""));
    let mut locale = Locale::try_from_str(&name.replace('_', "-")).ok()?;
    let region = keywords
        .split(';')
        .filter_map(|keyword| keyword.split_once('='))
        .find(|(name, _)| *name == "rg")
        .and_then(|(_, region)| Value::try_from_str(region).ok());
    if let Some(region) = region {
        locale.extensions.unicode.keywords.set(key!("rg"), region);
    }
    Some(locale)
}

pub fn hour_cycle_of(pattern: &str) -> Option<HourCycle> {
    let unquoted: String = pattern.split('\'').step_by(2).collect::<Vec<_>>().concat();
    if unquoted.contains(['H', 'k']) {
        Some(HourCycle::TwentyFour)
    } else if unquoted.contains(['h', 'K']) {
        Some(HourCycle::Twelve)
    } else {
        None
    }
}

pub fn with_hour_cycle(mut locale: Locale, cycle: Option<HourCycle>) -> Locale {
    let value = match cycle {
        Some(HourCycle::Twelve) => "h12",
        Some(HourCycle::TwentyFour) => "h23",
        None => return locale,
    };
    if let Ok(value) = Value::try_from_str(value) {
        locale.extensions.unicode.keywords.set(key!("hc"), value);
    }
    locale
}

#[cfg(target_os = "linux")]
const FORMAT_VARIABLES: [&str; 3] = ["LC_ALL", "LC_TIME", "LANG"];
#[cfg(target_os = "linux")]
const LANGUAGE_VARIABLES: [&str; 3] = ["LC_ALL", "LC_MESSAGES", "LANG"];

#[cfg(target_os = "linux")]
fn from_variables(names: [&str; 3], read: impl Fn(&str) -> Option<String>) -> Option<Locale> {
    names
        .into_iter()
        .filter_map(read)
        .find(|value| !value.is_empty())
        .and_then(|value| from_posix(&value))
}

#[cfg(target_os = "linux")]
pub fn system() -> Option<Locale> {
    from_variables(FORMAT_VARIABLES, kchess_host::env::var)
}

#[cfg(target_os = "linux")]
pub fn display_language() -> Option<Locale> {
    from_variables(LANGUAGE_VARIABLES, kchess_host::env::var)
}

#[cfg(target_os = "macos")]
pub fn system() -> Option<Locale> {
    use objc2_foundation::{NSDateFormatter, NSLocale, NSString};
    let current = NSLocale::autoupdatingCurrentLocale();
    let locale = from_apple(&current.localeIdentifier().to_string())?;
    let pattern = NSDateFormatter::dateFormatFromTemplate_options_locale(
        &NSString::from_str("j"),
        0,
        Some(&current),
    );
    let cycle = pattern.and_then(|pattern| hour_cycle_of(&pattern.to_string()));
    Some(with_hour_cycle(locale, cycle))
}

#[cfg(windows)]
const LOCALE_NAME: usize = 85;

#[cfg(windows)]
fn from_windows_name(name: &[u16; LOCALE_NAME], written: i32) -> Option<Locale> {
    let length = usize::try_from(written).ok()?.checked_sub(1)?;
    Locale::try_from_str(&String::from_utf16_lossy(name.get(..length)?)).ok()
}

#[cfg(windows)]
#[allow(
    unsafe_code,
    reason = "LCIDToLocaleName writes into a buffer it is given"
)]
pub fn display_language() -> Option<Locale> {
    use windows_sys::Win32::Globalization::{GetUserDefaultUILanguage, LCIDToLocaleName};
    let mut name = [0u16; LOCALE_NAME];
    // SAFETY: the buffer is on the stack for the call and its length is the one passed.
    let written = unsafe {
        let language = u32::from(GetUserDefaultUILanguage());
        LCIDToLocaleName(language, name.as_mut_ptr(), name.len() as i32, 0)
    };
    from_windows_name(&name, written)
}

#[cfg(windows)]
#[allow(
    unsafe_code,
    reason = "GetUserDefaultLocaleName and GetLocaleInfoEx write into a buffer they are given"
)]
pub fn system() -> Option<Locale> {
    use windows_sys::Win32::Globalization::{
        GetLocaleInfoEx, GetUserDefaultLocaleName, LOCALE_SSHORTTIME,
    };
    let mut name = [0u16; LOCALE_NAME];
    // SAFETY: the buffer is on the stack for the call and its length is the one passed.
    let written = unsafe { GetUserDefaultLocaleName(name.as_mut_ptr(), name.len() as i32) };
    let locale = from_windows_name(&name, written)?;
    let mut pattern = [0u16; 80];
    // SAFETY: a null name reads the user's default locale; the buffer is on the stack for the
    // call and its length is the one passed.
    let written = unsafe {
        GetLocaleInfoEx(
            std::ptr::null(),
            LOCALE_SSHORTTIME,
            pattern.as_mut_ptr(),
            pattern.len() as i32,
        )
    };
    let cycle = usize::try_from(written)
        .ok()
        .and_then(|written| written.checked_sub(1))
        .and_then(|length| pattern.get(..length))
        .and_then(|pattern| hour_cycle_of(&String::from_utf16_lossy(pattern)));
    Some(with_hour_cycle(locale, cycle))
}

#[cfg(not(any(target_os = "linux", target_os = "macos", windows)))]
pub fn system() -> Option<Locale> {
    None
}

#[cfg(not(any(target_os = "linux", windows)))]
pub fn display_language() -> Option<Locale> {
    system()
}

#[cfg(test)]
mod tests;
