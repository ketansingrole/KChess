use super::*;

const DATES: &str = "crates/kchess-ui/src/dates.rs";

const FIXED_FORMATS: [&str; 14] = [
    ".strftime(",
    "strptime(",
    "\"%Y",
    "\"%y",
    "\"%b",
    "\"%B",
    "\"%-",
    "\"%d",
    "\"%m",
    "\"%H",
    "\"%I",
    "\"%A",
    "\"%a",
    "\"Jan\", \"Feb\"",
];

fn fixed_formats(files: &[(String, String)]) -> Vec<String> {
    let mut found = Vec::new();
    for (path, text) in files {
        if path == DATES || is_test_file(path) {
            continue;
        }
        for (index, line) in shipped(text).lines().enumerate() {
            if let Some(pattern) = FIXED_FORMATS.iter().find(|pattern| line.contains(*pattern)) {
                found.push(format!(
                    "{path}:{}: `{pattern}` writes a date in one fixed form; write it through \
                     `kchess_ui::dates` and `kchess_ui::locale::Form`, which follow the system's \
                     region (tooling/xtask/src/boundaries/dates.rs)",
                    index + 1
                ));
            }
        }
    }
    found
}

#[test]
fn every_date_the_app_writes_follows_the_system_region() {
    let mut files = Vec::new();
    for dir in app_sources() {
        sources_under(&root(), &dir, &mut files).unwrap();
    }
    let found = fixed_formats(&files);
    assert!(found.is_empty(), "{}", found.join("\n"));
}

#[test]
fn a_fixed_date_pattern_is_refused() {
    let files = [
        (
            "crates/kchess-page-home/src/lib.rs".to_string(),
            "let day = moment.strftime(\"%b %-d\");".to_string(),
        ),
        (
            DATES.to_string(),
            "const START_FIELD: &str = \"%Y-%m-%d %H:%M\";".to_string(),
        ),
    ];
    let found = fixed_formats(&files);
    assert_eq!(found.len(), 1, "{found:?}");
    assert!(found[0].starts_with("crates/kchess-page-home/src/lib.rs:1:"));
}
