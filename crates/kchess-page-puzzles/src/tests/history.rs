use std::cell::Cell;
use std::collections::{BTreeMap, BTreeSet};
use std::rc::Rc;

use gpui_kit::test::{TestQueryExt as _, TestWindowExt as _};
use gpui_kit::{
    AppContext as _, Bounds, InputEvent as _, Pixels, ScrollDelta, ScrollEvent, TestAppContext,
    point, px, size,
};
use kchess_contracts::calls;
use kchess_contracts::types::{PuzzleActivityEntry, PuzzleAttempt, PuzzleProgress, Reply};
use kchess_ui_app::fixtures::signed_in;
use kchess_ui_app::prefs::{self, ViewPreference};
use kchess_ui_nav::page::{PageTab as _, PageView as _};
use serde_json::json;

use super::train::deal;
use super::{Page, Tab, mate_in_one, open};

const ROWS: usize = 200;
const NOON: i64 = 1_700_000_000_000;

fn attempts(count: usize) -> Vec<PuzzleAttempt> {
    (0..count)
        .map(|n| {
            let missed = n % 10 == 0;
            let mut puzzle = mate_in_one(&format!("Hist{n}"));
            if n % 7 == 0 {
                puzzle.themes.clear();
            }
            serde_json::from_value(json!({
                "id": n, "at": NOON - n as i64 * 3_600_000, "day": "2023-11-14",
                "puzzle": puzzle, "mode": "practice", "retry": false,
                "outcome": if missed { "missed" } else { "solved" }, "hinted": false,
                "found": 1, "total": 1, "wrong": u32::from(missed),
            }))
            .expect("an attempt")
        })
        .collect()
}

fn history(cx: &mut TestAppContext, count: usize) -> Page {
    let mut page = open(cx, Tab::History, |core| {
        deal(core, vec![mate_in_one("Puz01")]);
        core.answer::<calls::PuzzleProgress>(PuzzleProgress {
            recent: attempts(count),
            ..PuzzleProgress::default()
        });
    });
    page.driver = page.driver.with_next_frame();
    settled(&mut page);
    page
}

fn settled(page: &mut Page) {
    for _ in 0..4 {
        page.drawn(|_, _| {});
    }
}

fn made(page: &mut Page) -> BTreeMap<usize, Bounds<Pixels>> {
    page.drawn(|window, _| {
        window
            .elements()
            .into_iter()
            .filter_map(|element| {
                let id = element.path().last()?.to_string();
                let row = id.strip_prefix("puzzle-retry-")?.parse().ok()?;
                Some((row, element.bounds()))
            })
            .collect()
    })
}

fn focused(page: &mut Page) -> Option<String> {
    page.drawn(|window, _| {
        window
            .elements()
            .into_iter()
            .find(|element| element.try_focused() == Ok(Some(true)))
            .and_then(|element| Some(element.path().last()?.to_string()))
    })
}

fn wheel(page: &mut Page, by: Pixels) {
    page.in_window(|window, cx| {
        let area = window.viewport_size();
        let event = ScrollEvent {
            position: point(area.width / 2., area.height / 2.),
            delta: ScrollDelta::Pixels(point(px(0.), by)),
            ..Default::default()
        };
        window.dispatch_event(event.to_platform_input(), cx);
    });
}

fn resized(page: &mut Page, width: f32, height: f32) {
    let window = page.window.into();
    page.app
        .cx()
        .simulate_window_resize(window, size(px(width), px(height)));
    settled(page);
}

fn in_window(page: &mut Page, row: Bounds<Pixels>) -> bool {
    let whole = page.drawn(|window, _| window.viewport_size());
    fits(whole.height, row)
}

fn fits(height: Pixels, row: Bounds<Pixels>) -> bool {
    row.top() >= px(0.) && row.bottom() <= height
}

