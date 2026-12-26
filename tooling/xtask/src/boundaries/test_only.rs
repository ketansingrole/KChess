use super::*;

fn test_only_items(files: &[(String, String)]) -> Vec<String> {
    let mut found = Vec::new();
    for (path, text) in files {
        if path.starts_with("apps/") {
            continue;
        }
        let lines: Vec<&str> = text.lines().collect();
        for (index, line) in lines.iter().enumerate() {
            let line = line.trim();
            let test_only = line.starts_with("#[cfg(")
                && line.contains("test")
                && !line.contains("feature = \"test-support\"")
                && !line.contains("feature = \"real-core\"");
            let item = lines[index + 1..]
                .iter()
                .map(|next| next.trim())
                .find(|next| !next.starts_with("#["));
            let module = item.is_some_and(|item| {
                ["mod ", "pub mod ", "pub(crate) mod "]
                    .iter()
                    .any(|start| item.starts_with(start))
            });
            if test_only && !module {
                found.push(format!("{path}:{}", index + 1));
            }
        }
    }
    found
}

#[test]
fn the_app_crates_compile_for_the_apps_tests_as_for_their_own() {
    let mut files = Vec::new();
    for dir in crate::members::ui_sources() {
        sources_under(&root(), &dir, &mut files).expect("the app's crates' sources");
    }
    let found = test_only_items(&files);
    assert!(
        found.is_empty(),
        "test-only items outside test-support: {found:?}"
    );
}

fn named_function(item: &str) -> Option<&str> {
    let rest = item.strip_prefix("pub")?;
    let rest = match rest.strip_prefix('(') {
        Some(scoped) => &scoped[scoped.find(')')? + 1..],
        None => rest,
    }
    .trim_start();
    let rest = rest.strip_prefix("const ").unwrap_or(rest);
    let rest = rest.strip_prefix("async ").unwrap_or(rest);
    let name = rest
        .strip_prefix("fn ")?
        .split(|c: char| !(c.is_alphanumeric() || c == '_'))
        .next()?;
    (!name.is_empty()).then_some(name)
}

fn uncalled_test_support(files: &[(String, String)]) -> Vec<String> {
    let mut named: std::collections::HashMap<&str, usize> = std::collections::HashMap::new();
    for (_, text) in files {
        for word in text.split(|c: char| !(c.is_alphanumeric() || c == '_')) {
            *named.entry(word).or_default() += 1;
        }
    }
    let mut found = Vec::new();
    for (path, text) in files {
        let lines: Vec<&str> = text.lines().collect();
        for (index, line) in lines.iter().enumerate() {
            let line = line.trim();
            if !(line.starts_with("#[cfg(") && line.contains("feature = \"test-support\"")) {
                continue;
            }
            let item = lines[index + 1..]
                .iter()
                .map(|next| next.trim())
                .find(|next| !next.starts_with("#["));
            if let Some(name) = item.and_then(named_function)
                && named.get(name).copied().unwrap_or(0) <= 1
            {
                found.push(format!("{path}:{}: {name}", index + 1));
            }
        }
    }
    found
}

#[test]
fn every_test_support_function_has_a_caller() {
    let mut files = Vec::new();
    for dir in ["apps", "crates", "fuzz", "tooling"] {
        sources_under(&root(), dir, &mut files).expect("the workspace's sources");
    }
    let found = uncalled_test_support(&files);
    assert!(
        found.is_empty(),
        "test-support functions nothing calls, which no compiler warning finds since they are \
         public: delete them, or the tests that should call them were lost: {found:?}"
    );
}

#[test]
fn a_test_support_function_named_only_where_it_is_defined_is_uncalled() {
    let page = "#[cfg(any(test, feature = \"test-support\"))]\npub fn shown_rows(&self) -> usize {\n    0\n}\n\
                #[cfg(feature = \"test-support\")]\n#[track_caller]\npub(crate) async fn open_first() {}\n\
                #[cfg(any(test, feature = \"test-support\"))]\npub fn used_one() {}\n";
    let files = [
        ("crates/page/src/lib.rs".to_string(), page.to_string()),
        (
            "apps/gpui/src/e2e/page.rs".to_string(),
            "page.used_one();\n".to_string(),
        ),
    ];
    assert_eq!(
        uncalled_test_support(&files),
        [
            "crates/page/src/lib.rs:1: shown_rows",
            "crates/page/src/lib.rs:5: open_first",
        ]
    );
}
