use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;

use gpui_kit::test::TestQueryExt as _;
use gpui_kit::{Bounds, InputEvent as _, Pixels, Point, ScrollDelta, ScrollEvent, point, px, size};

use super::{Board, open};
use crate::game::tree::{TreeNode, child_path, path_of};

const COMMENT: &str = "White keeps the pressure on the queenside and prepares the break in the centre, \
    which Black can only meet by giving up the bishop pair or by waiting for the endgame.";

fn written(ply: usize, san: &str, numbered: bool) -> String {
    match (ply % 2, numbered) {
        (0, _) => format!("{}. {san} ", ply / 2 + 1),
        (_, true) => format!("{}... {san} ", ply / 2 + 1),
        _ => format!("{san} "),
    }
}

fn variation(from: usize, plies: usize) -> String {
    let mut line = "( ".to_string();
    for step in 0..plies {
        let ply = from + step;
        let san = [["Nc3", "Nc6"], ["Nb1", "Nb8"]][step / 2 % 2][ply % 2];
        line += &written(ply, san, step == 0);
    }
    line.push_str(") ");
    line
}

fn game(plies: usize, variations: usize) -> String {
    let mut pgn = String::new();
    for ply in 0..plies {
        pgn += &written(ply, ["Nf3", "Nf6", "Ng1", "Ng8"][ply % 4], true);
        if ply % 5 == 0 {
            write!(pgn, "{{ {} }} ", &COMMENT[..40 + ply * 7 % 120]).unwrap();
        }
        if ply % 4 < 2 && variations > 0 {
            pgn += &variation(ply, 1 + (variations + ply) % (variations * 2));
        }
    }
    pgn.push('*');
    pgn
}

fn one_long_variation(plies: usize) -> String {
    format!("1. Nf3 {}1... Nf6 *", variation(0, plies))
}

fn paths(node: &TreeNode, path: &str, all: &mut BTreeSet<String>) {
    for child in &node.children {
        let path = child_path(path, &child.uci);
        paths(child, &path, all);
        all.insert(path);
    }
}

fn loaded(cx: &mut gpui_kit::TestAppContext, pgn: &str) -> (Board, BTreeSet<String>) {
    let mut board = Board(open(cx).0.with_next_frame());
    board.load(pgn);
    settled(&mut board);
    let mut all = BTreeSet::new();
    board.read(|page| paths(&page.root, "", &mut all));
    (board, all)
}

fn settled(board: &mut Board) {
    for _ in 0..4 {
        board.drawn(|_, _| {});
    }
}

fn made(board: &mut Board) -> BTreeMap<String, Bounds<Pixels>> {
    board.drawn(|window, _| {
        window
            .elements()
            .into_iter()
            .filter_map(|element| {
                let id = element.path().last()?.to_string();
                let path = id.strip_prefix("tree-")?;
                (!path.starts_with("number-")).then(|| (path.to_string(), element.bounds()))
            })
            .collect()
    })
}

fn list(board: &mut Board) -> Bounds<Pixels> {
    board.read(|page| page.moves_in_view.scroll.bounds())
}

fn in_list(list: Bounds<Pixels>, chip: Bounds<Pixels>) -> bool {
    chip.top() >= list.top() - px(0.5) && chip.bottom() <= list.bottom() + px(0.5)
}

fn focused(board: &mut Board) -> Option<String> {
    board.drawn(|window, _| {
        window
            .elements()
            .into_iter()
            .find(|element| element.try_focused() == Ok(Some(true)))
            .and_then(|element| Some(element.path().last()?.to_string()))
    })
}

fn resized(board: &mut Board, width: f32, height: f32) {
    let window = board.0.window.into();
    let size = size(px(width), px(height));
    board.0.app.cx().simulate_window_resize(window, size);
    settled(board);
}

fn wheel(board: &mut Board, by: Pixels) {
    let position = list(board).center();
    wheel_at(board, position, by);
}

fn wheel_at(board: &mut Board, position: Point<Pixels>, by: Pixels) {
    board.in_window(|window, cx| {
        let event = ScrollEvent {
            position,
            delta: ScrollDelta::Pixels(point(px(0.), by)),
            ..Default::default()
        };
        window.dispatch_event(event.to_platform_input(), cx);
    });
}

