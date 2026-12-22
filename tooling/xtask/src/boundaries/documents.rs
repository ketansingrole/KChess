use super::*;
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

const DOCUMENTED: [&str; 6] = [
    "crates/", "apps/", "tooling/", "docs/", ".github/", ".config/",
];

const GENERATED: [&str; 1] = ["apps/gpui/dist/"];

fn missing_paths(documents: &[(String, String)], exists: impl Fn(&str) -> bool) -> Vec<String> {
    let mut found = Vec::new();
    for (document, text) in documents {
        for (number, line) in text.lines().enumerate() {
            for named in line.split('`').skip(1).step_by(2) {
                let path = named.split(':').next().unwrap_or_default();
                let path_like = path
                    .chars()
                    .all(|c| c.is_ascii_alphanumeric() || "_./-".contains(c));
                if !path_like
                    || !DOCUMENTED.iter().any(|folder| path.starts_with(folder))
                    || GENERATED.iter().any(|folder| path.starts_with(folder))
                {
                    continue;
                }
                if !exists(path.trim_end_matches('/')) {
                    found.push(format!("{document}:{}: {path}", number + 1));
                }
            }
        }
    }
    found
}

fn documents() -> Vec<(String, String)> {
    let root = root();
    let mut documents = Vec::new();
    for folder in [root.clone(), root.join("docs"), root.join("docs/adr")] {
        for entry in std::fs::read_dir(&folder).expect("the documents' folder") {
            let path = entry.expect("an entry").path();
            if path.extension().is_some_and(|extension| extension == "md") {
                let name = path.strip_prefix(&root).expect("under the root");
                let text = std::fs::read_to_string(&path).expect("a document");
                documents.push((name.display().to_string(), text));
            }
        }
    }
    documents
}

#[test]
fn the_documents_name_paths_that_exist() {
    let root = root();
    let found = missing_paths(&documents(), |path| root.join(path).exists());
    assert!(
        found.is_empty(),
        "documents name paths that are not there; point them at where the code is now:\n{}",
        found.join("\n")
    );
}

#[test]
fn the_architecture_map_lists_every_crate() {
    let root = root();
    let map = std::fs::read_to_string(root.join("ARCHITECTURE.md")).expect("ARCHITECTURE.md");
    let mut missing = Vec::new();
    for entry in std::fs::read_dir(root.join("crates")).expect("crates/") {
        let path = entry.expect("an entry").path();
        let name = path
            .file_name()
            .and_then(|name| name.to_str())
            .unwrap_or_default();
        if path.join("Cargo.toml").exists() && !map.contains(&format!("\n  {name}/")) {
            missing.push(name.to_string());
        }
    }
    missing.sort();
    assert!(
        missing.is_empty(),
        "ARCHITECTURE.md's map is missing crates: {missing:?}"
    );
}

fn markdown_under(folder: &Path, found: &mut Vec<PathBuf>) {
    for entry in std::fs::read_dir(folder).expect("a documents' folder") {
        let path = entry.expect("an entry").path();
        if path.is_dir() {
            markdown_under(&path, found);
        } else if path.extension().is_some_and(|extension| extension == "md") {
            found.push(path);
        }
    }
}

fn shared_numbers<'a>(records: impl IntoIterator<Item = &'a str>) -> BTreeSet<String> {
    let mut seen = BTreeSet::new();
    records
        .into_iter()
        .filter_map(|record| record.split_once('-'))
        .filter(|(number, _)| number.len() == 4 && number.bytes().all(|b| b.is_ascii_digit()))
        .filter(|(number, _)| !seen.insert(number.to_string()))
        .map(|(number, _)| number.to_string())
        .collect()
}

fn ambiguous_mentions(document: &str, text: &str, shared: &BTreeSet<String>) -> Vec<String> {
    let mut found = Vec::new();
    for (index, line) in text.lines().enumerate() {
        for number in shared {
            for (at, _) in line.match_indices(number.as_str()) {
                let (before, after) = (&line[..at], &line[at + number.len()..]);
                let part_of_a_longer_word = before
                    .ends_with(|c: char| c.is_ascii_alphanumeric() || c == '-' || c == '.')
                    || after.starts_with(|c: char| c.is_ascii_alphanumeric());
                let names_the_record = after.starts_with('-') || after.starts_with("](");
                let titles_the_record = before == "# ";
                if !part_of_a_longer_word && !names_the_record && !titles_the_record {
                    found.push(format!("{document}:{}: {number}", index + 1));
                }
            }
        }
    }
    found
}

#[test]
fn a_mention_of_a_shared_decision_number_links_its_record() {
    let root = root();
    let names: Vec<String> = std::fs::read_dir(root.join("docs/adr"))
        .expect("docs/adr")
        .map(|entry| entry.expect("an entry").file_name().display().to_string())
        .collect();
    let shared = shared_numbers(names.iter().map(String::as_str));
    let mut paths = vec![
        root.join("AGENTS.md"),
        root.join("ARCHITECTURE.md"),
        root.join("README.md"),
    ];
    markdown_under(&root.join("docs"), &mut paths);
    let mut found = Vec::new();
    for path in paths {
        let name = path.strip_prefix(&root).expect("under the root");
        if name == Path::new("docs/adr/0401-owner-pull-requests-kept-in-the-merge-queue.md") {
            continue;
        }
        let text = std::fs::read_to_string(&path).expect("a document");
        found.extend(ambiguous_mentions(
            &name.display().to_string(),
            &text,
            &shared,
        ));
    }
    assert!(
        found.is_empty(),
        "several decisions share these numbers; link the one you mean, \
         as [0210](0210-its-name.md) (docs/adr/0947-a-shared-decision-number-is-linked.md):\n{}",
        found.join("\n")
    );
}

#[test]
fn only_a_bare_mention_of_a_shared_number_is_ambiguous() {
    let shared = shared_numbers(["0210-a.md", "0210-b.md", "0211-c.md", "README.md"]);
    assert_eq!(shared, BTreeSet::from(["0210".to_string()]));
    let ambiguous = |text: &str| !ambiguous_mentions("a.md", text, &shared).is_empty();
    assert!(ambiguous("held by ADR 0210."));
    assert!(ambiguous("(0081, 0210)"));
    assert!(!ambiguous("held by ADR [0210](0210-a.md)."));
    assert!(!ambiguous("see `docs/adr/0210-b.md`"));
    assert!(!ambiguous("# 0210. A title"));
    assert!(!ambiguous("ADR 0211, build 102100"));
}
