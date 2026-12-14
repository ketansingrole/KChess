use kchess_domain::records::games::setup_draw_reason;
use kchess_domain::replay::replay_setup;
use kchess_domain::rules::{self, INITIAL_FEN};
use kchess_domain::variant::Variant;

fn replayed(variant: Variant, fen: &str, moves: &[&str]) -> String {
    let replay = replay_setup(variant, fen, moves).expect("a setup the rules take");
    assert_eq!(
        replay.played.len(),
        moves.len(),
        "every move of {moves:?} is legal"
    );
    replay.fen
}

fn round_trips(variant: Variant, fen: &str) {
    let position = rules::setup_start(variant, fen).expect("the written position reads back");
    assert_eq!(rules::make_fen(&position), fen);
}

#[test]
fn positions_reached_by_each_rule_are_written_and_read_back_unchanged() {
    let cases: &[(Variant, &str, &[&str], &str)] = &[
        (
            Variant::Standard,
            INITIAL_FEN,
            &["e2e4", "c7c5", "g1f3"],
            "rnbqkbnr/pp1ppppp/8/2p5/4P3/5N2/PPPP1PPP/RNBQKB1R b KQkq - 1 2",
        ),
        (
            Variant::Standard,
            INITIAL_FEN,
            &["e2e4", "g8f6", "e4e5", "d7d5"],
            "rnbqkb1r/ppp1pppp/5n2/3pP3/8/8/PPPP1PPP/RNBQKBNR w KQkq d6 0 3",
        ),
        (
            Variant::Standard,
            "4k3/1P6/8/8/8/8/8/4K3 w - - 0 1",
            &["b7b8n"],
            "1N2k3/8/8/8/8/8/8/4K3 b - - 0 1",
        ),
        (
            Variant::Standard,
            "r3k2r/8/8/8/8/8/8/R3K2R w KQkq - 0 1",
            &["e1g1", "a8b8"],
            "1r2k2r/8/8/8/8/8/8/R4RK1 w k - 2 2",
        ),
        (
            Variant::Chess960,
            "rkrnnqbb/pppppppp/8/8/8/8/PPPPPPPP/RKRNNQBB w CAca - 0 1",
            &["a2a3", "a7a6", "a1a2"],
            "rkrnnqbb/1ppppppp/p7/8/8/P7/RPPPPPPP/1KRNNQBB b Kkq - 1 2",
        ),
        (
            Variant::Crazyhouse,
            INITIAL_FEN,
            &["e2e4", "d7d5", "e4d5", "d8d5"],
            "rnb1kbnr/ppp1pppp/8/3q4/8/8/PPPP1PPP/RNBQKBNR[Pp] w KQkq - 0 3",
        ),
        (
            Variant::ThreeCheck,
            INITIAL_FEN,
            &["e2e4", "f7f6", "d1h5"],
            "rnbqkbnr/ppppp1pp/5p2/7Q/4P3/8/PPPP1PPP/RNB1KBNR b KQkq - 2+3 1 2",
        ),
    ];
    for (variant, start, moves, expected) in cases {
        let fen = replayed(*variant, start, moves);
        assert_eq!(&fen, expected, "{variant:?} after {moves:?}");
        round_trips(*variant, &fen);
    }
}

#[test]
fn a_capture_en_passant_could_not_take_is_not_written_as_one() {
    let fen = replayed(Variant::Standard, INITIAL_FEN, &["e2e4"]);
    assert_eq!(
        fen,
        "rnbqkbnr/pppppppp/8/8/4P3/8/PPPP1PPP/RNBQKBNR b KQkq - 0 1"
    );
}

#[test]
fn a_repetition_is_counted_along_the_line_not_read_from_the_last_position() {
    let opening = ["e2e4", "g8f6", "e4e5", "d7d5"];
    let shuffle = ["g1f3", "b8c6", "f3g1", "c6b8"];
    let line = |cycles: usize| -> Vec<&str> {
        let mut moves = opening.to_vec();
        for _ in 0..cycles {
            moves.extend(shuffle);
        }
        moves
    };
    let after = |cycles: usize| {
        let fen = replayed(Variant::Standard, INITIAL_FEN, &line(cycles));
        fen.split(' ').take(4).collect::<Vec<_>>().join(" ")
    };
    assert_eq!(
        after(2),
        after(3),
        "the board and rights are the same after each shuffle"
    );
    assert_eq!(
        setup_draw_reason(Variant::Standard, INITIAL_FEN, &line(2)),
        None
    );
    assert!(
        setup_draw_reason(Variant::Standard, INITIAL_FEN, &line(3)).is_some(),
        "the position with en passant possible was not one of the three"
    );
}