fn assert_shown_in_view(board: &mut Board, path: &str) {
    settled(board);
    let list = list(board);
    let made = made(board);
    let moves = path.split(' ').count();
    let chip = made
        .get(path)
        .unwrap_or_else(|| panic!("move {moves} of its line is not made"));
    assert!(
        in_list(list, *chip),
        "move {moves} of its line, at {chip:?}, is outside {list:?}"
    );
}

#[gpui_kit::test]
fn a_big_tree_makes_only_the_moves_in_view(cx: &mut gpui_kit::TestAppContext) {
    let (mut board, all) = loaded(cx, &game(400, 12));
    assert!(all.len() > 2000, "{} moves", all.len());
    for at_the_end in [false, true] {
        if at_the_end {
            board.click("analysis-end");
            settled(&mut board);
        }
        let made = made(&mut board).len();
        assert!((20..500).contains(&made), "{made} moves made");
    }
}

#[gpui_kit::test]
fn one_long_variation_makes_only_its_moves_in_view(cx: &mut gpui_kit::TestAppContext) {
    let (mut board, all) = loaded(cx, &one_long_variation(1000));
    assert!(all.len() > 1000, "{} moves", all.len());
    let made = made(&mut board).len();
    assert!((20..700).contains(&made), "{made} moves made");
    let deep = all
        .iter()
        .max_by_key(|path| path.len())
        .cloned()
        .expect("a move");
    board.act(|page, cx| page.go_to(&deep, cx));
    assert_shown_in_view(&mut board, &deep);
    board.click("analysis-back");
    let before = board.read(|page| page.path.clone());
    assert!(before.len() < deep.len());
    assert_shown_in_view(&mut board, &before);
}

#[gpui_kit::test]
fn every_move_is_reached_by_scrolling_and_nothing_jumps(cx: &mut gpui_kit::TestAppContext) {
    let (mut board, all) = loaded(cx, &game(120, 12));
    let list = list(&mut board);
    let step = px(120.);
    board.click("analysis-end");
    settled(&mut board);
    for by in [step, -step] {
        let mut seen = BTreeSet::new();
        let mut before = made(&mut board);
        loop {
            seen.extend(
                before
                    .iter()
                    .filter(|(_, chip)| in_list(list, **chip))
                    .map(|(path, _)| path.clone()),
            );
            wheel(&mut board, by);
            let after = made(&mut board);
            let moved: Vec<Pixels> = before
                .iter()
                .filter(|(_, chip)| in_list(list, **chip))
                .filter_map(|(path, chip)| Some(after.get(path)?.top() - chip.top()))
                .collect();
            let (least, most) = moved
                .iter()
                .fold((px(9999.), px(-9999.)), |(least, most), by| {
                    (least.min(*by), most.max(*by))
                });
            assert!(most - least < px(1.), "moves drifted apart: {least} {most}");
            if most.abs() < px(0.5) {
                break;
            }
            let at_an_end = most.abs() < step - px(1.);
            assert!(
                at_an_end || (most - by).abs() < px(1.),
                "a wheel of {by} moved the list by {most}"
            );
            before = after;
        }
        if by < px(0.) {
            let missed: Vec<_> = all.difference(&seen).collect();
            assert!(missed.is_empty(), "never in view: {missed:?}");
        }
    }
}

#[gpui_kit::test]
fn the_move_stepped_or_jumped_to_is_in_view(cx: &mut gpui_kit::TestAppContext) {
    let (mut board, all) = loaded(cx, &game(120, 12));
    for _ in 0..120 {
        board.click("analysis-forward");
        let path = board.read(|page| page.path.clone());
        assert_shown_in_view(&mut board, &path);
    }
    let far: Vec<String> = all.iter().step_by(97).cloned().collect();
    for path in far.iter().chain(far.iter().rev().step_by(3)) {
        board.act(|page, cx| page.go_to(path, cx));
        assert_shown_in_view(&mut board, path);
    }
}

