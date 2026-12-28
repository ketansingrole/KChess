use std::cell::Cell;
use std::collections::{BTreeMap, BTreeSet};
use std::rc::Rc;
use std::time::Duration;

use gpui_kit::test::TestQueryExt as _;
use gpui_kit::{
    Bounds, InputEvent as _, ScrollDelta, ScrollEvent, TestAppContext, point, px, size,
};
use kchess_contracts::types::BroadcastPlayer;

use super::broadcasts::{ROUND, boards, broadcasts_with, open_tour, round_update};
use super::*;

const PLAYERS: usize = 300;

fn entrants(count: usize) -> Vec<BroadcastPlayer> {
    (0..count)
        .map(|n| {
            let mut player = json!({
                "id": format!("p{n}"), "name": format!("Player {n}"), "rating": 2700 - n,
            });
            if n % 3 == 0 {
                player["title"] = json!("FM");
                player["federation"] = json!("NOR");
                player["score"] = json!(4.5);
                player["played"] = json!(7);
            }
            from(player)
        })
        .collect()
}

fn players(cx: &mut TestAppContext, count: usize) -> Watch {
    let mut page = broadcasts_with(cx, |script| {
        script.answer::<calls::BroadcastPlayers>(entrants(count));
    });
    page.driver = page.driver.with_next_frame();
    open_tour(&mut page);
    page.click_label("Players");
    settled(&mut page);
    page
}

fn settled(page: &mut Watch) {
    for _ in 0..4 {
        page.drawn(|_, _| {});
    }
}

fn made(page: &mut Watch) -> BTreeMap<usize, Bounds<Pixels>> {
    page.drawn(|window, _| {
        window
            .elements()
            .into_iter()
            .filter_map(|element| {
                let id = element.path().last()?.to_string();
                let row = id.strip_prefix("broadcast-player-")?.parse().ok()?;
                Some((row, element.bounds()))
            })
            .collect()
    })
}

fn focused(page: &mut Watch) -> Option<usize> {
    page.drawn(|window, _| {
        window
            .elements()
            .into_iter()
            .find(|element| element.try_focused() == Ok(Some(true)))
            .and_then(|element| {
                let id = element.path().last()?.to_string();
                id.strip_prefix("broadcast-player-")?.parse().ok()
            })
    })
}

fn wheel(page: &mut Watch, by: Pixels) {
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

fn in_window(page: &mut Watch, row: Bounds<Pixels>) -> bool {
    let whole = page.drawn(|window, _| window.viewport_size());
    fits(whole.height, row)
}

fn fits(height: Pixels, row: Bounds<Pixels>) -> bool {
    row.top() >= px(0.) && row.bottom() <= height
}

fn every_player_is_reached_and_nothing_jumps(page: &mut Watch, players: usize) {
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
            assert!(after.len() < players, "all {players} players were made");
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
        assert_eq!(seen.len(), players, "every player comes into view");
    }
}

#[gpui_kit::test]
fn a_big_event_makes_only_the_players_in_view(cx: &mut TestAppContext) {
    let mut page = players(cx, PLAYERS);
    let first = made(&mut page);
    assert!(first.contains_key(&0));
    assert!(first.len() < 100, "{} players were made", first.len());
    every_player_is_reached_and_nothing_jumps(&mut page, PLAYERS);
    wheel(&mut page, px(-99_999.));
    let last = made(&mut page);
    assert!(last.len() < 100, "{} players were made", last.len());
    assert!(in_window(&mut page, last[&(PLAYERS - 1)]));
    page.click(("broadcast-player", PLAYERS - 2));
    let asked = page.script.calls::<calls::BroadcastPlayerGames>();
    assert_eq!(asked[0][1], json!(format!("p{}", PLAYERS - 2)));
}

#[gpui_kit::test]
fn a_small_event_makes_every_player(cx: &mut TestAppContext) {
    let mut page = players(cx, 20);
    assert_eq!(made(&mut page).len(), 20);
}

#[gpui_kit::test]
fn a_narrow_or_enlarged_page_reaches_every_player(cx: &mut TestAppContext) {
    let mut page = players(cx, PLAYERS);
    let window = page.window.into();
    page.app
        .cx()
        .simulate_window_resize(window, size(px(500.), px(800.)));
    settled(&mut page);
    every_player_is_reached_and_nothing_jumps(&mut page, PLAYERS);
    wheel(&mut page, px(-3000.));
    page.in_window(|window, _| window.set_zoom(2.));
    settled(&mut page);
    every_player_is_reached_and_nothing_jumps(&mut page, PLAYERS);
}

