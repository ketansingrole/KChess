use std::path::Path;

use crate::members::APP_SOURCES;
use crate::util::{Result, git, root, sources_under};
use kchess_delta::notes::MAX_ITEM;

const NOT_RUST: [&str; 9] = [
    ".js",
    ".mjs",
    ".cjs",
    ".jsx",
    ".ts",
    ".tsx",
    ".mts",
    "package.json",
    "package-lock.json",
];

fn not_rust(tracked: &str) -> Vec<String> {
    tracked
        .lines()
        .filter(|path| NOT_RUST.iter().any(|end| path.ends_with(end)))
        .map(|path| {
            format!(
                "{path}: KChess is Rust alone (the app, the command line, the core and the \
                 tooling); write it in Rust, under `tooling/xtask` for a script"
            )
        })
        .collect()
}

#[test]
fn the_repository_holds_no_javascript_typescript_or_node() {
    let tracked = git(&root(), &["ls-files"], &[0]).expect("the tracked files");
    let found = not_rust(&tracked);
    assert!(found.is_empty(), "{}", found.join("\n"));
}

const GROUPS: [&str; 3] = [".added.md", ".changed.md", ".fixed.md"];

const DEVELOPER_WORDS: [&str; 22] = [
    "api",
    "apis",
    "benchmark",
    "benchmarks",
    "ci",
    "codebase",
    "crate",
    "crates",
    "enum",
    "gpui",
    "module",
    "modules",
    "pr",
    "refactor",
    "refactored",
    "regression",
    "rust",
    "struct",
    "tooling",
    "xtask",
    "pull",
    "dependency",
];

fn item_problems(name: &str, text: &str) -> Vec<String> {
    let mut found = Vec::new();
    let text = text.trim();
    if !GROUPS.iter().any(|group| name.ends_with(group)) {
        found.push(format!(
            "{name}: name it <name>.added.md (something you can do now), .changed.md (works \
             differently or better) or .fixed.md (went wrong and no longer does), with .macos, \
             .windows or .linux before it for each platform the item is only for"
        ));
    }
    if text.is_empty() {
        found.push(format!("{name}: is empty; write the item in it"));
    }
    let length = text.chars().count();
    if length > MAX_ITEM {
        found.push(format!(
            "{name}: {length} characters, over {MAX_ITEM}: one plain sentence, two at most"
        ));
    }
    let sentences = sentence_count(text);
    if sentences > 2 {
        found.push(format!("{name}: {sentences} sentences; one, two at most"));
    }
    if text.lines().count() > 1 {
        found.push(format!(
            "{name}: more than one line; write the sentence alone"
        ));
    }
    if text.starts_with(['-', '#', '*']) || text.contains("**") {
        found.push(format!(
            "{name}: no list mark, heading or bold title; the sentence alone"
        ));
    }
    if text.contains('`') {
        found.push(format!(
            "{name}: names code; say what a player sees, in the app's own words"
        ));
    }
    for word in text
        .split(|c: char| !c.is_ascii_alphanumeric())
        .map(str::to_ascii_lowercase)
    {
        if DEVELOPER_WORDS.contains(&word.as_str()) {
            found.push(format!(
                "{name}: \"{word}\" is a word for developers; say what the app or a screen now \
                 does, as you would tell a friend who plays chess"
            ));
        }
    }
    found
}

fn sentence_count(text: &str) -> usize {
    let chars: Vec<char> = text.chars().collect();
    chars
        .iter()
        .enumerate()
        .filter(|(at, c)| {
            matches!(c, '.' | '!' | '?')
                && (*at + 1 == chars.len()
                    || (chars.get(at + 1) == Some(&' ')
                        && chars.get(at + 2).is_some_and(|next| next.is_uppercase())))
        })
        .count()
}

#[test]
fn a_stop_ends_a_sentence_only_before_a_capital_or_at_the_end() {
    assert_eq!(
        sentence_count("Chess.com and lichess.org/fide games open."),
        1
    );
    assert_eq!(sentence_count("Boards flip. Clocks stay! Why? no"), 2);
    assert_eq!(sentence_count("Version 2.5 is out"), 0);
}

