use super::*;

fn formats(name: &str) -> Formats {
    Formats::new(Locale::try_from_str(name).unwrap()).unwrap()
}

fn written(name: &str) -> Vec<String> {
    let at = jiff::civil::date(2026, 11, 4).at(16, 5, 0, 0);
    let formats = formats(name);
    FORMS
        .iter()
        .map(|form| formats.format(*form, at).unwrap().replace('\u{202f}', " "))
        .collect()
}

#[test]
fn dates_and_times_follow_the_region() {
    assert_eq!(
        written("en-US"),
        [
            "Nov 4, 2026",
            "11/4/2026",
            "Nov 4",
            "Nov 2026",
            "November 2026",
            "Wednesday",
            "4:05 PM",
            "Nov 4, 4:05 PM",
            "Nov 4, 2026, 4:05 PM",
        ]
    );
    assert_eq!(
        written("en-GB"),
        [
            "4 Nov 2026",
            "04/11/2026",
            "4 Nov",
            "Nov 2026",
            "November 2026",
            "Wednesday",
            "16:05",
            "4 Nov, 16:05",
            "4 Nov 2026, 16:05",
        ]
    );
    assert_eq!(
        written("de-DE"),
        [
            "04.11.2026",
            "04.11.2026",
            "4. Nov.",
            "11/2026",
            "November 2026",
            "Mittwoch",
            "16:05",
            "4. Nov., 16:05",
            "04.11.2026, 16:05",
        ]
    );
    assert_eq!(written("pl-PL")[0], "4 lis 2026");
    assert_eq!(written("pl-PL")[6], "16:05");
}

#[test]
fn english_text_takes_the_region_formats() {
    assert_eq!(
        written("en-DE"),
        [
            "4 Nov 2026",
            "04/11/2026",
            "4 Nov",
            "Nov 2026",
            "November 2026",
            "Wednesday",
            "16:05",
            "4 Nov, 16:05",
            "4 Nov 2026, 16:05",
        ]
    );
    let written = |name: &str| in_text_language(Locale::try_from_str(name).unwrap()).to_string();
    assert_eq!(written("de-DE"), "en-DE");
    assert_eq!(written("pl-PL-u-hc-h12"), "en-PL-u-hc-h12");
    assert_eq!(written("en-GB"), "en-GB");
    assert_eq!(written("de"), "de");
}

#[test]
fn the_hour_cycle_overrides_the_region() {
    assert_eq!(written("en-US-u-hc-h23")[6], "16:05");
    assert_eq!(written("en-GB-u-hc-h12")[6], "4:05 pm");
    let cycled =
        |name: &str, cycle| with_hour_cycle(Locale::try_from_str(name).unwrap(), cycle).to_string();
    assert_eq!(
        cycled("en-US", Some(HourCycle::TwentyFour)),
        "en-US-u-hc-h23"
    );
    assert_eq!(cycled("de-DE", Some(HourCycle::Twelve)), "de-DE-u-hc-h12");
    assert_eq!(cycled("de-DE", None), "de-DE");
}

#[test]
fn counts_and_decimals_are_grouped_by_the_region() {
    let grouped = |name: &str| {
        let formats = formats(name);
        (formats.count(1_234_567), formats.decimal(7.46, 1))
    };
    assert_eq!(grouped("en-US"), ("1,234,567".into(), "7.5".into()));
    assert_eq!(grouped("en-GB"), ("1,234,567".into(), "7.5".into()));
    assert_eq!(grouped("de-DE"), ("1.234.567".into(), "7,5".into()));
    assert_eq!(
        grouped("pl-PL"),
        ("1\u{a0}234\u{a0}567".into(), "7,5".into())
    );
    assert_eq!(formats("en-US").decimal(42.4, 0), "42");
    assert_eq!(formats("pl-PL").count(1204), "1204");
}

#[test]
fn plural_categories_follow_the_language() {
    use PluralCategory::{Few, Many, One, Other};
    let categories = |name: &str| {
        let formats = formats(name);
        [0, 1, 2, 5, 22].map(|count| formats.plural(count))
    };
    assert_eq!(categories("en-US"), [Other, One, Other, Other, Other]);
    assert_eq!(categories("pl-PL"), [Many, One, Few, Many, Few]);
    assert_eq!(categories("ru-RU"), [Many, One, Few, Many, Few]);
}

#[test]
fn english_nouns_take_english_forms_in_any_region() {
    for name in ["en-US", "fr-FR", "pl-PL"] {
        let formats = formats(name);
        let text = [0, 1, 2].map(|count| formats.text_plural(count));
        assert_eq!(
            text,
            [
                PluralCategory::Other,
                PluralCategory::One,
                PluralCategory::Other
            ],
            "{name}"
        );
    }
}

#[test]
fn without_the_system_the_formats_are_american() {
    assert_eq!(current().unwrap().locale(), &UNREAD);
    assert_eq!(count(1204), "1,204");
    assert_eq!(decimal(1.25, 1), "1.3");
}

#[test]
fn posix_names_are_read() {
    let read = |name: &str| from_posix(name).map(|locale| locale.to_string());
    assert_eq!(read("en_GB.UTF-8").as_deref(), Some("en-GB"));
    assert_eq!(read("de_DE@euro").as_deref(), Some("de-DE"));
    assert_eq!(read("pl_PL.ISO-8859-2").as_deref(), Some("pl-PL"));
    assert_eq!(read("C.UTF-8"), None);
    assert_eq!(read("POSIX"), None);
    assert_eq!(read(""), None);
}

#[cfg(target_os = "linux")]
#[test]
fn the_language_is_the_desktops_whatever_its_formats() {
    let desktop = |name: &str| {
        [("LANG", "en_US.UTF-8"), ("LC_TIME", "de_DE.UTF-8")]
            .into_iter()
            .find(|(variable, _)| *variable == name)
            .map(|(_, value)| value.to_string())
    };
    let read = |names| from_variables(names, desktop).map(|locale| locale.to_string());
    assert_eq!(read(FORMAT_VARIABLES).as_deref(), Some("de-DE"));
    assert_eq!(read(LANGUAGE_VARIABLES).as_deref(), Some("en-US"));
}

#[test]
fn apple_identifiers_keep_the_region_override() {
    let read = |name: &str| from_apple(name).map(|locale| locale.to_string());
    assert_eq!(read("en_GB").as_deref(), Some("en-GB"));
    assert_eq!(
        read("en_US@rg=dezzzz;calendar=gregorian").as_deref(),
        Some("en-US-u-rg-dezzzz")
    );
}

#[test]
fn hour_cycles_are_read_from_patterns() {
    assert_eq!(hour_cycle_of("HH:mm"), Some(HourCycle::TwentyFour));
    assert_eq!(hour_cycle_of("H.mm"), Some(HourCycle::TwentyFour));
    assert_eq!(hour_cycle_of("HH 'h' mm"), Some(HourCycle::TwentyFour));
    assert_eq!(hour_cycle_of("h:mm a"), Some(HourCycle::Twelve));
    assert_eq!(hour_cycle_of("h:mm tt"), Some(HourCycle::Twelve));
    assert_eq!(hour_cycle_of("'h'"), None);
}
