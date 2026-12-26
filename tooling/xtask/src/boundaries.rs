mod apart;
mod beside_board;
mod core_crates;
mod dates;
mod doctests;
mod documents;
mod error_notices;
mod headless;
mod look;
mod messages;
mod no_comments;
mod pages;
mod test_hooks;
mod test_only;
mod tests_last;
mod tls_provider;
mod typed_calls;

use std::collections::{HashMap, HashSet};
use std::path::Path;

use crate::members::app_sources;
use crate::util::{Result, root, sources_under};

struct Rule {
    needle: &'static str,
    why: &'static str,
    allowed: &'static [&'static str],
}

const OTHER_FRONTENDS: [&str; 2] = ["crates/kchess-updater/src", "apps/cli/src"];

fn frontends() -> impl Iterator<Item = String> {
    app_sources().chain(OTHER_FRONTENDS.map(str::to_string))
}

const RULES: [Rule; 4] = [
    Rule {
        needle: "kchess_core",
        why: "frontends call the core by `CoreApi` method name and read `CoreError` and `Level` from \
          `kchess_contracts`; only the files that start, configure or host the core name \
          `kchess_core` (tooling/xtask/src/boundaries.rs)",
        allowed: &[],
    },
    Rule {
        needle: "kchess_service",
        why: "the app reaches its core through `kchess_client`; `kchess-service` is only in its \
          tests and its build with `embedded-core` (the benchmark), so a use elsewhere compiles \
          in them and breaks the app as it ships (tooling/xtask/src/boundaries.rs)",
        allowed: &[
            "apps/gpui/src/core.rs",
            "apps/cli/src/core.rs",
            "apps/cli/src/main.rs",
        ],
    },
    Rule {
        needle: "reqwest",
        why: "the core owns networking: a frontend asks it by `CoreApi` method, and only the \
          updater makes its own requests (tooling/xtask/src/boundaries.rs)",
        allowed: &["crates/kchess-updater/src/download.rs"],
    },
    Rule {
        needle: "rusqlite",
        why: "the core owns the profile's database: a frontend reads and writes it by `CoreApi` \
          method, so every window sees one writer (tooling/xtask/src/boundaries.rs)",
        allowed: &[],
    },
];

const APP_RULES: [Rule; 3] = [
    Rule {
        needle: "std::fs",
        why: "the core owns the profile's files: the app opens only what a person picked, its own \
          log and the look it starts with, in the files listed in \
          tooling/xtask/src/boundaries.rs",
        allowed: &[
            "apps/gpui/src/bench.rs",
            "apps/gpui/src/core.rs",
            "apps/gpui/src/launch.rs",
            "apps/gpui/src/links.rs",
            "apps/gpui/src/profile.rs",
            "apps/gpui/src/updates.rs",
            "crates/kchess-ui/src/motion.rs",
            "crates/kchess-ui-app/src/crashes.rs",
            "crates/kchess-ui-app/src/log.rs",
            "crates/kchess-ui-app/src/prefs.rs",
            "crates/kchess-ui-audio/src/voice/capture.rs",
            "crates/kchess-ui-board/src/export.rs",
            "crates/kchess-ui-data/src/game_db.rs",
            "crates/kchess-ui-nav/src/page.rs",
            "crates/kchess-ui-reader/src/book.rs",
            "crates/kchess-ui-reader/src/picture/tests/corpus.rs",
        ],
    },
    Rule {
        needle: "std::net",
        why: "the core owns networking: the app asks it by `CoreApi` method \
          (tooling/xtask/src/boundaries.rs)",
        allowed: &["apps/gpui/src/bench.rs"],
    },
    Rule {
        needle: "std::process::Command",
        why: "the core runs engines and helpers: the app starts only the desktop's own settings \
          readers (tooling/xtask/src/boundaries.rs)",
        allowed: &[
            "crates/kchess-ui/src/contrast.rs",
            "crates/kchess-ui/src/motion.rs",
            "crates/kchess-ui/src/text_scale.rs",
        ],
    },
];

fn built_from(metadata: &serde_json::Value) -> HashMap<&str, Vec<&str>> {
    let packages = metadata["packages"].as_array().into_iter().flatten();
    packages
        .filter_map(|package| {
            let uses = package["dependencies"]
                .as_array()?
                .iter()
                .filter(|dependency| dependency["kind"].is_null() && dependency["optional"] != true)
                .filter_map(|dependency| dependency["name"].as_str())
                .collect();
            Some((package["name"].as_str()?, uses))
        })
        .collect()
}