fn next_items(repo: &Path) -> Result<Vec<(String, String)>> {
    let mut items = Vec::new();
    for entry in std::fs::read_dir(repo.join("apps/gpui/whats-new")).map_err(|e| e.to_string())? {
        let path = entry.map_err(|e| e.to_string())?.path();
        let name = path
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_default();
        if name == "README.md" {
            continue;
        }
        items.push((
            name,
            std::fs::read_to_string(&path).map_err(|e| e.to_string())?,
        ));
    }
    items.sort();
    Ok(items)
}

#[test]
fn the_next_releases_items_are_written_for_players() {
    let items = next_items(&root()).expect("the next release's items");
    let found: Vec<String> = items
        .iter()
        .flat_map(|(name, text)| item_problems(name, text))
        .collect();
    assert!(found.is_empty(), "{}", found.join("\n"));
}

const BOILERPLATE: [&str; 6] = [
    "internet required",
    "requires an internet connection",
    "no account needed",
    "no account required",
    "works offline",
    "nothing is sent",
];

fn boilerplate(files: &[(String, String)]) -> Vec<String> {
    let mut found = Vec::new();
    for (path, text) in files {
        if crate::boundaries::is_test_file(path) {
            continue;
        }
        let literals = match string_literals(text) {
            Ok(literals) => literals,
            Err(cause) => {
                found.push(format!("{path}: not readable as Rust ({cause})"));
                continue;
            }
        };
        for literal in literals {
            let lower = literal.text.to_ascii_lowercase();
            if let Some(phrase) = BOILERPLATE.iter().find(|phrase| lower.contains(*phrase)) {
                found.push(format!(
                    "{path}:{}: shows \"{phrase}\": keep the interface quiet; show connection \
                     or account guidance only when it blocks the current action",
                    literal.line
                ));
            }
        }
    }
    found
}

fn catalog_as_literals() -> Vec<(String, String)> {
    let text = root().join("crates/kchess-ui/src/text");
    let mut paths = vec![
        root().join("crates/kchess-domain/src/said/en-GB.ftl"),
        text.join("en-GB.ftl"),
    ];
    let mut areas: Vec<_> = std::fs::read_dir(text.join("en-GB"))
        .expect("the catalog's areas")
        .filter_map(|entry| entry.ok().map(|entry| entry.path()))
        .filter(|path| path.extension().is_some_and(|extension| extension == "ftl"))
        .collect();
    areas.sort();
    paths.extend(areas);
    paths
        .into_iter()
        .map(|path| {
            let catalog = std::fs::read_to_string(&path).expect("a catalog file");
            let quoted: Vec<String> = catalog
                .lines()
                .map(|line| {
                    let value = line.split_once(" = ").map_or(line, |(_, value)| value);
                    format!("\"{}\",", value.replace('\\', "\\\\").replace('"', ""))
                })
                .collect();
            let shown = path
                .strip_prefix(root())
                .unwrap_or(&path)
                .display()
                .to_string();
            (
                shown,
                format!("const _: &[&str] = &[{}];", quoted.join("\n")),
            )
        })
        .collect()
}

#[test]
fn the_app_shows_no_boilerplate() {
    let mut files = catalog_as_literals();
    for dir in APP_SOURCES {
        sources_under(&root(), dir, &mut files).expect("the app's sources");
    }
    let found = boilerplate(&files);
    assert!(found.is_empty(), "{}", found.join("\n"));
}
const PLAYER_TEXT_BEYOND_THE_APP: [&str; 15] = [
    "crates/kchess-client/src",
    "crates/kchess-service/src",
    "crates/kchess-updater/src",
    "crates/kchess-readers/src",
    "crates/kchess-books/src",
    "crates/kchess-contracts/src",
    "crates/kchess-domain/src",
    "crates/kchess-core/src",
    "crates/kchess-core-base/src",
    "crates/kchess-core-chesscom/src",
    "crates/kchess-core-engine/src",
    "crates/kchess-core-gamedb/src",
    "crates/kchess-core-lichess/src",
    "crates/kchess-core-store/src",
    "crates/kchess-core-voice/src",
];