fn every_row_is_reached_and_nothing_jumps(page: &mut Page, rows: usize) {
    let height = page.drawn(|window, _| window.viewport_size().height);
    wheel(page, px(99_999.));
    settled(page);
    for by in [px(-240.), px(240.)] {
        let mut seen = BTreeSet::new();
        let mut before = made(page);
        for step in 0.. {
            assert!(step < 500, "the list never ends");
            for (row, bounds) in &before {
                if fits(height, *bounds) {
                    seen.insert(*row);
                }
            }
            wheel(page, by);
            let after = made(page);
            assert!(after.len() < rows, "all {rows} rows were made");
            let moved: Vec<f32> = before
                .iter()
                .filter(|(_, was)| was.bottom() > -height && was.top() < height * 2.)
                .filter_map(|(row, was)| Some(f32::from(after.get(row)?.top() - was.top())))
                .collect();
            let least = moved.iter().copied().fold(f32::MAX, f32::min);
            let most = moved.iter().copied().fold(f32::MIN, f32::max);
            assert!(most - least < 1., "rows drifted apart: {least} {most}");
            if most.abs() < 0.5 && least.abs() < 0.5 {
                break;
            }
            before = after;
        }
        assert_eq!(seen.len(), rows, "every row comes into view");
    }
}

#[gpui_kit::test]
fn a_long_history_makes_only_the_rows_in_view(cx: &mut TestAppContext) {
    let mut page = history(cx, ROWS);
    let first = made(&mut page);
    assert!(first.contains_key(&0));
    assert!(first.len() < 80, "{} of {ROWS} rows were made", first.len());
    every_row_is_reached_and_nothing_jumps(&mut page, ROWS);
    wheel(&mut page, px(-99_999.));
    let last = made(&mut page);
    assert!(last.len() < 80, "{} of {ROWS} rows were made", last.len());
    assert!(in_window(&mut page, last[&(ROWS - 1)]));
}

#[gpui_kit::test]
fn a_short_history_is_made_whole(cx: &mut TestAppContext) {
    let mut page = history(cx, 20);
    assert_eq!(made(&mut page).len(), 20);
}

#[gpui_kit::test]
fn a_narrow_or_enlarged_history_reaches_every_row(cx: &mut TestAppContext) {
    let mut page = history(cx, ROWS);
    resized(&mut page, 700., 900.);
    every_row_is_reached_and_nothing_jumps(&mut page, ROWS);
    wheel(&mut page, px(-3000.));
    page.in_window(|window, _| window.set_zoom(2.));
    settled(&mut page);
    every_row_is_reached_and_nothing_jumps(&mut page, ROWS);
}

#[gpui_kit::test]
fn tab_walks_the_history_past_the_rows_in_view(cx: &mut TestAppContext) {
    let mut page = history(cx, 100);
    let mut walked = BTreeSet::new();
    for _ in 0..260 {
        if let Some(row) = focused(&mut page).and_then(|id| {
            id.strip_prefix("puzzle-retry-")
                .and_then(|row| row.parse::<usize>().ok())
        }) {
            walked.insert(row);
        }
        page.press("tab");
    }
    assert_eq!(walked.len(), 100, "Tab reached every row");
}

#[gpui_kit::test]
fn shift_tab_from_the_top_reaches_the_last_row_and_walks_up_the_history(cx: &mut TestAppContext) {
    let mut page = history(cx, ROWS);
    let mut walked = Vec::new();
    for _ in 0..20 {
        page.press("shift-tab");
        walked.extend(focused(&mut page).and_then(|id| {
            id.strip_prefix("puzzle-retry-")
                .and_then(|row| row.parse::<usize>().ok())
        }));
    }
    assert!(walked.len() >= 5, "{walked:?}");
    let expected: Vec<usize> = (0..ROWS).rev().take(walked.len()).collect();
    assert_eq!(walked, expected);
}

#[gpui_kit::test]
fn a_row_with_the_keys_keeps_them_when_scrolled_away(cx: &mut TestAppContext) {
    let mut page = history(cx, ROWS);
    for _ in 0..60 {
        if focused(&mut page).as_deref() == Some("puzzle-retry-3") {
            break;
        }
        page.press("tab");
    }
    wheel(&mut page, px(-6000.));
    settled(&mut page);
    let away = made(&mut page)[&3];
    assert!(!in_window(&mut page, away));
    assert_eq!(focused(&mut page).as_deref(), Some("puzzle-retry-3"));
    page.press("tab");
    page.press("tab");
    assert_eq!(focused(&mut page).as_deref(), Some("puzzle-retry-4"));
}

