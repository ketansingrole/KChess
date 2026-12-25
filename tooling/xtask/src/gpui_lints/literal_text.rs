use std::collections::HashSet;

use syn::visit::{self, Visit};

use super::{Finding, line, macro_exprs};

pub(super) const LINT: &str = "literal_text";

pub(crate) const MIGRATED: [&str; 29] = [
    "crates/kchess-page-home/src/",
    "apps/gpui/src/",
    "crates/kchess-page-analysis/src/",
    "crates/kchess-page-computer/src/",
    "crates/kchess-page-local/src/",
    "crates/kchess-page-books/src/",
    "crates/kchess-page-openings/src/",
    "crates/kchess-page-editor/src/",
    "crates/kchess-page-puzzles/src/",
    "crates/kchess-page-practice/src/",
    "crates/kchess-page-settings/src/",
    "crates/kchess-page-studies/src/",
    "crates/kchess-page-history/src/",
    "crates/kchess-page-database/src/",
    "crates/kchess-page-online/src/",
    "crates/kchess-page-tournaments/src/",
    "crates/kchess-page-watch/src/",
    "crates/kchess-page-insights/src/",
    "crates/kchess-page-friends/src/",
    "crates/kchess-page-players/src/",
    "crates/kchess-page-teams/src/",
    "crates/kchess-ui-board/src/",
    "crates/kchess-ui-data/src/",
    "crates/kchess-ui-explorer/src/",
    "crates/kchess-ui-audio/src/",
    "crates/kchess-ui-app/src/",
    "crates/kchess-ui-nav/src/",
    "crates/kchess-ui-reader/src/",
    "crates/kchess-ui/src/",
];

const DEVELOPER_GALLERY: &str = "crates/kchess-ui/src/gallery.rs";

const SINKS: [&str; 15] = [
    "child",
    "label",
    "accessibility_label",
    "aria_label",
    "aria_value",
    "tooltip",
    "tooltip_with_action",
    "heading",
    "hint",
    "caption",
    "badge",
    "spoken",
    "spoken_heading",
    "empty_state",
    "trailing_icon",
];

const QUIET_MACROS: [&str; 26] = [
    "panic",
    "eprintln",
    "println",
    "eprint",
    "print",
    "unreachable",
    "todo",
    "unimplemented",
    "assert",
    "assert_eq",
    "assert_ne",
    "debug_assert",
    "debug_assert_eq",
    "debug_assert_ne",
    "include_str",
    "include_bytes",
    "env",
    "concat",
    "cfg",
    "matches",
    "stringify",
    "error",
    "warn",
    "info",
    "debug",
    "trace",
];

const DATA_FIELDS: [&str; 7] = ["keywords", "pgn", "fen", "players", "san", "uci", "url"];

const ABBREVIATIONS: [&str; 4] = ["ECO", "FEN", "FIDE", "PGN"];
const QUIET_METHODS: [&str; 16] = [
    "expect",
    "context",
    "with_context",
    "warn_on_err",
    "font_family",
    "key_context",
    "header",
    "set_header",
    "tag",
    "strip_prefix",
    "strip_suffix",
    "starts_with",
    "ends_with",
    "eq_ignore_ascii_case",
    "keywords",
    "get_string",
];

pub(crate) fn migrated(path: &str) -> bool {
    MIGRATED.iter().any(|prefix| path.starts_with(prefix)) && !supports_tests(path)
}

pub(crate) fn applies_to(path: &str) -> bool {
    migrated(path) && path != DEVELOPER_GALLERY
}

fn supports_tests(path: &str) -> bool {
    path.ends_with("_tests.rs")
        || path.contains("/page_tests/")
        || path.ends_with("/testing.rs")
        || path.contains("/testing/")
        || path.ends_with("/test_app.rs")
}

pub(super) fn found(file: &syn::File) -> Vec<Finding> {
    let mut read = LiteralText::default();
    read.visit_file(file);
    read.found
}

pub(crate) fn is_text(value: &str, in_sink: bool) -> bool {
    let bare = without_placeholders(value);
    let words: Vec<&str> = bare
        .split(|letter: char| !letter.is_ascii_alphabetic())
        .filter(|word| word.len() >= 2)
        .collect();
    if words.is_empty()
        || (is_constant_name(&bare) && (!in_sink || ABBREVIATIONS.contains(&bare.as_str())))
        || is_code_name(&bare)
    {
        return false;
    }
    in_sink
        || bare.contains(char::is_whitespace)
        || words
            .iter()
            .any(|word| word.chars().any(|letter| letter.is_ascii_uppercase()))
}

