use super::*;

const WORDING_FIELDS: [&str; 18] = [
    "message",
    "messages",
    "error",
    "errors",
    "problem",
    "problems",
    "reason",
    "reasons",
    "text",
    "detail",
    "status",
    "hint",
    "explanation",
    "body",
    "warning",
    "notice",
    "why",
    "summary",
];

const DATA_FIELDS: [(&str, &str, &str); 18] = [
    ("types/teams.rs", "TeamJoinRequest", "message"),
    ("types/teams.rs", "TeamUpdate", "text"),
    ("types/lookups.rs", "DescriptionBlock", "text"),
    ("types/players.rs", "PlayerNote", "text"),
    ("types/notifications.rs", "NotificationInputFields", "body"),
    ("types/notifications.rs", "NotificationEntry", "body"),
    ("types/broadcasts.rs", "BroadcastPushed", "errors"),
    ("types/tournaments.rs", "NewBulkPairingFields", "message"),
    ("types/settings.rs", "ThemePalette", "text"),
    ("types/settings.rs", "ThemePalette", "text_muted"),
    ("types/settings.rs", "ThemePalette", "warning"),
    ("types/settings.rs", "ThemePalette", "error"),
    ("types/online.rs", "ChatLine", "text"),
    ("types/watch.rs", "LiveStreamer", "status"),
    ("voice.rs", "Utterance", "text"),
    ("error.rs", "CoreError", "message"),
    ("error.rs", "CoreError", "detail"),
    ("check/decoder.rs", "Error", "message"),
];

fn data_written_here(files: &[(String, String)]) -> Vec<String> {
    let mut found = Vec::new();
    for (path, text) in files.iter().filter(|(path, _)| !is_test_file(path)) {
        let text = shipped(text);
        for (at, _) in text.match_indices("Said::data(") {
            let given = text[at + "Said::data(".len()..].trim_start();
            let written = [
                "\"",
                "r\"",
                "r#\"",
                "format!(",
                "&format!(",
                "String::from(\"",
            ]
            .iter()
            .any(|start| given.starts_with(start));
            if written {
                let line = text[..at].matches('\n').count() + 1;
                found.push(format!("{path}:{line}"));
            }
        }
    }
    found
}

fn declared(line: &str) -> Option<&str> {
    let (_, name) = line
        .split_once("struct ")
        .or_else(|| line.split_once("enum "))?;
    let visible = line.starts_with("pub") || line.starts_with("struct") || line.starts_with("enum");
    visible.then(|| {
        name.split(|c: char| !c.is_alphanumeric() && c != '_')
            .next()
            .unwrap_or_default()
    })
}

fn wording_fields(path: &str, text: &str) -> Vec<(String, String)> {
    let mut fields = Vec::new();
    let mut owner = String::new();
    for line in shipped(text).lines() {
        let line = line.trim();
        if let Some(name) = declared(line) {
            owner = name.to_string();
            continue;
        }
        let Some((name, kind)) = line
            .strip_prefix("pub ")
            .and_then(|field| field.split_once(':'))
        else {
            continue;
        };
        let worded = WORDING_FIELDS
            .iter()
            .any(|wording| name == *wording || name.starts_with(&format!("{wording}_")));
        if worded && kind.contains("String") && !kind.contains("Said") {
            fields.push((format!("{path}: {owner}.{name}"), owner.clone()));
        }
    }
    fields
}

fn player_text_fields(files: &[(String, String)]) -> Vec<String> {
    let mut found = Vec::new();
    for (path, text) in files.iter().filter(|(path, _)| !is_test_file(path)) {
        let Some(within) = path.strip_prefix("crates/kchess-contracts/src/") else {
            continue;
        };
        for (field, owner) in wording_fields(within, text) {
            let name = field.rsplit('.').next().unwrap_or_default();
            let data = DATA_FIELDS.iter().any(|(file, data_owner, data_name)| {
                *file == within && *data_owner == owner && *data_name == name
            });
            if !data {
                found.push(format!("crates/kchess-contracts/src/{field}"));
            }
        }
    }
    found
}

fn core_side_sources() -> Vec<(String, String)> {
    let repo = root();
    let mut files = Vec::new();
    for dir in crate::members::core_side_sources() {
        sources_under(&repo, dir, &mut files).unwrap();
    }
    files
}

#[test]
fn the_core_writes_no_player_text_as_data() {
    let found = data_written_here(&core_side_sources());
    assert!(
        found.is_empty(),
        "the core writes words a player reads as data; give them a message id in \
         crates/kchess-domain/src/said (en-GB, de and ar) and send the Said: {found:?}"
    );
}

#[test]
fn every_data_field_is_still_a_contract_string() {
    let files = core_side_sources();
    let fields: Vec<(String, String)> = files
        .iter()
        .filter_map(|(path, text)| {
            let within = path.strip_prefix("crates/kchess-contracts/src/")?;
            Some(wording_fields(within, text))
        })
        .flatten()
        .collect();
    let stale: Vec<_> = DATA_FIELDS
        .iter()
        .filter(|(file, owner, name)| {
            !fields
                .iter()
                .any(|(field, _)| *field == format!("{file}: {owner}.{name}"))
        })
        .collect();
    assert!(
        stale.is_empty(),
        "DATA_FIELDS names fields that are gone or no longer Strings; remove them: {stale:?}"
    );
}