#[gpui_kit::test]
fn tab_walks_the_moves_past_the_ones_in_view(cx: &mut gpui_kit::TestAppContext) {
    let (mut board, _) = loaded(cx, &game(120, 0));
    let first = format!("tree-{}", path_of(&["g1f3".to_string()]));
    for _ in 0..200 {
        if focused(&mut board).as_deref() == Some(first.as_str()) {
            break;
        }
        board.press("tab");
    }
    let mut walked = BTreeSet::new();
    for _ in 0..200 {
        let Some(id) = focused(&mut board) else { break };
        let Some(path) = id.strip_prefix("tree-") else {
            if id.starts_with("comment-") {
                board.press("tab");
                continue;
            }
            break;
        };
        walked.insert(path.to_string());
        board.press("tab");
    }
    assert_eq!(walked.len(), 120, "Tab reached every move");
}

#[gpui_kit::test]
fn a_move_with_the_keys_keeps_them_when_scrolled_away(cx: &mut gpui_kit::TestAppContext) {
    let (mut board, _) = loaded(cx, &game(120, 12));
    let id: gpui_kit::SharedString = "tree-g1f3".into();
    board.on_page(|page, window, cx| {
        let handle = page.moves_in_view.focus_of(&id, cx);
        window.focus(&handle, cx);
    });
    settled(&mut board);
    for _ in 0..30 {
        wheel(&mut board, px(-300.));
    }
    settled(&mut board);
    let (list, away) = (list(&mut board), made(&mut board)["g1f3"]);
    assert!(!in_list(list, away), "{away:?} is still in {list:?}");
    assert_eq!(focused(&mut board).as_deref(), Some("tree-g1f3"));
    board.press("tab");
    assert_eq!(focused(&mut board).as_deref(), Some("comment-g1f3"));
}

#[gpui_kit::test]
fn a_long_game_leaves_the_step_buttons_in_the_window(cx: &mut gpui_kit::TestAppContext) {
    let (mut board, _) = loaded(cx, &game(120, 12));
    let (whole, button) = board.drawn(|window, _| {
        let whole = Bounds::new(Default::default(), window.viewport_size());
        let button = window
            .elements()
            .into_iter()
            .find(|element| {
                element
                    .path()
                    .last()
                    .is_some_and(|id| id.to_string() == "analysis-forward")
            })
            .expect("the step button")
            .bounds();
        (whole, button)
    });
    assert!(in_list(whole, button), "{button:?} is outside {whole:?}");
}

#[gpui_kit::test]
fn a_list_under_the_board_makes_only_the_moves_in_view(cx: &mut gpui_kit::TestAppContext) {
    let (mut board, _) = loaded(cx, &game(400, 12));
    resized(&mut board, 600., 900.);
    assert!(board.read(|page| page.layout.is_stacked()));
    for _ in 0..6 {
        wheel_at(&mut board, point(px(300.), px(880.)), px(-900.));
        settled(&mut board);
        let made = made(&mut board);
        assert!(made.len() < 500, "{} moves made", made.len());
        for y in [500., 700.] {
            let near = |chip: &Bounds<Pixels>| (chip.center().y - px(y)).abs() < px(150.);
            let list = list(&mut board);
            assert!(made.values().any(near), "no move near {y} of {list:?}");
        }
    }
}

#[gpui_kit::test]
fn a_narrower_window_keeps_the_moves_in_view_where_they_were(cx: &mut gpui_kit::TestAppContext) {
    let (mut board, _) = loaded(cx, &game(120, 12));
    for _ in 0..12 {
        wheel(&mut board, px(-200.));
    }
    settled(&mut board);
    for (width, zoom) in [(1100., 1.), (1400., 1.), (1400., 1.5)] {
        let list_before = list(&mut board);
        let top = made(&mut board)
            .into_iter()
            .filter(|(_, chip)| in_list(list_before, *chip))
            .min_by(|(_, one), (_, other)| one.top().as_f32().total_cmp(&other.top().as_f32()))
            .expect("a move in view")
            .0;
        resized(&mut board, width, 1000.);
        board.in_window(|window, _| window.set_zoom(zoom));
        settled(&mut board);
        let list = list(&mut board);
        let made = made(&mut board);
        let chip = made.get(&top).expect("still made");
        assert!(
            chip.bottom() > list.top() - px(60.) && chip.top() < list.top() + px(200.),
            "{top} went to {chip:?} in {list:?}"
        );
    }
}