#[gpui_kit::test]
fn a_filter_chosen_far_down_leaves_its_rows_in_view(cx: &mut TestAppContext) {
    let mut page = history(cx, ROWS);
    wheel(&mut page, px(-99_999.));
    settled(&mut page);
    page.in_window(|_, cx| {
        prefs::set(cx, ViewPreference::PuzzleHistoryUnsolved(Some(true)));
    });
    page.on_page(|_, _, cx| cx.notify());
    settled(&mut page);
    let missed = made(&mut page);
    assert_eq!(missed.len(), ROWS / 10);
    let height = page.drawn(|window, _| window.viewport_size().height);
    assert!(missed.values().any(|row| fits(height, *row)));
    wheel(&mut page, px(-99_999.));
    let last = made(&mut page)[&(ROWS / 10 - 1)];
    assert!(in_window(&mut page, last));
}

#[gpui_kit::test]
fn scrolling_back_from_a_leap_to_the_end_moves_the_rows_by_the_wheel(cx: &mut TestAppContext) {
    let mut page = history(cx, ROWS);
    wheel(&mut page, px(-99_999.));
    let height = page.drawn(|window, _| window.viewport_size().height);
    for _ in 0..30 {
        let before = made(&mut page);
        wheel(&mut page, px(120.));
        let after = made(&mut page);
        for (row, was) in before.iter().filter(|(_, was)| fits(height, **was)) {
            let moved = after[row].top() - was.top();
            assert!((moved - px(120.)).abs() < px(1.), "row {row} moved {moved}");
        }
    }
}

#[gpui_kit::test]
fn a_history_that_grows_holds_its_place(cx: &mut TestAppContext) {
    let mut page = history(cx, 100);
    wheel(&mut page, px(-2000.));
    let before = made(&mut page);
    let older: Vec<PuzzleActivityEntry> = (0..100)
        .map(|n| {
            serde_json::from_value(json!({
                "date": NOON - 1_000_000_000 - n * 60_000, "win": true,
                "puzzle": mate_in_one(&format!("Old{n}")),
            }))
            .expect("an entry")
        })
        .collect();
    page.script
        .answer::<calls::PuzzleActivity>(Reply::Done(older))
        .answer::<calls::LoadData>(signed_in(&["alice"]));
    page.in_window(|_, cx| {
        kchess_ui_app::accounts::handle(cx).update(cx, |accounts, cx| accounts.refresh(cx));
    });
    settled(&mut page);
    let after = made(&mut page);
    let row = *before.keys().nth(before.len() / 2).expect("a row");
    assert_eq!(after[&row], before[&row], "the rows in view stay put");
    wheel(&mut page, px(-99_999.));
    settled(&mut page);
    let last = made(&mut page)[&199];
    assert!(in_window(&mut page, last));
}

#[gpui_kit::test]
fn a_history_left_and_opened_again_starts_at_its_top(cx: &mut TestAppContext) {
    let mut page = history(cx, ROWS);
    for leave in ["tab", "page"] {
        wheel(&mut page, px(-3000.));
        let first = made(&mut page)[&0];
        assert!(!in_window(&mut page, first), "scrolled by {leave}");
        if leave == "tab" {
            page.in_window(|_, cx| Tab::Train.store(cx));
            settled(&mut page);
            page.in_window(|_, cx| Tab::History.store(cx));
        } else {
            let this = page.page.clone();
            page.in_window(|window, cx| crate::PuzzlesPage::hidden(&this, window, cx));
            page.show();
        }
        settled(&mut page);
        let first = made(&mut page)[&0];
        assert!(in_window(&mut page, first), "at the top after the {leave}");
    }
}

