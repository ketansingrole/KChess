use gpui_kit::test::{ElementSnapshot, TestQueryExt as _};
use gpui_kit::{Role, px, size};

use super::{Harness, SIZES};
use crate::pages::Page;
use crate::pages::PageExt as _;

const CONTROLS: [Role; 15] = [
    Role::Button,
    Role::Link,
    Role::Tab,
    Role::TextInput,
    Role::PasswordInput,
    Role::MultilineTextInput,
    Role::SearchInput,
    Role::ComboBox,
    Role::Switch,
    Role::CheckBox,
    Role::RadioButton,
    Role::Slider,
    Role::SpinButton,
    Role::MenuItem,
    Role::ListBoxOption,
];

const TYPED_FIELDS: [Role; 4] = [
    Role::TextInput,
    Role::PasswordInput,
    Role::MultilineTextInput,
    Role::SearchInput,
];

fn reachable_controls(elements: Vec<ElementSnapshot>) -> Vec<ElementSnapshot> {
    let toasts = gpui_kit::ElementId::from("notification-list");
    let in_toast = |e: &ElementSnapshot| {
        e.path().iter().any(|id| match id {
            gpui_kit::ElementId::NamedInteger(name, _) => {
                gpui_kit::ElementId::Name(name.clone()) == toasts
            }
            _ => false,
        })
    };
    let elements = elements.into_iter().filter(|e| !in_toast(e));
    let dialog = gpui_kit::ElementId::from("settings-dialog");
    let elements: Vec<ElementSnapshot> = elements.collect();
    if !elements.iter().any(|e| e.path().contains(&dialog)) {
        return elements;
    }
    elements
        .into_iter()
        .filter(|e| e.path().contains(&dialog))
        .collect()
}

#[derive(Default)]
struct Findings {
    problems: Vec<String>,
    small: Vec<String>,
}

fn every_page_at(app: &mut Harness, sizes: &[(f32, f32)]) -> Findings {
    let mut findings = Findings::default();
    let pages: Vec<(Page, gpui_kit::SharedString)> = Page::all()
        .map(|page| (page, page.info().label.text()))
        .collect();
    for &(width, height) in sizes {
        app.cx
            .simulate_window_resize(app.window, size(px(width), px(height)));
        let (across, zoom) =
            app.with_window(|window, _| (window.viewport_size().width.as_f32(), window.zoom()));
        for (page, label) in &pages {
            let page = *page;
            app.with_window(|window, cx| crate::shell::open(page, window, cx));
            app.settle();
            let controls = app.with_window(|window, _| reachable_controls(window.elements()));
            check(
                &format!("{label} at {width}×{height}, zoom {zoom}"),
                across,
                &controls,
                &mut findings,
            );
        }
    }
    findings
}

fn assert_no_findings(findings: &Findings) {
    assert!(
        findings.problems.is_empty() && findings.small.is_empty(),
        "controls out of place or under 24 px:\n  {}",
        findings
            .problems
            .iter()
            .chain(&findings.small)
            .cloned()
            .collect::<Vec<_>>()
            .join("\n  ")
    );
}

#[gpui_kit::test]
fn every_page_lays_out_its_controls_either_side_of_each_size_class(
    cx: &mut gpui_kit::TestAppContext,
) {
    use kchess_ui_nav::size_class::{EXPANDED_FROM, MEDIUM_FROM, SizeClass};
    let mut app = Harness::start(cx);
    let (widest, tallest) = SIZES[SIZES.len() - 1];
    app.cx
        .simulate_window_resize(app.window, size(px(widest), px(tallest)));
    app.with_window(|window, cx| crate::shell::open(Page::Dashboard, window, cx));
    app.settle();
    let page = app.with_window(|window, _| {
        kchess_ui_nav::play_layout::page_area(window).expect("the page area")
    });
    let beside = widest - page.width.as_f32();
    let classes = [
        (MEDIUM_FROM.as_f32() - 10., SizeClass::Compact),
        (MEDIUM_FROM.as_f32() + 10., SizeClass::Medium),
        (EXPANDED_FROM.as_f32() - 10., SizeClass::Medium),
        (EXPANDED_FROM.as_f32() + 10., SizeClass::Expanded),
    ];
    for (page_width, class) in classes {
        app.cx
            .simulate_window_resize(app.window, size(px(page_width + beside), px(700.)));
        app.settle();
        let measured = app.with_window(|window, _| SizeClass::of_page(window));
        assert_eq!(measured, class, "a page {page_width} px wide");
    }
    let sizes = classes.map(|(page_width, _)| (page_width + beside, 700.));
    assert_no_findings(&every_page_at(&mut app, &sizes));
}