const AMERICAN_SPELLINGS: [(&str, &str); 14] = [
    ("color", "colour"),
    ("colors", "colours"),
    ("analyze", "analyse"),
    ("analyzed", "analysed"),
    ("analyzes", "analyses"),
    ("analyzing", "analysing"),
    ("recognize", "recognise"),
    ("recognized", "recognised"),
    ("favorite", "favourite"),
    ("behavior", "behaviour"),
    ("center", "centre"),
    ("canceled", "cancelled"),
    ("organize", "organise"),
    ("organized", "organised"),
];

const ONE_NAME_PER_ACTION: [(&str, &str); 8] = [
    ("View all", "Show all"),
    ("See all", "Show all"),
    ("See more", "Show more"),
    ("Load more", "Show more"),
    ("Show fewer", "Show less"),
    ("More", "Show more, or More actions on a menu"),
    ("Less", "Show less"),
    ("Retry", "Try again"),
];

fn settings_section_labels(view_preferences_rs: &str) -> Vec<String> {
    view_preferences_rs
        .lines()
        .skip_while(|line| !line.starts_with("union!(SettingsSection {"))
        .skip(1)
        .take_while(|line| !line.starts_with("});"))
        .filter_map(|line| {
            let (_, label) = line.split_once("= \"")?;
            Some(label.split('"').next().unwrap_or_default().to_string())
        })
        .collect()
}

fn reads_as_prose(literal: &str) -> bool {
    let mut chars = literal.chars();
    matches!(
        (chars.next(), chars.next()),
        (Some(first), Some(second)) if first.is_uppercase() && second.is_lowercase()
    ) && literal.contains(' ')
}

fn without_placeholders(literal: &str) -> String {
    let mut depth = 0usize;
    literal
        .chars()
        .filter(|c| match c {
            '{' => {
                depth += 1;
                false
            }
            '}' => {
                depth = depth.saturating_sub(1);
                false
            }
            _ => depth == 0,
        })
        .collect()
}

struct Literal {
    line: usize,
    text: String,
    core_error: bool,
}

#[derive(Default)]
struct Literals {
    found: Vec<Literal>,
    consts: Vec<(String, usize, String)>,
    core_error_consts: Vec<String>,
    core_error_said: Vec<(usize, String)>,
}

impl Literals {
    fn push(&mut self, lit: &syn::LitStr, core_error: bool) {
        self.found.push(Literal {
            line: lit.span().start().line,
            text: lit.value(),
            core_error,
        });
    }

    fn tokens(&mut self, tokens: proc_macro2::TokenStream) {
        let mut attribute = false;
        let mut path: Vec<String> = Vec::new();
        for token in tokens {
            let after_hash = std::mem::take(&mut attribute);
            let called = path.ends_with(&["CoreError".to_string(), "new".to_string()]);
            match &token {
                proc_macro2::TokenTree::Ident(ident) => path.push(ident.to_string()),
                proc_macro2::TokenTree::Punct(punct) if punct.as_char() == ':' => {}
                _ => path.clear(),
            }
            match token {
                proc_macro2::TokenTree::Punct(punct) if punct.as_char() == '#' => attribute = true,
                proc_macro2::TokenTree::Group(group)
                    if after_hash && group.delimiter() == proc_macro2::Delimiter::Bracket => {}
                proc_macro2::TokenTree::Literal(literal) => {
                    if let Ok(lit) = syn::parse_str::<syn::LitStr>(&literal.to_string()) {
                        self.found.push(Literal {
                            line: literal.span().start().line,
                            text: lit.value(),
                            core_error: false,
                        });
                    }
                }
                proc_macro2::TokenTree::Group(group) => {
                    let before = self.found.len();
                    self.tokens(group.stream());
                    let first_is_text = matches!(
                        group.stream().into_iter().next(),
                        Some(proc_macro2::TokenTree::Literal(_))
                    );
                    if called
                        && first_is_text
                        && group.delimiter() == proc_macro2::Delimiter::Parenthesis
                        && let Some(first) = self.found.get_mut(before)
                    {
                        first.core_error = true;
                    }
                }
                _ => {}
            }
        }
    }
}

