use kchess_testkit::random::Rng;
use shakmaty::{Position as _, Square};

use super::{Board, open};
use crate::board::Drawn;
use crate::edits::tests::WholeCopies;

const NOTED_GAME: &str = "1. e4 e5 ( { Sharp } 1... c5 { Sicilian } 2. Nf3 ( { Closed } 2. Nc3 ) 2... d6 ) \
    ( { Solid } 1... e6 ) 2. Nf3 { Develops } Nc6 *";

fn any_path(board: &mut Board, rng: &mut Rng) -> String {
    board.read(|page| {
        let (mut node, mut moves) = (&page.root, Vec::new());
        while let Some(next) = rng.pick(&node.children).filter(|_| !rng.clone().chance(20)) {
            moves.push(next.uci.as_str());
            node = next;
        }
        moves.join(" ")
    })
}

fn any_move(board: &mut Board, rng: &mut Rng) -> Option<String> {
    let position = board.read(|page| page.position())?;
    rng.pick(&position.legal_moves())
        .map(kchess_domain::rules::make_uci)
}

fn type_comment(board: &mut Board, history: &mut WholeCopies, text: &str) {
    let typed = board.on_page(|page, window, cx| {
        let typed = (text != page.shown_comment()).then(|| page.path.clone());
        page.notes
            .field
            .update(cx, |field, cx| field.set_value(text, window, cx));
        page.write_comment(cx);
        typed
    });
    if typed.is_some() {
        board.read(|page| history.track(&page.root, &page.path, typed));
    }
}

fn act(board: &mut Board, history: &mut WholeCopies, rng: &mut Rng) {
    let at = any_path(board, rng);
    match rng.below(12) {
        0..=2 => {
            if let Some(uci) = any_move(board, rng) {
                board.act(|page, cx| page.play_move(&uci, cx));
            }
        }
        3 => board.act(|page, cx| page.remove(&at, cx)),
        4 => board.act(|page, cx| page.promote(cx)),
        5 => board.act(|page, cx| page.promote_one_level(cx)),
        6 => {
            let nag = 1 + rng.below(6) as i64;
            board.act(|page, cx| page.toggle_glyph(&at, nag, cx));
        }
        7 => {
            for text in ["G", "Größer ♞", "Good", ""].iter().take(1 + rng.below(4)) {
                type_comment(board, history, text);
            }
            return;
        }
        8 => {
            let circle = Drawn {
                from: Square::D5,
                to: Square::D5,
                brush: ["red", "green"][rng.below(2)],
            };
            board.act(|page, cx| page.save_drawn(&[circle], cx));
        }
        9 => {
            let name = rng.below(3).to_string();
            board.act(|page, cx| page.set_header("White", &name, cx));
        }
        10 if rng.chance(15) => {
            board.load(NOTED_GAME);
            *history = board.read(|page| WholeCopies::new(&page.root, &page.path));
        }
        _ => board.act(|page, cx| page.go_to(&at, cx)),
    }
    board.read(|page| history.track(&page.root, &page.path, None));
}

fn step(board: &mut Board, history: &mut WholeCopies, forward: bool) {
    let expected = if forward {
        board.on_page(|page, window, cx| page.redo(window, cx));
        history.redo()
    } else {
        board.on_page(|page, window, cx| page.undo(window, cx));
        history.undo()
    };
    if let Some((root, path)) = expected {
        history.track(&root, &root.existing_path(&path), None);
    }
}

fn same(board: &mut Board, history: &WholeCopies, seed: u64) {
    board.read(|page| {
        assert!(
            page.root == history.current.0,
            "seed {seed}: {}",
            page.pgn()
        );
        assert_eq!(page.path, history.current.1, "seed {seed}");
        assert_eq!(page.can_undo(), !history.undo.is_empty(), "seed {seed}");
        assert_eq!(page.can_redo(), !history.redo.is_empty(), "seed {seed}");
    });
}

#[gpui_kit::test]
fn the_page_undoes_and_redoes_as_whole_copies_would(cx: &mut gpui_kit::TestAppContext) {
    let mut board = open(cx);
    for seed in 0..3 {
        let mut rng = Rng::new(seed);
        board.load(NOTED_GAME);
        let mut history = board.read(|page| WholeCopies::new(&page.root, &page.path));
        assert!(board.read(|page| {
            page.root.children[0].children[1]
                .starting_comments
                .is_some()
        }));
        for _ in 0..80 {
            act(&mut board, &mut history, &mut rng);
            same(&mut board, &history, seed);
            for _ in 0..rng.below(10).saturating_sub(6) {
                step(&mut board, &mut history, rng.chance(40));
                same(&mut board, &history, seed);
            }
        }
        for forward in [false, true] {
            while !(if forward {
                &history.redo
            } else {
                &history.undo
            })
            .is_empty()
            {
                step(&mut board, &mut history, forward);
                same(&mut board, &history, seed);
            }
        }
    }
}