#[gpui_kit::test]
fn tab_walks_the_players_past_the_ones_in_view(cx: &mut TestAppContext) {
    let mut page = players(cx, 150);
    let mut walked = BTreeSet::new();
    for _ in 0..220 {
        walked.extend(focused(&mut page));
        page.press("tab");
    }
    assert_eq!(walked.len(), 150, "Tab reached every player");
}

#[gpui_kit::test]
fn shift_tab_from_the_top_reaches_the_last_player_and_walks_up_the_list(cx: &mut TestAppContext) {
    let mut page = players(cx, PLAYERS);
    let mut walked = Vec::new();
    for _ in 0..20 {
        page.press("shift-tab");
        walked.extend(focused(&mut page));
    }
    assert!(walked.len() >= 5, "{walked:?}");
    let expected: Vec<usize> = (0..PLAYERS).rev().take(walked.len()).collect();
    assert_eq!(walked, expected);
}

#[gpui_kit::test]
fn a_player_with_the_keys_keeps_them_when_scrolled_away(cx: &mut TestAppContext) {
    let mut page = players(cx, PLAYERS);
    for _ in 0..80 {
        if focused(&mut page) == Some(3) {
            break;
        }
        page.press("tab");
    }
    wheel(&mut page, px(-6000.));
    settled(&mut page);
    let away = made(&mut page)[&3];
    assert!(!in_window(&mut page, away));
    assert_eq!(focused(&mut page), Some(3));
    page.press("tab");
    assert_eq!(focused(&mut page), Some(4));
}

#[gpui_kit::test]
fn players_read_again_late_hold_the_place_and_fewer_leave_the_last_in_view(
    cx: &mut TestAppContext,
) {
    let mut page = players(cx, 150);
    for count in [PLAYERS, 40] {
        wheel(&mut page, px(99_999.));
        page.script
            .answer::<calls::BroadcastPlayers>(entrants(count));
        let slow = page.script.hold::<calls::BroadcastPlayers>();
        page.click_label("Players");
        wheel(&mut page, px(-2000.));
        let before = made(&mut page);
        drop(slow);
        settled(&mut page);
        let after = made(&mut page);
        if count == PLAYERS {
            let row = *before.keys().nth(before.len() / 2).expect("a row");
            assert_eq!(after[&row], before[&row], "the rows in view stay put");
        }
        wheel(&mut page, px(-99_999.));
        settled(&mut page);
        let last = made(&mut page)[&(count - 1)];
        assert!(in_window(&mut page, last));
    }
}

#[gpui_kit::test]
fn a_page_left_and_opened_again_starts_at_its_top(cx: &mut TestAppContext) {
    let mut page = players(cx, PLAYERS);
    wheel(&mut page, px(-3000.));
    let first = made(&mut page)[&0];
    assert!(!in_window(&mut page, first));
    let this = page.page.clone();
    page.in_window(|window, cx| {
        <WatchPage as kchess_ui_nav::page::PageView>::hidden(&this, window, cx);
    });
    page.show();
    settled(&mut page);
    let first = made(&mut page)[&0];
    assert!(in_window(&mut page, first));
}

#[gpui_kit::test]
fn running_clocks_redraw_the_page_only_with_a_game_open(cx: &mut TestAppContext) {
    let mut page = players(cx, 20);
    let told = Rc::new(Cell::new(0));
    let (count, this) = (Rc::clone(&told), page.page.clone());
    let _watching =
        page.in_window(|_, cx| cx.observe(&this, move |_, _| count.set(count.get() + 1)));
    let told_in_two_seconds = |page: &mut Watch| {
        page.settle();
        told.set(0);
        for _ in 0..4 {
            page.wait(Duration::from_millis(500));
        }
        told.get()
    };
    assert!(page.read(|page| page.broadcasts.ticking()));
    assert_eq!(told_in_two_seconds(&mut page), 0, "no clock is on the list");
    page.click(("broadcast-tabs", 0usize));
    assert_eq!(told_in_two_seconds(&mut page), 0, "nor on the boards");
    page.click(("broadcast-cell", 0usize));
    page.emit(round_update(ROUND, "round002", boards(), None));
    assert!(told_in_two_seconds(&mut page) >= 4, "the open game's run");
}
