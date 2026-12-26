use super::*;

fn app_sources() -> Vec<(String, String)> {
    let mut files = Vec::new();
    for dir in crate::members::app_sources() {
        sources_under(&root(), &dir, &mut files).expect("the app's sources");
    }
    files
        .into_iter()
        .filter(|(path, _)| !is_test_file(path))
        .map(|(path, text)| {
            let text = shipped(&text).replace("\r\n", "\n");
            (path, text)
        })
        .collect()
}

fn still_loaders(files: &[(String, String)]) -> Vec<String> {
    files
        .iter()
        .filter(|(path, text)| {
            let allowed = usize::from(path == "crates/kchess-ui/src/widgets/status.rs");
            text.matches("icon(\"loader-circle\")").count() > allowed
                || text.contains("hint(\"Loading")
        })
        .map(|(path, _)| path.clone())
        .collect()
}

fn unnamed_selects(files: &[(String, String)]) -> Vec<String> {
    let mut found = Vec::new();
    for (path, text) in files {
        let lines: Vec<&str> = text.lines().collect();
        for (index, line) in lines.iter().enumerate() {
            if !line.contains("Select::new(") {
                continue;
            }
            let chain = lines[index..lines.len().min(index + 8)].join("\n");
            if !chain.contains("accessibility_label") {
                found.push(format!("{path}:{}", index + 1));
            }
        }
    }
    found
}

fn stray_corners(files: &[(String, String)]) -> Vec<String> {
    let mut found = Vec::new();
    for (path, text) in files {
        let preview = text
            .find("fn theme_preview(")
            .map(|start| (start, start + text[start..].find("\n}").unwrap_or(0)));
        for (at, _) in text.match_indices(".rounded") {
            let call = &text[at..];
            let literal = call.find('(').is_some_and(|open| {
                call[open + 1..].starts_with("px(") && !call[..open].contains('\n')
            });
            let in_preview = preview.is_some_and(|(start, end)| (start..end).contains(&at));
            if literal && !in_preview {
                found.push(format!("{path}:{}", text[..at].lines().count()));
            }
        }
    }
    found
}

fn proportional_timers(files: &[(String, String)]) -> Vec<String> {
    let text_of = |wanted: &str| {
        files
            .iter()
            .find(|(path, _)| path == wanted)
            .map_or("", |(_, text)| text.as_str())
    };
    let mut found: Vec<String> = [
        "crates/kchess-page-puzzles/src/rush.rs",
        "crates/kchess-page-practice/src/run.rs",
        "crates/kchess-page-local/src/clock.rs",
    ]
    .iter()
    .filter(|path| !text_of(path).contains("widgets::timer("))
    .map(|path| path.to_string())
    .collect();
    let updates = "apps/gpui/src/updates/view.rs";
    let text = text_of(updates);
    let button = text
        .find("fn title_bar_button")
        .map(|at| &text[at..])
        .map(|rest| &rest[..rest.find("\n}\n").unwrap_or(rest.len())]);
    if !button.is_some_and(|button| button.contains(".font_features(crate::widgets::tabular())")) {
        found.push(updates.to_string());
    }
    found
}

#[test]
fn every_loader_in_the_app_is_the_turning_spinner() {
    let found = still_loaders(&app_sources());
    assert!(found.is_empty(), "a still loader in {found:?}");
}

#[test]
fn every_select_in_the_app_is_named() {
    let found = unnamed_selects(&app_sources());
    assert!(found.is_empty(), "an unnamed select at {found:?}");
}

#[test]
fn every_corner_in_the_app_comes_from_the_radius_scale() {
    let found = stray_corners(&app_sources());
    assert!(found.is_empty(), "corners outside `radii`: {found:?}");
}

#[test]
fn ticking_times_in_the_app_hold_still() {
    let found = proportional_timers(&app_sources());
    assert!(found.is_empty(), "proportional figures in {found:?}");
}

fn frontend_read_by_hand(files: &[(String, String)]) -> Vec<String> {
    let mut found = Vec::new();
    for (path, text) in files {
        if path == "crates/kchess-ui-app/src/settings.rs" {
            continue;
        }
        for (at, _) in text.match_indices("global::<SettingsHandle>()") {
            let chain: String = text[at..]
                .chars()
                .take(160)
                .filter(|c| !c.is_whitespace())
                .collect();
            let Some(rest) = chain.strip_prefix("global::<SettingsHandle>().0.read(") else {
                continue;
            };
            if rest
                .split_once(')')
                .is_some_and(|(_, after)| after.starts_with(".settings.frontend"))
            {
                found.push(format!("{path}:{}", text[..at].matches('\n').count() + 1));
            }
        }
    }
    found
}

#[test]
fn the_app_reads_its_look_and_feel_in_one_call() {
    let found = frontend_read_by_hand(&app_sources());
    assert!(
        found.is_empty(),
        "read with `crate::settings::frontend(cx)` at {found:?}"
    );
}