#[gpui_kit::test]
fn every_page_lays_out_its_controls_at_the_largest_interface_sizes(
    cx: &mut gpui_kit::TestAppContext,
) {
    use crate::interface_zoom::{Setting, choose, largest_for, percent, smallest_window};
    let mut app = Harness::start(cx);
    for chosen in [200, 300] {
        app.cx
            .simulate_window_resize(app.window, size(px(640.), px(620.)));
        app.with_window(|window, cx| choose(Setting::Percent(chosen), window, cx));
        app.settle();
        let (shown, largest, min, grown) = app.with_window(|window, cx| {
            (
                percent(window, cx),
                largest_for(window, cx),
                window.min_size(),
                window.bounds().size,
            )
        });
        assert!(largest < chosen, "the test display holds {largest}%");
        assert_eq!(
            shown, largest,
            "{chosen}% is held to what the display holds"
        );
        let (width, height) = smallest_window(largest);
        assert_eq!(min, Some(size(px(width), px(height))));
        assert!(
            grown.width >= px(width) && grown.height >= px(height),
            "the window grew to {width}×{height}: {grown:?}"
        );
        let findings = every_page_at(&mut app, &[(width, height)]);
        let viewport = app.with_window(|window, _| window.viewport_size());
        assert!(
            viewport.width >= px(639.5) && viewport.height >= px(619.5),
            "the page keeps the smallest window's room at {largest}%: {viewport:?}"
        );
        assert_no_findings(&findings);
    }
}

#[gpui_kit::test]
fn the_translated_pages_hold_their_place_when_their_words_grow(cx: &mut gpui_kit::TestAppContext) {
    use kchess_ui::text::Language;
    let findings = every_page_in(Language::Pseudo, cx, |label| label.contains('['));
    assert_no_findings(&findings);
}

#[gpui_kit::test]
fn the_pages_hold_their_place_when_they_read_right_to_left(cx: &mut gpui_kit::TestAppContext) {
    use kchess_ui::text::{Language, RIGHT_TO_LEFT_MARK};
    let findings = every_page_in(Language::PseudoRightToLeft, cx, |label| {
        label.starts_with(RIGHT_TO_LEFT_MARK)
    });
    assert_no_findings(&findings);
}

#[gpui_kit::test]
fn the_pages_hold_their_place_in_german(cx: &mut gpui_kit::TestAppContext) {
    holds_its_place_in(kchess_ui::text::Language::German, cx);
}

fn holds_its_place_in(language: kchess_ui::text::Language, cx: &mut gpui_kit::TestAppContext) {
    let written = written_only_in(language);
    let findings = every_page_in(language, cx, |label| written.contains(label));
    assert_no_findings(&findings);
}

#[gpui_kit::test]
fn the_pages_hold_their_place_in_spanish(cx: &mut gpui_kit::TestAppContext) {
    holds_its_place_in(kchess_ui::text::Language::Spanish, cx);
}

#[gpui_kit::test]
fn the_pages_hold_their_place_in_french(cx: &mut gpui_kit::TestAppContext) {
    holds_its_place_in(kchess_ui::text::Language::French, cx);
}

#[gpui_kit::test]
fn the_pages_hold_their_place_in_portuguese(cx: &mut gpui_kit::TestAppContext) {
    holds_its_place_in(kchess_ui::text::Language::Portuguese, cx);
}

#[gpui_kit::test]
fn the_pages_hold_their_place_in_arabic(cx: &mut gpui_kit::TestAppContext) {
    holds_its_place_in_letters(
        kchess_ui::text::Language::Arabic,
        '\u{0600}'..='\u{06FF}',
        cx,
    );
}

#[gpui_kit::test]
fn the_pages_hold_their_place_in_russian(cx: &mut gpui_kit::TestAppContext) {
    holds_its_place_in_letters(
        kchess_ui::text::Language::Russian,
        '\u{0400}'..='\u{04FF}',
        cx,
    );
}