fn path_to<'a>(
    built: &HashMap<&'a str, Vec<&'a str>>,
    from: &'a str,
    reaches: impl Fn(&str) -> bool,
) -> Option<String> {
    let mut paths = vec![vec![from]];
    let mut seen = HashSet::from([from]);
    while let Some(path) = paths.pop() {
        let last = path.last()?;
        if reaches(last) {
            return Some(path.join(" → "));
        }
        for next in built.get(last).into_iter().flatten() {
            if seen.insert(next) {
                let mut longer = path.clone();
                longer.push(next);
                paths.push(longer);
            }
        }
    }
    None
}

fn names(line: &str, needle: &str) -> bool {
    if line.contains(needle) {
        return true;
    }
    let Some(module) = needle.strip_prefix("std::") else {
        return false;
    };
    let first = module.split("::").next().unwrap_or(module);
    line.trim_start()
        .strip_prefix("use std::{")
        .is_some_and(|group| {
            group
                .split(|c: char| !c.is_alphanumeric() && c != '_')
                .any(|word| word == first)
        })
}

const SHIPPED_LINES: usize = 1_000;
const LONGER: [&str; 1] = ["crates/kchess-domain/src/said/words.rs"];

fn too_long(files: &[(String, String)]) -> Vec<String> {
    files
        .iter()
        .filter(|(path, _)| !is_test_file(path) && !LONGER.contains(&path.as_str()))
        .map(|(path, text)| (path, shipped(text).lines().count()))
        .filter(|(_, lines)| *lines > SHIPPED_LINES)
        .map(|(path, lines)| {
            format!(
                "{path}: {lines} shipped lines, over {SHIPPED_LINES}: move one of its jobs into \
                 a module of its own (tooling/xtask/src/boundaries.rs)"
            )
        })
        .collect()
}

pub(crate) fn is_test_file(path: &str) -> bool {
    ["/e2e/", "/tests/", "/page_tests/"]
        .iter()
        .any(|dir| path.contains(dir))
        || ["/tests.rs", "/page_tests.rs"]
            .iter()
            .any(|file| path.ends_with(file))
}

pub(crate) fn shipped(text: &str) -> &str {
    [
        "#[cfg(test)]\nmod tests",
        "#[cfg(test)]\r\nmod tests",
        "#[cfg(test)]\npub(crate) mod tests",
        "#[cfg(test)]\r\npub(crate) mod tests",
    ]
    .iter()
    .filter_map(|marker| text.find(marker))
    .min()
    .map_or(text, |at| &text[..at])
}

fn offences(rule: &Rule, files: &[(String, String)]) -> Vec<String> {
    let mut found = Vec::new();
    for (path, text) in files {
        if is_test_file(path) || rule.allowed.contains(&path.as_str()) {
            continue;
        }
        for (index, line) in shipped(text).lines().enumerate() {
            if names(line, rule.needle) {
                found.push(format!(
                    "{path}:{}: names `{}`: {}",
                    index + 1,
                    rule.needle,
                    rule.why
                ));
            }
        }
    }
    found
}

fn check_in(repo: &Path) -> Result {
    let mut files = Vec::new();
    for dir in frontends() {
        sources_under(repo, &dir, &mut files)?;
    }
    let mut app_files = Vec::new();
    for dir in app_sources() {
        sources_under(repo, &dir, &mut app_files)?;
    }
    let mut workspace = Vec::new();
    for dir in ["crates", "apps"] {
        sources_under(repo, dir, &mut workspace)?;
    }
    let found: Vec<String> = RULES
        .iter()
        .flat_map(|rule| offences(rule, &files))
        .chain(APP_RULES.iter().flat_map(|rule| offences(rule, &app_files)))
        .chain(too_long(&workspace))
        .collect();
    if found.is_empty() {
        Ok(())
    } else {
        Err(format!(
            "{} use(s) across an architecture boundary:\n{}",
            found.len(),
            found.join("\n")
        ))
    }
}

fn file(path: &str, text: &str) -> (String, String) {
    (path.to_string(), text.to_string())
}

#[test]
fn the_frontends_keep_their_boundaries() {
    if let Err(failure) = check_in(&root()) {
        panic!("{failure}");
    }
}

#[test]
fn the_app_names_the_service_only_where_it_starts_the_core() {
    let rule = &RULES[1];
    assert_eq!(rule.needle, "kchess_service");
    let files = [
        file("apps/gpui/src/core.rs", "kchess_service::embed()\n"),
        file("apps/cli/src/core.rs", "use kchess_service::Layout;\n"),
        file("apps/gpui/src/e2e/mod.rs", "kchess_service::embed()\n"),
        file(
            "apps/gpui/src/profile.rs",
            "fn a() {}\nlet l = kchess_service::Layout::current();\n",
        ),
    ];
    let found = offences(rule, &files);
    assert_eq!(found.len(), 1, "{found:?}");
    assert!(
        found[0].starts_with("apps/gpui/src/profile.rs:2: names `kchess_service`"),
        "{found:?}"
    );
}