#[test]
fn the_contracts_carry_player_words_as_message_ids() {
    let found = player_text_fields(&core_side_sources());
    assert!(
        found.is_empty(),
        "a contract field carries words for players as a String; make it a Said, or, when it \
         holds data (Lichess's own text, a player's words), add it to DATA_FIELDS in \
         tooling/xtask/src/boundaries/messages.rs: {found:?}"
    );
}

#[test]
fn data_is_told_apart_from_words_written_in_the_core() {
    let files = [(
        "crates/kchess-core/src/x.rs".to_string(),
        [
            "fn a() { Said::data(\"Could not save.\") }",
            "fn b() { Said::data(format!(\"{name} failed\")) }",
            "fn c() { Said::data(cause.to_string()) }",
            "fn d() { Said::data(lichess_reason) }",
        ]
        .join("\n"),
    )];
    assert_eq!(
        data_written_here(&files),
        [
            "crates/kchess-core/src/x.rs:1",
            "crates/kchess-core/src/x.rs:2"
        ]
    );
    let fields = wording_fields(
        "types/x.rs",
        "pub(crate) struct Lobby {\n    pub message: Option<String>,\n    pub said: Said,\n    \
         pub error_text: Option<Said>,\n    pub name: String,\n}",
    );
    assert_eq!(
        fields,
        [("types/x.rs: Lobby.message".to_string(), "Lobby".to_string())]
    );
}

const DOMAIN_DATA: [(&str, &str); 29] = [
    ("coach.rs", "You are a chess coach explaining a position"),
    ("coach.rs", "You are a chess coach giving a hint"),
    ("coach.rs", "It ends in checkmate."),
    ("coach.rs", "Material won: {}."),
    ("coach.rs", "Position (FEN): {fen}\\nMove played: {}\\n"),
    ("coach.rs", "The opponent's best reply line"),
    ("coach.rs", "The better line for the player"),
    ("coach.rs", "The move allows forced mate in {moves}.\\n"),
    ("coach.rs", "The move missed forced mate in {moves}.\\n"),
    ("coach.rs", "Explain what the player missed, why it matters"),
    ("coach.rs", "Position (FEN): {fen}\\nThe idea: {}\\n"),
    (
        "coach.rs",
        "Position (FEN): {fen}\\n{}Explain why this solution works.",
    ),
    ("coach.rs", "The solution"),
    ("coach.rs", "Explain why the move played fails"),
    ("coach.rs", "The better line"),
    ("variant.rs", "King of the Hill"),
    ("variant.rs", "Racing Kings"),
    ("refusal.rs", "Invalid lesson position."),
    ("training/lessons.rs", "The basics"),
    ("training/lessons.rs", "Advanced tactics"),
    ("training/lessons.rs", "Pawn endgames"),
    ("training/lessons.rs", "Rook endgames"),
    ("training/endgames.rs", "Basic mates"),
    ("training/endgames.rs", "Pawn endings"),
    ("training/endgames.rs", "Rook endings"),
    ("refusal.rs", "Invalid drill position."),
    ("games/local.rs", "Over the board (KChess)"),
    ("games/human.rs", "Players rated {band}"),
    ("games/computer.rs", "Computer game (KChess)"),
];

fn string_literals(text: &str) -> Vec<(usize, String)> {
    let bytes = text.as_bytes();
    let mut found = Vec::new();
    let mut at = 0;
    let mut line = 1;
    while at < bytes.len() {
        let rest = &text[at..];
        if bytes[at] == b'\n' {
            line += 1;
            at += 1;
        } else if rest.starts_with("//") {
            at += rest.find('\n').unwrap_or(rest.len());
        } else if bytes[at] == b'\'' {
            let quoted = rest
                .char_indices()
                .skip(1)
                .take(3)
                .find(|(_, c)| *c == '\'');
            at += match quoted {
                Some((end, _)) if !rest[1..end].is_empty() => end + 1,
                _ => 1,
            };
        } else if let Some(hashes) = raw_start(text, at) {
            let open = 2 + hashes;
            let close = format!("\"{}", "#".repeat(hashes));
            let length = rest[open..].find(&close).unwrap_or(rest.len() - open);
            let literal = &rest[open..open + length];
            found.push((line, literal.to_string()));
            line += literal.matches('\n').count();
            at += open + length + close.len();
        } else if bytes[at] == b'"' {
            let mut end = 1;
            while end < rest.len() && rest.as_bytes()[end] != b'"' {
                end += if rest.as_bytes()[end] == b'\\' { 2 } else { 1 };
            }
            let literal = &rest[1..end.min(rest.len())];
            found.push((line, literal.to_string()));
            line += literal.matches('\n').count();
            at += end + 1;
        } else {
            at += rest.chars().next().map_or(1, char::len_utf8);
        }
    }
    found
}