fn is_pgn(text: &str) -> bool {
    text.trim_start().starts_with('[') && text.contains("\"]")
}

fn is_position(text: &str) -> bool {
    text.split_whitespace().next().is_some_and(|board| {
        board.matches('/').count() == 7
            && board
                .chars()
                .all(|letter| letter == '/' || "pnbrqkPNBRQK12345678".contains(letter))
    })
}

fn is_markup(text: &str) -> bool {
    text.trim_start().starts_with('<') && text.trim_end().ends_with('>')
}

fn is_windows_path(text: &str) -> bool {
    text.contains('\\') && !text.contains(['\n', '\r'])
}

fn is_http_request(text: &str) -> bool {
    text.lines()
        .next()
        .is_some_and(|first| first.contains(" HTTP/1."))
}

fn is_code_name(text: &str) -> bool {
    if is_position(text)
        || is_pgn(text)
        || is_markup(text)
        || is_windows_path(text)
        || is_http_request(text)
    {
        return true;
    }
    if text.contains(char::is_whitespace) {
        return false;
    }
    if text.starts_with('!') {
        return true;
    }
    let letters: Vec<char> = text.chars().collect();
    let hump = letters
        .windows(2)
        .any(|pair| pair[0].is_ascii_lowercase() && pair[1].is_ascii_uppercase());
    let id = letters.first().is_some_and(char::is_ascii_lowercase) && text.contains('-');
    let file = text.rsplit_once('.').is_some_and(|(stem, extension)| {
        !stem.is_empty()
            && (2..=4).contains(&extension.len())
            && extension
                .chars()
                .all(|letter| letter.is_ascii_alphanumeric())
    });
    hump || id || file || text.contains(['/', '\\', '=', '_', ':', '[', ']'])
}

fn is_constant_name(text: &str) -> bool {
    text.chars()
        .all(|letter| letter.is_ascii_uppercase() || letter.is_ascii_digit() || letter == '_')
}

fn without_placeholders(value: &str) -> String {
    let mut bare = String::with_capacity(value.len());
    let mut letters = value.chars().peekable();
    while let Some(letter) = letters.next() {
        match letter {
            '{' if letters.peek() == Some(&'{') => {
                letters.next();
                bare.push('{');
            }
            '{' => {
                for inside in letters.by_ref() {
                    if inside == '}' {
                        break;
                    }
                }
            }
            _ => bare.push(letter),
        }
    }
    bare
}

fn is_icon_name(expr: &syn::Expr) -> bool {
    matches!(
        expr,
        syn::Expr::Lit(syn::ExprLit {
            lit: syn::Lit::Str(literal),
            ..
        }) if literal.value().chars().all(|letter| {
            letter.is_ascii_lowercase() || letter.is_ascii_digit() || letter == '-'
        }) && !literal.value().is_empty()
    )
}

fn is_test_only(attrs: &[syn::Attribute]) -> bool {
    super::is_test(attrs)
        || attrs.iter().any(|attr| {
            attr.path().is_ident("cfg")
                && attr
                    .meta
                    .require_list()
                    .is_ok_and(|list| list.tokens.to_string().contains("test"))
        })
}

fn names_a_font_family(path: &syn::Path) -> bool {
    let names: Vec<String> = path
        .segments
        .iter()
        .map(|segment| segment.ident.to_string())
        .collect();
    matches!(names.as_slice(), [.., family, name] if family == "Family" && name == "Name")
}

fn last_name(path: &syn::Path) -> String {
    path.segments
        .last()
        .map_or_else(String::new, |last| last.ident.to_string())
}

#[derive(Default)]
struct LiteralText {
    found: Vec<Finding>,
    seen: HashSet<(usize, usize)>,
}