#[test]
fn a_frontend_that_opens_the_profile_itself_fails() {
    let files = [
        file(
            "crates/kchess-page-history/src/list.rs",
            "use rusqlite::Connection;\n",
        ),
        file(
            "crates/kchess-ui-app/src/prefs.rs",
            "fn a() {}\nkchess_core_store::store::open();\n",
        ),
        file(
            "crates/kchess-page-history/src/tests.rs",
            "use rusqlite::Connection;\n",
        ),
    ];
    let found: Vec<String> = RULES
        .iter()
        .flat_map(|rule| offences(rule, &files))
        .collect();
    assert_eq!(found.len(), 2, "{found:?}");
    assert!(found[0].starts_with("crates/kchess-ui-app/src/prefs.rs:2: names `kchess_core`"));
    assert!(found[1].starts_with("crates/kchess-page-history/src/list.rs:1: names `rusqlite`"));
}

#[test]
fn a_page_that_opens_files_sockets_or_programs_itself_fails() {
    let page = "crates/kchess-page-home/src/lib.rs";
    for line in [
        "let text = std::fs::read(path);",
        "use std::{env, fs};",
        "std::net::TcpStream::connect(host);",
        "std::process::Command::new(\"stockfish\");",
    ] {
        let files = [file(page, line)];
        let found: Vec<String> = APP_RULES
            .iter()
            .flat_map(|rule| offences(rule, &files))
            .collect();
        assert_eq!(found.len(), 1, "{line}: {found:?}");
    }
    let harmless = [file(page, "use std::{collections::HashMap, sync::Arc};")];
    assert!(
        APP_RULES
            .iter()
            .all(|rule| offences(rule, &harmless).is_empty())
    );
}

#[test]
fn a_file_with_too_many_shipped_lines_fails_and_its_tests_are_not_counted() {
    let path = "crates/kchess-page-home/src/lib.rs";
    let full = "fn a() {}\n".repeat(SHIPPED_LINES);
    let tested = format!("{full}#[cfg(test)]\nmod tests {{\n{full}}}\n");
    assert!(too_long(&[file(path, &tested)]).is_empty());
    let over = format!("{full}fn b() {{}}\n");
    assert_eq!(too_long(&[file(path, &over)]).len(), 1);
    assert!(too_long(&[file("crates/kchess-page-home/src/tests.rs", &over)]).is_empty());
    assert!(too_long(&[file("crates/kchess-page-watch/src/page_tests/tv.rs", &over)]).is_empty());
    assert!(too_long(&[file(LONGER[0], &over)]).is_empty());
}

#[test]
fn every_file_a_rule_allows_still_needs_it() {
    for rule in &APP_RULES {
        for path in rule.allowed {
            let text = std::fs::read_to_string(root().join(path)).expect(path);
            assert!(
                shipped(&text).lines().any(|line| names(line, rule.needle)),
                "{path} no longer names `{}`: take it off the list",
                rule.needle
            );
        }
    }
}

#[test]
fn a_test_module_ends_the_shipped_code_with_either_line_ending() {
    for module in ["mod tests", "pub(crate) mod tests"] {
        for newline in ["\n", "\r\n"] {
            let text = format!("fn a() {{}}{newline}#[cfg(test)]{newline}{module} {{}}{newline}");
            assert_eq!(
                shipped(&text),
                format!("fn a() {{}}{newline}"),
                "{module} {newline:?}"
            );
        }
    }
}

#[test]
fn a_repository_that_crosses_a_boundary_fails() {
    let repo = std::env::temp_dir().join(format!("kchess-boundaries-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&repo);
    for dir in frontends() {
        std::fs::create_dir_all(repo.join(dir).join("pages")).unwrap();
    }
    std::fs::write(
        repo.join("apps/gpui/src/pages/tests.rs"),
        "use kchess_core::Core;\n",
    )
    .unwrap();
    std::fs::write(repo.join("apps/gpui/src/notes.txt"), "kchess_core\n").unwrap();
    assert_eq!(check_in(&repo), Ok(()));

    std::fs::write(
        repo.join("apps/gpui/src/pages/home.rs"),
        "kchess_core::env::var(\"X\");\n",
    )
    .unwrap();
    let failure = check_in(&repo).unwrap_err();
    assert!(
        failure.starts_with("1 use(s) across an architecture boundary"),
        "{failure}"
    );
    assert!(
        failure.contains("apps/gpui/src/pages/home.rs:1: names `kchess_core`"),
        "{failure}"
    );
    std::fs::remove_dir_all(&repo).unwrap();

    let missing =
        std::env::temp_dir().join(format!("kchess-boundaries-none-{}", std::process::id()));
    assert!(check_in(&missing).is_err());
}