fn raw_start(text: &str, at: usize) -> Option<usize> {
    let rest = text[at..].strip_prefix('r')?;
    let joined = text[..at]
        .chars()
        .next_back()
        .is_some_and(|c| c.is_alphanumeric() || c == '_');
    let hashes = rest.len() - rest.trim_start_matches('#').len();
    (!joined && rest[hashes..].starts_with('"')).then_some(hashes)
}

fn reads_as_a_sentence(literal: &str) -> bool {
    let mut words = literal.splitn(2, [' ', ',']);
    let first = words.next().unwrap_or_default();
    let capitalised = first.chars().next().is_some_and(|c| c.is_ascii_uppercase())
        && first
            .chars()
            .skip(1)
            .all(|c| c.is_ascii_lowercase() || c == '\'');
    capitalised
        && words
            .next()
            .is_some_and(|rest| rest.chars().any(|c| c.is_ascii_lowercase()))
}

fn sentences_in(files: &[(String, String)], under: &str) -> Vec<(String, usize, String)> {
    let mut found = Vec::new();
    for (path, text) in files.iter().filter(|(path, _)| !is_test_file(path)) {
        let Some(within) = path.strip_prefix(under) else {
            continue;
        };
        if within.starts_with("said/") {
            continue;
        }
        let code = shipped(text);
        for (line, literal) in string_literals(code) {
            let documented = code
                .lines()
                .nth(line - 1)
                .is_some_and(|written| written.contains(&format!("doc = \"{literal}")));
            if reads_as_a_sentence(&literal) && !documented {
                found.push((within.to_string(), line, literal));
            }
        }
    }
    found
}

fn domain_sentences(files: &[(String, String)]) -> Vec<(String, usize, String)> {
    sentences_in(files, "crates/kchess-domain/src/")
}

fn check_sentences() -> Vec<(String, usize, String)> {
    let repo = root();
    let mut files = Vec::new();
    sources_under(&repo, "crates/kchess-contracts/src/check", &mut files).unwrap();
    let check = "crates/kchess-contracts/src/check.rs";
    let text = std::fs::read_to_string(repo.join(check)).unwrap();
    files.push((check.to_string(), text));
    sentences_in(&files, "crates/kchess-contracts/src/")
}

fn domain_sources() -> Vec<(String, String)> {
    let mut files = Vec::new();
    sources_under(&root(), "crates/kchess-domain/src", &mut files).unwrap();
    files
}

fn is_domain_data(path: &str, literal: &str) -> bool {
    DOMAIN_DATA
        .iter()
        .any(|(file, start)| *file == path && literal.starts_with(start))
}

#[test]
fn the_domain_writes_no_sentence_for_players() {
    let found: Vec<String> = domain_sentences(&domain_sources())
        .into_iter()
        .filter(|(path, _, literal)| !is_domain_data(path, literal))
        .map(|(path, line, literal)| format!("crates/kchess-domain/src/{path}:{line}: {literal}"))
        .collect();
    assert!(
        found.is_empty(),
        "kchess-domain writes a sentence a player reads; give it a message id in \
         crates/kchess-domain/src/said (en-GB, de and ar) and return the Said, or, when it is \
         data (a PGN name, a language model's prompt, a log line), add it to DOMAIN_DATA in \
         tooling/xtask/src/boundaries/messages.rs: {found:?}"
    );
}

#[test]
fn every_domain_data_entry_is_still_written() {
    let found = domain_sentences(&domain_sources());
    let stale: Vec<_> = DOMAIN_DATA
        .iter()
        .filter(|(file, start)| {
            !found
                .iter()
                .any(|(path, _, literal)| path == file && literal.starts_with(start))
        })
        .collect();
    assert!(
        stale.is_empty(),
        "DOMAIN_DATA names text kchess-domain no longer writes; remove it: {stale:?}"
    );
}

#[test]
fn a_sentence_is_told_apart_from_keys_names_and_documentation() {
    let text = [
        "const A: &str = \"Could not save the game.\";",
        "const B: &str = \"wins-let-go\";",
        "const C: &str = \"Stockfish\";",
        "const D: char = '\"';",
        "crate::wire_enum!(#[doc = \"Which color the challenger requests.\"] Color, COLORS {});",
        "const E: &str = r#\"Your move, \"now\"\"#;",
        "fn f() { g(\"[Event \\\"x\\\"]\") }",
    ]
    .join("\n");
    let found = domain_sentences(&[("crates/kchess-domain/src/x.rs".to_string(), text)]);
    assert_eq!(
        found,
        [
            (
                "x.rs".to_string(),
                1,
                "Could not save the game.".to_string()
            ),
            ("x.rs".to_string(), 6, "Your move, \"now\"".to_string()),
        ]
    );
}

#[test]
fn the_argument_checks_refuse_with_message_ids() {
    let found: Vec<String> = check_sentences()
        .into_iter()
        .map(|(path, line, literal)| {
            format!("crates/kchess-contracts/src/{path}:{line}: {literal}")
        })
        .collect();
    assert!(
        found.is_empty(),
        "an argument check writes a sentence a player reads; give it a message id in \
         crates/kchess-domain/src/said (en-GB, de and ar) and refuse with the Said: {found:?}"
    );
}