impl LiteralText {
    fn judge(&mut self, literal: &syn::LitStr, in_sink: bool) {
        let at = literal.span().start();
        if self.seen.contains(&(at.line, at.column)) || !is_text(&literal.value(), in_sink) {
            return;
        }
        self.seen.insert((at.line, at.column));
        self.found.push(Finding {
            line: line(literal.span()),
            lint: LINT,
            message: format!(
                "{:?} is words a person reads, written in the code: add it to \
                 crates/kchess-ui/src/text/en-GB.ftl and name it in src/text/messages.rs, then \
                 use `kchess_ui::text`",
                literal.value()
            ),
        });
    }

    fn sink_arguments<'a>(&mut self, arguments: impl IntoIterator<Item = &'a syn::Expr>) {
        for argument in arguments {
            if let syn::Expr::Lit(syn::ExprLit {
                lit: syn::Lit::Str(literal),
                ..
            }) = argument
            {
                self.judge(literal, true);
            }
        }
    }
}

impl<'ast> Visit<'ast> for LiteralText {
    fn visit_attribute(&mut self, _: &'ast syn::Attribute) {}

    fn visit_item_mod(&mut self, item: &'ast syn::ItemMod) {
        if !is_test_only(&item.attrs) {
            visit::visit_item_mod(self, item);
        }
    }

    fn visit_item_fn(&mut self, item: &'ast syn::ItemFn) {
        if !is_test_only(&item.attrs) && !item.sig.ident.to_string().ends_with("keywords") {
            visit::visit_item_fn(self, item);
        }
    }

    fn visit_impl_item_fn(&mut self, item: &'ast syn::ImplItemFn) {
        if !is_test_only(&item.attrs) {
            visit::visit_impl_item_fn(self, item);
        }
    }

    fn visit_item_impl(&mut self, item: &'ast syn::ItemImpl) {
        if !is_test_only(&item.attrs) {
            visit::visit_item_impl(self, item);
        }
    }

    fn visit_expr_call(&mut self, call: &'ast syn::ExprCall) {
        let syn::Expr::Path(function) = &*call.func else {
            visit::visit_expr_call(self, call);
            return;
        };
        if function
            .path
            .segments
            .iter()
            .any(|segment| segment.ident == "log" || segment.ident == "slow_calls")
        {
            return;
        }
        let name = last_name(&function.path);
        if name == "verbatim" || names_a_font_family(&function.path) {
            return;
        }
        if name == "trailing_icon" {
            self.sink_arguments(call.args.iter().nth(1));
        } else if SINKS.contains(&name.as_str()) {
            self.sink_arguments(&call.args);
        }
        let arguments: Vec<&syn::Expr> = call.args.iter().collect();
        let keywords = arguments.len() >= 3
            && arguments
                .get(arguments.len() - 2)
                .is_some_and(|before| is_icon_name(before));
        for (index, argument) in call.args.iter().enumerate() {
            if !(keywords && index == arguments.len() - 1) {
                self.visit_expr(argument);
            }
        }
    }

    fn visit_expr_binary(&mut self, binary: &'ast syn::ExprBinary) {
        let compared = matches!(binary.op, syn::BinOp::Eq(_) | syn::BinOp::Ne(_));
        for side in [&binary.left, &binary.right] {
            if !(compared && matches!(**side, syn::Expr::Lit(_))) {
                self.visit_expr(side);
            }
        }
    }

    fn visit_expr_method_call(&mut self, call: &'ast syn::ExprMethodCall) {
        let method = call.method.to_string();
        if QUIET_METHODS.contains(&method.as_str()) {
            self.visit_expr(&call.receiver);
            return;
        }
        if SINKS.contains(&method.as_str()) {
            self.sink_arguments(&call.args);
        }
        visit::visit_expr_method_call(self, call);
    }

    fn visit_expr_tuple(&mut self, tuple: &'ast syn::ExprTuple) {
        let elements: Vec<&syn::Expr> = tuple.elems.iter().collect();
        let keywords = elements.len() >= 4
            && elements
                .get(elements.len() - 2)
                .is_some_and(|before| is_icon_name(before));
        for (index, element) in elements.iter().enumerate() {
            if !(keywords && index == elements.len() - 1) {
                self.visit_expr(element);
            }
        }
    }

    fn visit_field_value(&mut self, field: &'ast syn::FieldValue) {
        let data = matches!(&field.member, syn::Member::Named(name)
            if DATA_FIELDS.contains(&name.to_string().as_str()));
        if !data {
            visit::visit_field_value(self, field);
        }
    }

    fn visit_macro(&mut self, mac: &'ast syn::Macro) {
        if QUIET_MACROS.contains(&last_name(&mac.path).as_str()) {
            return;
        }
        for expr in macro_exprs(mac) {
            self.visit_expr(&expr);
        }
    }

    fn visit_lit_str(&mut self, literal: &'ast syn::LitStr) {
        self.judge(literal, false);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lines_of(text: &str) -> Vec<usize> {
        let file = syn::parse_file(text).expect("the snippet parses");
        found(&file)
            .into_iter()
            .map(|finding| finding.line)
            .collect()
    }

    #[test]
    fn words_a_person_reads_are_refused_and_names_for_the_code_are_not() {
        let text = r#"
fn row(count: usize) -> Div {
    div()
        .id("home-row")
        .child(icon("arrow-right"))
        .child("Recent games")
        .child(caption("score", palette))
        .child(format!("{count} games"))
        .child(format!("{count}–{}", count + 1))
        .child(text::RECENT_GAMES)
        .aria_label(format!("{}-row", count))
        .child(var("KCHESS_PAGE_FILE"))
}
"#;
        assert_eq!(lines_of(text), [6, 7, 8]);
    }

    #[test]
    fn logs_tests_keywords_and_panics_may_keep_their_words() {
        let text = r#"
const INFO: PageInfo = PageInfo { label: text::PAGE_HOME, keywords: "start overview" };
fn act() {
    crate::log::write(Level::Warn, "home", &format!("Reading failed: {}", cause));
    ActionInfo::new("home:review", text::REVIEW_LAST_GAME, "microscope", "analyse recent");
    let (id, label, icon, words) = ("copy", text::COPY, "copy", "Duplicate study");
    game.header("Event");
    key.get_string("Value");
    full.strip_suffix(" Arena");
    let real = name != "Anonymous";
    quick("showLegalMoves", "locate", "legal dots hints");
    Message::verbatim("1.c4 / 1.Nf3");
    let sans_serif = fontdb::Family::Name("DejaVu Sans");
    crate::slow_calls::call("the core closing (AppCore::close)");
    let svg = format!("<svg width='{width}'><text>{value}</text></svg>");
    let game = Classic { players: "Anderssen–Kieseritzky", pgn: "[Event \"London\"]\n1. e4 *" };
    value.expect("The value is there");
    panic!("Never here");
    KeyBinding::new("z", ToggleZen, Some("!Input"));
    action.keywords("zoom in bigger text size scale");
    roaming.join(r"Microsoft\Windows\Start Menu\Programs\KChess.lnk");
    write!(stream, "GET /{path} HTTP/1.1\r\nHost: {host}\r\n\r\n");
}
fn other_keywords(section: Section) -> &'static str {
    match section { Section::Sound => "mute audio", _ => "" }
}
#[cfg(any(test, feature = "test-support"))]
fn fixture() -> String {
    "A fixture".into()
}
#[cfg(test)]
mod tests {
    fn named() -> &'static str { "Any words" }
}
"#;
        assert_eq!(lines_of(text), Vec::<usize>::new());
    }

    #[test]
    fn a_word_is_text_by_its_capitals_its_spaces_or_where_it_goes() {
        assert!(is_text("Cancel", false));
        assert!(is_text("just now", false));
        assert!(is_text("{} game{}", false));
        assert!(is_text("score", true));
        assert!(!is_text("score", false));
        assert!(!is_text("{label}: {value}", false));
        assert!(!is_text("status-enter-{}", false));
        assert!(!is_text("KCHESS_DEBUG", false));
        assert!(is_text("RESULT", true), "a heading in capitals");
        assert!(!is_text("RESULT", false));
        assert!(!is_text("FEN", true));
        assert!(!is_text("W", true));
        assert!(!is_text("ultraBullet", true));
        assert!(!is_text("ChessBoard", true));
        assert!(!is_text("promotion-Rook", true));
        assert!(!is_text("Move.mp3", true));
        assert!(!is_text("Library/Logs", true));
        assert!(!is_text("[KDE]", true));
        assert!(!is_text(
            "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1",
            true
        ));
        assert!(is_text("Settings…", true));
        assert!(is_text("Perf.", true));
        assert!(is_text("Byrne–Fischer", true));
    }
}