fn is_core_error_new(func: &syn::Expr) -> bool {
    let syn::Expr::Path(path) = func else {
        return false;
    };
    let names: Vec<String> = path
        .path
        .segments
        .iter()
        .map(|segment| segment.ident.to_string())
        .collect();
    names.ends_with(&["CoreError".to_string(), "new".to_string()])
}

impl<'ast> syn::visit::Visit<'ast> for Literals {
    fn visit_attribute(&mut self, _: &'ast syn::Attribute) {}

    fn visit_item_mod(&mut self, item: &'ast syn::ItemMod) {
        if !only_in_tests(&item.attrs) {
            syn::visit::visit_item_mod(self, item);
        }
    }

    fn visit_item_fn(&mut self, item: &'ast syn::ItemFn) {
        if !only_in_tests(&item.attrs) {
            syn::visit::visit_item_fn(self, item);
        }
    }

    fn visit_lit_str(&mut self, lit: &'ast syn::LitStr) {
        self.push(lit, false);
    }

    fn visit_macro(&mut self, mac: &'ast syn::Macro) {
        self.tokens(mac.tokens.clone());
    }

    fn visit_item_const(&mut self, item: &'ast syn::ItemConst) {
        if let syn::Expr::Lit(syn::ExprLit {
            lit: syn::Lit::Str(lit),
            ..
        }) = &*item.expr
        {
            self.consts
                .push((item.ident.to_string(), lit.span().start().line, lit.value()));
        }
        syn::visit::visit_item_const(self, item);
    }

    fn visit_expr_call(&mut self, call: &'ast syn::ExprCall) {
        if is_core_error_new(&call.func) {
            match call.args.first() {
                Some(syn::Expr::Lit(syn::ExprLit {
                    lit: syn::Lit::Str(lit),
                    ..
                })) => {
                    self.push(lit, true);
                    for arg in call.args.iter().skip(1) {
                        self.visit_expr(arg);
                    }
                    return;
                }
                Some(syn::Expr::Macro(mac)) => {
                    let before = self.found.len();
                    self.tokens(mac.mac.tokens.clone());
                    if let Some(first) = self.found.get_mut(before) {
                        first.core_error = true;
                    }
                    return;
                }
                Some(syn::Expr::Path(path)) => {
                    if let Some(name) = path.path.get_ident() {
                        self.core_error_consts.push(name.to_string());
                    }
                    let segments: Vec<String> = path
                        .path
                        .segments
                        .iter()
                        .map(|segment| segment.ident.to_string())
                        .collect();
                    if let [.., module, name] = segments.as_slice()
                        && module == "said"
                    {
                        let line = path
                            .path
                            .segments
                            .last()
                            .map_or(0, |segment| segment.ident.span().start().line);
                        self.core_error_said.push((line, name.clone()));
                    }
                }
                _ => {}
            }
        }
        syn::visit::visit_expr_call(self, call);
    }
}

fn said_english() -> &'static std::collections::HashMap<String, String> {
    static ENGLISH: std::sync::OnceLock<std::collections::HashMap<String, String>> =
        std::sync::OnceLock::new();
    ENGLISH.get_or_init(read_said_english)
}

fn read_said_english() -> std::collections::HashMap<String, String> {
    let said = root().join("crates/kchess-domain/src/said");
    let words = std::fs::read_to_string(said.join("words.rs")).expect("the core's message names");
    let catalog = std::fs::read_to_string(said.join("en-GB.ftl")).expect("the core's catalog");
    let english: std::collections::HashMap<&str, &str> = catalog
        .lines()
        .filter_map(|line| line.split_once(" = "))
        .collect();
    words
        .lines()
        .filter_map(|line| {
            let (name, id) = line.trim().strip_prefix("const ")?.split_once(" = \"")?;
            let text = english.get(id.trim_end_matches("\";"))?;
            Some((name.to_string(), text.to_string()))
        })
        .collect()
}