#[gpui_kit::test]
fn the_pages_hold_their_place_in_hindi(cx: &mut gpui_kit::TestAppContext) {
    holds_its_place_in_letters(
        kchess_ui::text::Language::Hindi,
        '\u{0900}'..='\u{097F}',
        cx,
    );
}

fn holds_its_place_in_letters(
    language: kchess_ui::text::Language,
    letters: std::ops::RangeInclusive<char>,
    cx: &mut gpui_kit::TestAppContext,
) {
    let findings = every_page_in(language, cx, |label| {
        label.chars().any(|letter| letters.contains(&letter))
    });
    assert_no_findings(&findings);
}

fn written_only_in(language: kchess_ui::text::Language) -> std::collections::HashSet<String> {
    differing_from_english(language, false)
}

fn differing_from_english(
    language: kchess_ui::text::Language,
    english_side: bool,
) -> std::collections::HashSet<String> {
    use kchess_ui::text::{AREAS, Language, language_on_this_thread, use_language_on_this_thread};
    let labels_in = |language| {
        let before = language_on_this_thread();
        use_language_on_this_thread(Some(language));
        let labels: Vec<String> = AREAS
            .iter()
            .flat_map(|area| area.labels)
            .map(|label| label.text().to_string())
            .collect();
        use_language_on_this_thread(before);
        labels
    };
    let english = labels_in(Language::English);
    let translated = labels_in(language);
    english
        .into_iter()
        .zip(translated)
        .filter(|(english, translated)| english != translated)
        .map(|(english, translated)| if english_side { english } else { translated })
        .collect()
}

#[gpui_kit::test]
fn every_page_relabels_itself_when_the_language_changes(cx: &mut gpui_kit::TestAppContext) {
    use kchess_ui::text::{Language, use_language_on_this_thread};
    use_language_on_this_thread(Some(Language::English));
    let german = differing_from_english(Language::German, false);
    let english_only: std::collections::HashSet<String> =
        differing_from_english(Language::German, true)
            .into_iter()
            .filter(|english| !german.contains(english))
            .collect();
    let mut app = Harness::start(cx);
    let pages: Vec<Page> = Page::all().collect();
    for page in &pages {
        let page = *page;
        app.with_window(|window, cx| crate::shell::open(page, window, cx));
        app.settle();
    }
    app.with_window(|_, cx| kchess_ui_app::interface_language::choose(Some(Language::German), cx));
    app.settle();
    let mut left = Vec::new();
    for page in &pages {
        let page = *page;
        app.with_window(|window, cx| crate::shell::open(page, window, cx));
        app.settle();
        let elements = app.with_window(|window, _| reachable_controls(window.elements()));
        let name = page.info().label.text();
        left.extend(
            elements
                .iter()
                .filter(|element| element.visible())
                .flat_map(|element| [element.label(), element.value(), element.placeholder()])
                .flatten()
                .filter(|label| english_only.contains(*label))
                .map(|label| format!("{name}: {label}")),
        );
    }
    app.with_window(|_, cx| kchess_ui_app::interface_language::choose(None, cx));
    app.settle();
    use_language_on_this_thread(None);
    left.sort();
    left.dedup();
    assert!(
        left.is_empty(),
        "still in English after the switch:\n{}",
        left.join("\n")
    );
}

fn every_page_in(
    language: kchess_ui::text::Language,
    cx: &mut gpui_kit::TestAppContext,
    translated: impl Fn(&str) -> bool,
) -> Findings {
    use kchess_ui::text::use_language_on_this_thread;
    let mut app = Harness::start(cx);
    use_language_on_this_thread(Some(language));
    app.with_window(|_, cx| kchess_ui::direction::follow_language(cx));
    let home = Page::Dashboard.info().label.text();
    assert!(translated(&home), "{home}");
    let pages: Vec<(Page, gpui_kit::SharedString)> = Page::all()
        .map(|page| (page, page.info().label.text()))
        .collect();
    let mut findings = Findings::default();
    for &(width, height) in &SIZES {
        app.cx
            .simulate_window_resize(app.window, size(px(width), px(height)));
        let across = app.with_window(|window, _| window.viewport_size().width.as_f32());
        for (page, label) in &pages {
            let page = *page;
            app.with_window(|window, cx| crate::shell::open(page, window, cx));
            app.settle();
            let elements = app.with_window(|window, _| reachable_controls(window.elements()));
            let place = format!("{label} at {width}×{height}");
            assert!(
                elements
                    .iter()
                    .filter_map(ElementSnapshot::label)
                    .any(&translated),
                "{place}: no name in {language:?}"
            );
            check(&place, across, &elements, &mut findings);
            named_inside(&place, across, &elements, &mut findings);
            starts_on_its_side(&place, across, &home, language, &elements, &mut findings);
        }
    }
    use_language_on_this_thread(None);
    app.with_window(|_, cx| kchess_ui::direction::follow_language(cx));
    findings
}