fn made_in_the_first_frame(page: &mut Page, by: Pixels) -> Vec<(usize, Bounds<Pixels>)> {
    let window = page.window.into();
    page.app
        .cx()
        .update_window(window, |_, window, cx| {
            let area = window.viewport_size();
            let event = ScrollEvent {
                position: point(area.width / 2., area.height / 2.),
                delta: ScrollDelta::Pixels(point(px(0.), by)),
                ..Default::default()
            };
            window.dispatch_event(event.to_platform_input(), cx);
            window.render_frame(cx);
            window
                .elements()
                .into_iter()
                .filter_map(|element| {
                    let id = element.path().last()?.to_string();
                    let row = id.strip_prefix("puzzle-retry-")?.parse().ok()?;
                    Some((row, element.bounds()))
                })
                .filter(|(_, bounds)| fits(area.height, *bounds))
                .collect()
        })
        .expect("the window")
}

#[gpui_kit::test]
fn a_wheel_past_either_end_never_shows_an_empty_list(cx: &mut TestAppContext) {
    let mut page = history(cx, ROWS);
    for (to_the_end, further) in [(-99_999., -2500.), (99_999., 2500.)] {
        wheel(&mut page, px(to_the_end));
        settled(&mut page);
        let at_rest = made_in_the_first_frame(&mut page, px(0.));
        assert!(!at_rest.is_empty());
        let past = made_in_the_first_frame(&mut page, px(further));
        assert_eq!(past, at_rest, "the rows at the end stay drawn");
        settled(&mut page);
    }
}

#[gpui_kit::test]
fn a_filter_chosen_far_down_shows_its_rows_in_the_first_frame(cx: &mut TestAppContext) {
    let mut page = history(cx, ROWS);
    wheel(&mut page, px(-99_999.));
    settled(&mut page);
    let window = page.window.into();
    let this = page.page.clone();
    page.app
        .cx()
        .update_window(window, |_, _, cx| {
            prefs::set(cx, ViewPreference::PuzzleHistoryUnsolved(Some(true)));
            this.update(cx, |_, cx| cx.notify());
        })
        .expect("the window");
    assert!(!made_in_the_first_frame(&mut page, px(0.)).is_empty());
}

#[gpui_kit::test]
fn any_mix_of_sizes_zooms_and_scrolls_comes_to_rest_without_gaps(cx: &mut TestAppContext) {
    let mut page = history(cx, ROWS);
    let list = page.read(|page| page.history.clone()).expect("the history");
    let told = Rc::new(Cell::new(0));
    let count = Rc::clone(&told);
    let _watching =
        page.in_window(|_, cx| cx.observe(&list, move |_, _| count.set(count.get() + 1)));
    let mut seed = 7_u64;
    let mut any = |choices: &[f32]| {
        seed = seed
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        choices[(seed >> 33) as usize % choices.len()]
    };
    for step in 0..60 {
        match any(&[0., 1., 2., 3., 4.]) as u8 {
            0 => {
                let (width, height) = (any(&[420., 700., 1100., 1900.]), any(&[60., 300., 1400.]));
                resized(&mut page, width, height);
            }
            1 => {
                let zoom = any(&[0.6, 1., 1.7, 2.5]);
                page.in_window(|window, _| window.set_zoom(zoom));
            }
            _ => wheel(
                &mut page,
                px(any(&[-99_999., -4000., -900., -70., 70., 2500., 99_999.])),
            ),
        }
        settled(&mut page);
        settled(&mut page);
        told.set(0);
        let rows = made(&mut page);
        assert_eq!(
            made(&mut page),
            rows,
            "step {step}: the rows moved by themselves"
        );
        assert_eq!(
            told.get(),
            0,
            "step {step}: the list keeps drawing itself again"
        );
        let height = page.drawn(|window, _| window.viewport_size().height);
        let seen: Vec<usize> = rows
            .iter()
            .filter(|(_, row)| row.bottom() > px(0.) && row.top() < height)
            .map(|(row, _)| *row)
            .collect();
        if let (Some(first), Some(last)) = (seen.first(), seen.last()) {
            assert_eq!(seen.len(), last - first + 1, "step {step}: {seen:?}");
            let from_the_top = *first == 0 || rows[first].top() < px(60.);
            let to_the_end = *last == ROWS - 1 || rows[last].bottom() > height - px(60.);
            assert!(
                from_the_top && to_the_end,
                "step {step}: {seen:?} of {height}"
            );
        }
    }
}