fn string_literals(text: &str) -> std::result::Result<Vec<Literal>, String> {
    let file = syn::parse_file(text).map_err(|cause| cause.to_string())?;
    let mut literals = Literals::default();
    syn::visit::Visit::visit_file(&mut literals, &file);
    let english = said_english();
    for (line, name) in std::mem::take(&mut literals.core_error_said) {
        if let Some(text) = english.get(&name) {
            literals.found.push(Literal {
                line,
                text: text.clone(),
                core_error: true,
            });
        }
    }
    for (name, line, text) in std::mem::take(&mut literals.consts) {
        if literals.core_error_consts.contains(&name)
            && let Some(literal) = literals
                .found
                .iter_mut()
                .find(|literal| literal.line == line && literal.text == text)
        {
            literal.core_error = true;
        }
    }
    Ok(literals.found)
}

fn only_in_tests(attrs: &[syn::Attribute]) -> bool {
    attrs.iter().any(|attr| {
        attr.path().is_ident("cfg")
            && attr
                .parse_args::<syn::Ident>()
                .is_ok_and(|cfg| cfg == "test")
    })
}

fn bare_could_not(message: &str) -> bool {
    let message = message.trim();
    message.starts_with("Could not")
        && ![": ", ". ", "; ", " because ", " \u{2014} "]
            .iter()
            .any(|clause| message.trim_end_matches('.').contains(clause))
}

fn inconsistent_wording(files: &[(String, String)], sections: &[String]) -> Vec<String> {
    let mut found = Vec::new();
    for (path, text) in files {
        if crate::boundaries::is_test_file(path) {
            continue;
        }
        let literals = match string_literals(text) {
            Ok(literals) => literals,
            Err(cause) => {
                found.push(format!("{path}: not readable as Rust ({cause})"));
                continue;
            }
        };
        for literal in literals {
            let at = format!("{path}:{}", literal.line);
            let literal_text = literal.text.as_str();
            if literal.core_error && bare_could_not(literal_text) {
                found.push(format!(
                    "{at}: \"{literal_text}\" says what failed but not why or what to do: add the \
                     cause or the next step (\"Could not reach Lichess. Check your connection, \
                     then try again.\"), or build it with `CoreError::caused_by`"
                ));
            }
            if let Some((_, instead)) = ONE_NAME_PER_ACTION
                .iter()
                .find(|(other, _)| *other == literal_text)
            {
                found.push(format!(
                    "{at}: \"{literal_text}\": KChess names this action \"{instead}\" everywhere"
                ));
            }
            for line in literal_text.lines() {
                found.extend(wording_of(&at, line, sections));
            }
        }
    }
    found
}

fn wording_of(at: &str, literal: &str, sections: &[String]) -> Vec<String> {
    let mut found = Vec::new();
    if literal.contains('\u{2019}') {
        found.push(format!(
            "{at}: a curly apostrophe: KChess writes the straight one (')"
        ));
    }
    if literal.contains("ouldn't") {
        found.push(format!(
            "{at}: \"Couldn't\": KChess writes \"Could not\", as its other messages do"
        ));
    }
    if literal.contains("idn't") {
        found.push(format!(
            "{at}: \"Didn't\": KChess writes \"Did not\", as it writes \"Could not\""
        ));
    }
    if literal.contains("Settings \u{2192}") || literal.contains("Settings >") {
        found.push(format!(
            "{at}: a path in Settings is written with \u{203a}: \"Settings \u{203a} Accounts\""
        ));
    }
    for path_rest in literal
        .match_indices("Settings \u{203a} ")
        .map(|(start, _)| &literal[start + "Settings \u{203a} ".len()..])
    {
        if !path_rest.starts_with('{')
            && !sections
                .iter()
                .any(|label| path_rest.starts_with(label.as_str()))
        {
            found.push(format!(
                "{at}: \"Settings \u{203a} {path_rest}\" names no section of Settings; use one of \
                 {sections:?}"
            ));
        }
    }
    if literal.contains("Avg.") {
        found.push(format!("{at}: \"Avg.\": spell out \"Average\""));
    }
    if reads_as_prose(literal) {
        for word in without_placeholders(literal)
            .split(|c: char| !c.is_ascii_alphabetic())
            .map(str::to_ascii_lowercase)
        {
            if let Some((american, british)) = AMERICAN_SPELLINGS
                .iter()
                .find(|(american, _)| *american == word)
            {
                found.push(format!(
                    "{at}: \"{american}\": KChess spells it the British way, \"{british}\""
                ));
            }
        }
    }
    found
}