fn starts_on_its_side(
    place: &str,
    across: f32,
    home: &str,
    language: kchess_ui::text::Language,
    elements: &[ElementSnapshot],
    findings: &mut Findings,
) {
    let centres: Vec<f32> = elements
        .iter()
        .filter(|element| element.visible() && element.label() == Some(home))
        .map(|element| f32::from(element.bounds().center().x))
        .collect();
    let on_its_side = |centre: &f32| (*centre > across / 2.) == language.is_right_to_left();
    if !centres.is_empty() && !centres.iter().any(on_its_side) {
        findings.problems.push(format!(
            "{place}: {home} is at {centres:?} of {across}, on the wrong side for {language:?}"
        ));
    }
}

fn named_inside(page: &str, width: f32, elements: &[ElementSnapshot], findings: &mut Findings) {
    for element in elements {
        let named = element.label().is_some_and(|label| !label.is_empty());
        let bounds = element.bounds();
        if element.visible()
            && named
            && element.role().is_some()
            && (f32::from(bounds.left()) < -0.5 || f32::from(bounds.right()) > width + 0.5)
        {
            findings.problems.push(format!(
                "{page}: {} runs past the window ({bounds:?})",
                describe(element)
            ));
        }
    }
}

fn check(page: &str, width: f32, elements: &[ElementSnapshot], findings: &mut Findings) {
    let controls: Vec<&ElementSnapshot> = elements
        .iter()
        .filter(|e| e.visible() && e.role().is_some_and(|role| CONTROLS.contains(&role)))
        .collect();
    for (index, control) in controls.iter().enumerate() {
        let name = describe(control);
        let bounds = control.bounds();
        if control.label().is_none_or(str::is_empty) {
            findings
                .problems
                .push(format!("{page}: {name} has no name"));
        }
        if f32::from(bounds.left()) < -0.5 || f32::from(bounds.right()) > width + 0.5 {
            findings.problems.push(format!(
                "{page}: {name} is cut off at the side ({bounds:?})"
            ));
        }
        let reach = if control
            .role()
            .is_some_and(|role| TYPED_FIELDS.contains(&role))
        {
            bounds.size.width
        } else {
            bounds.size.width.min(bounds.size.height)
        };
        if f32::from(reach) < 24. {
            findings
                .small
                .push(format!("{page}: {name} {:?}", bounds.size));
        }
        for other in &controls[index + 1..] {
            let (a, b) = (bounds, other.bounds());
            let across = f32::from(a.right().min(b.right()) - a.left().max(b.left()));
            let down = f32::from(a.bottom().min(b.bottom()) - a.top().max(b.top()));
            let nested = contains(a, b) || contains(b, a);
            if across > 1. && down > 1. && !nested {
                findings
                    .problems
                    .push(format!("{page}: {name} overlaps {}", describe(other)));
            }
        }
    }
    check_rows_beside_pill_bars(page, elements, findings);
}

fn check_rows_beside_pill_bars(page: &str, elements: &[ElementSnapshot], findings: &mut Findings) {
    let shown = |role: Role| {
        elements
            .iter()
            .filter(move |e| e.visible() && e.role() == Some(role))
    };
    for bar in shown(Role::TabList) {
        let row = bar.bounds();
        for control in shown(Role::Button).chain(shown(Role::ComboBox)) {
            let bounds = control.bounds();
            let middle = f32::from(bounds.center().y - row.center().y).abs();
            let apart = f32::from((bounds.left() - row.right()).max(row.left() - bounds.right()));
            if contains(row, bounds) || middle > 2. || apart > 320. {
                continue;
            }
            if f32::from(bounds.size.height - row.size.height).abs() > 0.5 {
                findings.problems.push(format!(
                    "{page}: {} is {:?} tall beside a bar of pills {:?} tall",
                    describe(control),
                    bounds.size.height,
                    row.size.height
                ));
            }
        }
    }
}

