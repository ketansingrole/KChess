use std::collections::BTreeSet;

use fluent_syntax::ast;

use super::*;

fn catalogs() -> impl Iterator<Item = ast::Resource<&'static str>> {
    AREAS
        .iter()
        .map(|area| fluent_syntax::parser::parse(area.catalog).expect("the catalog parses"))
}

fn every_label() -> impl Iterator<Item = &'static Message> {
    AREAS.iter().flat_map(|area| area.labels)
}

fn every_message() -> impl Iterator<Item = &'static (&'static str, &'static [&'static str])> {
    AREAS.iter().flat_map(|area| area.messages)
}

fn variables_of(pattern: &ast::Pattern<&'static str>, found: &mut BTreeSet<&'static str>) {
    for element in &pattern.elements {
        if let ast::PatternElement::Placeable { expression } = element {
            expression_variables(expression, found);
        }
    }
}

fn expression_variables(
    expression: &ast::Expression<&'static str>,
    found: &mut BTreeSet<&'static str>,
) {
    match expression {
        ast::Expression::Inline(inline) => inline_variables(inline, found),
        ast::Expression::Select { selector, variants } => {
            inline_variables(selector, found);
            for variant in variants {
                variables_of(&variant.value, found);
            }
        }
    }
}

fn inline_variables(
    inline: &ast::InlineExpression<&'static str>,
    found: &mut BTreeSet<&'static str>,
) {
    match inline {
        ast::InlineExpression::VariableReference { id } => {
            found.insert(id.name);
        }
        ast::InlineExpression::Placeable { expression } => expression_variables(expression, found),
        _ => {}
    }
}

fn messages_in_catalog() -> Vec<(&'static str, BTreeSet<&'static str>)> {
    catalogs()
        .flat_map(|catalog| catalog.body)
        .filter_map(|entry| match entry {
            ast::Entry::Message(message) => {
                let mut found = BTreeSet::new();
                if let Some(value) = &message.value {
                    variables_of(value, &mut found);
                }
                Some((message.id.name, found))
            }
            _ => None,
        })
        .collect()
}

#[test]
fn the_catalog_parses_without_a_junk_entry() {
    let junk: Vec<_> = catalogs()
        .flat_map(|catalog| catalog.body)
        .filter(|entry| matches!(entry, ast::Entry::Junk { .. }))
        .collect();
    assert!(junk.is_empty(), "{junk:?}");
    assert!(bundle(Language::English).is_some());
    assert!(bundle(Language::Pseudo).is_some());
}