fn settings_sections_rs() -> String {
    std::fs::read_to_string(root().join("crates/kchess-contracts/src/types/view_preferences.rs"))
        .expect("Settings' sections")
}

#[test]
fn the_app_writes_one_way() {
    let mut files = catalog_as_literals();
    for dir in APP_SOURCES.iter().chain(&PLAYER_TEXT_BEYOND_THE_APP) {
        sources_under(&root(), dir, &mut files).expect("the sources");
    }
    let found = inconsistent_wording(&files, &settings_section_labels(&settings_sections_rs()));
    assert!(found.is_empty(), "{}", found.join("\n"));
}

#[test]
fn settings_sections_are_read_from_their_labels() {
    let labels = settings_section_labels(&settings_sections_rs());
    assert!(labels.contains(&"Chess engine".to_string()), "{labels:?}");
    assert!(labels.contains(&"Accounts".to_string()), "{labels:?}");
}

#[test]
fn inconsistent_wording_is_found_in_text_but_not_in_tests() {
    let sections = vec!["Accounts".to_string(), "Chess engine".to_string()];
    let file = |text: &str| {
        (
            "crates/kchess-page-a/src/a.rs".to_string(),
            format!("fn f() {{\n    {text}\n}}\n"),
        )
    };
    let lines = [
        "let a = \"Voice input isn\u{2019}t ready.\";",
        "let a = \"Couldn't reach Lichess.\";",
        "let a = \"Reconnect in Settings \u{2192} Accounts.\";",
        "let a = \"Reconnect in Settings \u{203a} My accounts.\";",
        "let a = \"Avg. accuracy\";",
        "let a = \"Edit its colors here.\";",
        "button.label(\"View all\")",
        "button.label(\"Retry\")",
        "let a = \"Did not catch that. Didn't you say?\";",
        "let a = format!(\"Reconnect in \\\n Settings \u{2192} Accounts.\");",
        "let a = CoreError::new(\"Could not reach Lichess.\");",
        "let a = CoreError::new(format!(\"Could not read {name}.\"));",
        "let a = CoreError::new(kchess_contracts::said::COULD_NOT_SAVE_THE_GAME);",
    ];
    for line in lines {
        assert_eq!(
            inconsistent_wording(&[file(line)], &sections).len(),
            1,
            "{line}"
        );
    }
    let fine = [
        "let a = \"Reconnect in Settings \u{203a} Accounts.\";",
        "let a = \"Could not reach Lichess.\";",
        "let a = json!({ \"color\": color });",
        "let a = \"SELECT color FROM games\";",
        "let a = \"Edit its colours here.\";",
        "let a = format!(\"Find the move for {color}\");",
        "button.label(\"Show all\")",
        "button.label(\"More filters\")",
        "let a = CoreError::new(\"Could not reach Lichess. Check your connection.\");",
        "let a = CoreError::caused_by(\"Could not save the game.\", cause);",
        "let a = CoreError::caused_by(kchess_contracts::said::COULD_NOT_SAVE_THE_GAME, cause);",
        "let a = CoreError::new(\"Could not read {name}: it is empty.\");",
    ];
    for line in fine {
        assert_eq!(
            inconsistent_wording(&[file(line)], &sections),
            Vec::<String>::new(),
            "{line}"
        );
    }
    let test = (
        "crates/kchess-page-a/src/tests/a.rs".to_string(),
        file(lines[1]).1,
    );
    assert!(inconsistent_wording(&[test], &sections).is_empty());
    let named = (
        "crates/kchess-core/src/a.rs".to_string(),
        "const WHY: &str = \"Could not save the game.\";\nfn f() { CoreError::new(WHY); }\n"
            .to_string(),
    );
    assert_eq!(inconsistent_wording(&[named], &sections).len(), 1);
}