fn contains(
    outer: gpui_kit::Bounds<gpui_kit::Pixels>,
    inner: gpui_kit::Bounds<gpui_kit::Pixels>,
) -> bool {
    outer.left() <= inner.left()
        && outer.top() <= inner.top()
        && outer.right() >= inner.right()
        && outer.bottom() >= inner.bottom()
}

fn describe(control: &ElementSnapshot) -> String {
    match control.label() {
        Some(label) => format!("{:?} {label:?}", control.role()),
        None => format!("{:?} {:?}", control.role(), control.path().last()),
    }
}
fn spoken_tree(app: &mut Harness) -> Vec<(String, String, String, Option<u64>)> {
    app.with_window(super::draw);
    let tree = app
        .with_window(|window, _| window.debug_a11y_tree_json())
        .expect("a screen reader is connected");
    let tree: serde_json::Value = serde_json::from_str(&tree).expect("the tree is JSON");
    let text = |aria: &serde_json::Value, key: &str| {
        aria.get(key)
            .and_then(serde_json::Value::as_str)
            .unwrap_or_default()
            .to_string()
    };
    tree["nodes"]
        .as_object()
        .expect("the tree's nodes")
        .values()
        .map(|node| {
            let aria = &node["aria"];
            (
                text(aria, "role"),
                text(aria, "label"),
                text(aria, "value"),
                aria.get("level").and_then(serde_json::Value::as_u64),
            )
        })
        .collect()
}

#[gpui_kit::test]
fn every_page_reads_its_headings_and_text_to_a_screen_reader(cx: &mut gpui_kit::TestAppContext) {
    let mut app = Harness::start(cx);
    gpui_kit::VisualTestContext::from_window(app.window, &app.cx)
        .simulate_accessibility_activation();
    let (width, height) = SIZES[2];
    app.cx
        .simulate_window_resize(app.window, size(px(width), px(height)));
    let mut missing = Vec::new();
    let mut sections = 0;
    for page in Page::all().filter(|page| *page != Page::Settings) {
        let label = page.info().label.text();
        app.with_window(|window, cx| crate::shell::open(page, window, cx));
        app.settle();
        let nodes = spoken_tree(&mut app);
        let headings = |level: u64| {
            nodes
                .iter()
                .filter(move |(role, _, _, at)| role == "Heading" && *at == Some(level))
        };
        let names_page = |name: &String| {
            *name == *label
                || name
                    .strip_prefix(&*label)
                    .is_some_and(|tab| tab.starts_with(" › "))
        };
        if !headings(1).any(|(_, name, _, _)| names_page(name)) {
            missing.push(format!("{label}: no level-1 heading naming it"));
        }
        if headings(2).any(|(_, name, _, _)| name.is_empty()) {
            missing.push(format!("{label}: a heading with no name"));
        }
        sections += headings(2).count();
    }
    assert!(missing.is_empty(), "{}", missing.join("\n"));
    assert!(
        sections > 10,
        "only {sections} section headings on every page"
    );
}

#[gpui_kit::test]
fn the_analysis_board_reads_its_evaluation_to_a_screen_reader(cx: &mut gpui_kit::TestAppContext) {
    let mut app = Harness::start(cx);
    gpui_kit::VisualTestContext::from_window(app.window, &app.cx)
        .simulate_accessibility_activation();
    app.with_window(|window, cx| crate::shell::open(Page::Analysis, window, cx));
    app.settle();
    let nodes = spoken_tree(&mut app);
    let meters: Vec<_> = nodes
        .iter()
        .filter(|(role, name, _, _)| role == "Meter" && name == "Evaluation")
        .collect();
    assert!(
        !meters.is_empty() && meters.iter().all(|(_, _, value, _)| !value.is_empty()),
        "{meters:?}"
    );
}