#[test]
fn every_message_the_code_names_is_in_the_catalog_with_its_arguments() {
    let catalog: std::collections::BTreeMap<_, _> = messages_in_catalog().into_iter().collect();
    let mut wrong = Vec::new();
    for label in every_label() {
        match catalog.get(label.id()) {
            None => wrong.push(format!("{}: missing", label.id())),
            Some(variables) if !variables.is_empty() => wrong.push(format!(
                "{}: takes {variables:?}, but is a label",
                label.id()
            )),
            Some(_) => {}
        }
    }
    for (id, arguments) in every_message() {
        let declared: BTreeSet<&str> = arguments.iter().copied().collect();
        match catalog.get(id) {
            None => wrong.push(format!("{id}: missing")),
            Some(variables)
                if variables.iter().copied().collect::<BTreeSet<&str>>() != declared =>
            {
                wrong.push(format!(
                    "{id}: the catalog takes {variables:?}, the code gives {declared:?}"
                ))
            }
            Some(_) => {}
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

#[test]
fn every_message_in_the_catalog_is_named_by_the_code() {
    let named: BTreeSet<&str> = every_label()
        .map(|label| label.id())
        .chain(every_message().map(|(id, _)| *id))
        .collect();
    let unnamed: Vec<_> = messages_in_catalog()
        .into_iter()
        .map(|(id, _)| id)
        .filter(|id| !named.contains(id))
        .collect();
    assert!(unnamed.is_empty(), "{unnamed:?}");
    assert_eq!(
        named.len(),
        every_label().count() + every_message().count(),
        "an id is declared twice in src/text"
    );
}

#[test]
fn every_label_reads_as_written() {
    use_language_on_this_thread(Some(Language::English));
    assert_eq!(TRY_AGAIN.text(), "Try again");
    assert_eq!(TODAYS_PRACTICE.text(), "Today's practice");
    let english = bundle(Language::English).expect("the catalog loads");
    for label in every_label() {
        let pattern = english
            .get_message(label.id())
            .and_then(|message| message.value());
        assert!(pattern.is_some(), "{}", label.id());
        assert!(!label.text().is_empty(), "{}", label.id());
    }
}

#[test]
fn counts_take_their_plural_and_the_regions_grouping() {
    use_language_on_this_thread(Some(Language::English));
    assert_eq!(games_count(Count(1)), "1 game");
    assert_eq!(games_count(Count(0)), "0 games");
    assert_eq!(games_count(Count(4512)), "4,512 games");
    assert_eq!(page_range(21, 40, 4512), "21–40 of 4,512 games");
    assert_eq!(days_ago(1), "1 day ago");
    assert_eq!(add_players(0), "Add players");
    assert_eq!(add_players(1), "Add 1 player");
    assert_eq!(spoken_seconds(Decimal::new(9.4, 1)), "9.4 seconds");
    assert_eq!(spoken_minutes(Decimal::new(1., 0)), "1 minute");
    assert_eq!(size_megabytes(Decimal::new(1.5, 1)), "1.5 MB");
    assert_eq!(page_your_move(PAGE_ONLINE), "Play on Lichess, your move");
}

#[test]
fn the_pseudo_locale_accents_lengthens_and_brackets_every_message() {
    use_language_on_this_thread(Some(Language::Pseudo));
    for label in every_label() {
        let english = format_in(Language::English, label.id());
        let pseudo = label.text();
        assert!(pseudo.starts_with('[') && pseudo.ends_with(']'), "{pseudo}");
        assert!(
            pseudo.chars().count() as f32 >= english.chars().count() as f32 * (1. + PSEUDO_GROWTH),
            "{english} → {pseudo}"
        );
        assert!(
            !pseudo.chars().any(|letter| letter.is_ascii_alphabetic()),
            "{pseudo}"
        );
    }
    let games = games_count(Count(4512));
    assert!(
        games.starts_with("[4,512 ") && games.ends_with(']'),
        "{games}"
    );
    use_language_on_this_thread(None);
}

fn format_in(language: Language, id: &str) -> String {
    use_language_on_this_thread(Some(language));
    let text = format(id, None);
    use_language_on_this_thread(Some(Language::Pseudo));
    text
}

#[test]
fn a_message_missing_from_the_catalog_shows_its_id() {
    use_language_on_this_thread(Some(Language::English));
    assert_eq!(format("no-such-message", None), "no-such-message");
}

fn messages_in(source: &'static str) -> Vec<(&'static str, BTreeSet<&'static str>)> {
    let Ok(parsed) = fluent_syntax::parser::parse(source) else {
        return Vec::new();
    };
    parsed
        .body
        .into_iter()
        .filter_map(|entry| match entry {
            ast::Entry::Message(message) => {
                let mut found = BTreeSet::new();
                if let Some(value) = &message.value {
                    variables_of(value, &mut found);
                }
                Some((message.id.name, found))
            }
            _ => None,
        })
        .collect()
}

#[test]
fn every_message_has_a_draft_in_every_language_with_the_same_variables() {
    let mut wrong = Vec::new();
    for language in Language::TRANSLATED {
        for area in AREAS {
            let english = messages_in(area.catalog);
            let source = area.translation(language).unwrap_or_default();
            let junk = fluent_syntax::parser::parse(source).map_or(1, |parsed| {
                parsed
                    .body
                    .iter()
                    .filter(|entry| matches!(entry, ast::Entry::Junk { .. }))
                    .count()
            });
            if junk > 0 {
                wrong.push(format!("{}: {junk} unreadable entries", language.tag()));
            }
            let translated: std::collections::HashMap<_, _> =
                messages_in(source).into_iter().collect();
            for (id, variables) in english {
                match translated.get(id) {
                    None => wrong.push(format!("{}: {id} is missing", language.tag())),
                    Some(found) if *found != variables => wrong.push(format!(
                        "{}: {id} has {found:?}, English has {variables:?}",
                        language.tag()
                    )),
                    Some(_) => {}
                }
            }
        }
    }
    assert!(
        wrong.is_empty(),
        "{} problems:\n{}",
        wrong.len(),
        wrong.join("\n")
    );
}

#[test]
fn every_draft_says_it_awaits_native_review() {
    for language in Language::TRANSLATED {
        for area in AREAS {
            let source = area.translation(language).unwrap_or_default();
            assert!(
                source.contains("awaiting native review"),
                "a {} file does not say it is a draft",
                language.tag()
            );
        }
    }
}

#[test]
fn a_message_missing_from_a_translation_falls_back_to_english() {
    use_language_on_this_thread(Some(Language::German));
    assert_eq!(format("kchess-test-missing", None), "kchess-test-missing");
    assert_eq!(PAGE_HOME.text().as_ref(), "Start");
    use_language_on_this_thread(Some(Language::Arabic));
    assert_eq!(PAGE_HOME.text().as_ref(), "الرئيسية");
    assert!(Language::Arabic.is_right_to_left());
    use_language_on_this_thread(None);
}

#[test]
fn a_language_is_read_from_a_locale_tag() {
    assert_eq!(Language::of_tag("de-AT"), Some(Language::German));
    assert_eq!(Language::of_tag("ar_EG.UTF-8"), Some(Language::Arabic));
    assert_eq!(Language::of_tag("en-US"), Some(Language::English));
    assert_eq!(Language::of_tag("pt-BR"), Some(Language::Portuguese));
    assert_eq!(Language::of_tag("nl-NL"), None);
}

fn phrases_to_say(value: &ast::Pattern<&'static str>) -> Vec<String> {
    value
        .elements
        .iter()
        .filter_map(|element| match element {
            ast::PatternElement::TextElement { value } => Some(*value),
            ast::PatternElement::Placeable { .. } => None,
        })
        .flat_map(|text| text.split('“').skip(1))
        .filter_map(|rest| rest.split_once('”'))
        .map(|(phrase, _)| phrase.to_lowercase())
        .collect()
}

#[test]
fn every_language_gives_the_english_words_that_voice_control_hears() {
    let patterns = |source: &'static str| {
        fluent_syntax::parser::parse(source)
            .expect("the catalog parses")
            .body
            .into_iter()
            .filter_map(|entry| match entry {
                ast::Entry::Message(message) => Some((message.id.name, message.value?)),
                _ => None,
            })
            .collect::<Vec<_>>()
    };
    let mut wrong = Vec::new();
    for language in Language::TRANSLATED {
        for area in AREAS {
            let translated: std::collections::HashMap<_, _> =
                patterns(area.translation(language).unwrap_or_default())
                    .into_iter()
                    .collect();
            for (id, english) in patterns(area.catalog) {
                let said = translated.get(id).map_or_else(String::new, |value| {
                    value
                        .elements
                        .iter()
                        .filter_map(|element| match element {
                            ast::PatternElement::TextElement { value } => Some(*value),
                            ast::PatternElement::Placeable { .. } => None,
                        })
                        .collect::<String>()
                        .to_lowercase()
                });
                for phrase in phrases_to_say(&english) {
                    if !said.contains(&phrase) {
                        wrong.push(format!("{}: {id} leaves out {phrase:?}", language.tag()));
                    }
                }
            }
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

#[test]
fn the_daily_ratings_of_chesscom_are_translated() {
    use kchess_contracts::types::ChesscomSpeed;
    use_language_on_this_thread(Some(Language::English));
    assert_eq!(chesscom_speed_named(ChesscomSpeed::Daily).text(), "Daily");
    assert_eq!(
        chesscom_speed_named(ChesscomSpeed::Daily960).text(),
        "Daily 960"
    );
    use_language_on_this_thread(Some(Language::German));
    assert_eq!(chesscom_speed_named(ChesscomSpeed::Daily).text(), "Täglich");
    assert_eq!(
        chesscom_speed_named(ChesscomSpeed::Daily960).text(),
        "Täglich 960"
    );
    use_language_on_this_thread(None);
}

#[test]
fn a_table_heading_is_the_translated_label_in_capitals() {
    use_language_on_this_thread(Some(Language::German));
    assert_eq!(history::RESULT.heading(), "ERGEBNIS");
    assert_eq!(SIDE_WHITE.heading(), "WEISS");
    use_language_on_this_thread(None);
}

#[test]
fn one_stored_game_is_not_said_as_games() {
    use_language_on_this_thread(Some(Language::English));
    let cleared = friends::deletes_s_stored_games_and_cached(
        "dana".to_string(),
        Count(1),
        "2 kB".to_string(),
    );
    assert!(cleared.contains("1 stored game and"), "{cleared}");
    use_language_on_this_thread(None);
}

#[test]
fn one_move_of_an_endgame_is_not_said_as_moves() {
    use_language_on_this_thread(Some(Language::English));
    assert_eq!(practice::moves(Count(1), "Ke2".to_string()), "1 move · Ke2");
    assert_eq!(
        practice::moves(Count(2), "Ke2 Kd4 Kf3".to_string()),
        "2 moves · Ke2 Kd4 Kf3"
    );
    use_language_on_this_thread(None);
}

#[test]
fn one_puzzle_run_is_not_said_as_runs() {
    use_language_on_this_thread(Some(Language::English));
    assert_eq!(puzzles::runs(Count(1)), "1 run");
    assert_eq!(puzzles::runs(Count(4512)), "4,512 runs");
    use_language_on_this_thread(None);
}

#[test]
fn one_bulk_pairing_is_not_said_as_games() {
    use_language_on_this_thread(Some(Language::English));
    assert_eq!(tournaments::scheduled_games(Count(1)), "Scheduled 1 game");
    assert_eq!(tournaments::scheduled_games(Count(2)), "Scheduled 2 games");
    use_language_on_this_thread(None);
}
