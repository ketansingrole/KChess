use kchess_contracts::calls;
use kchess_contracts::check::{FullFen, GameId, Uci, Username};
use kchess_contracts::types::OngoingGame;
use std::collections::HashMap;

use gpui_kit::{App, Global};
use shakmaty::uci::UciMove;
use shakmaty::{Rank, Role, Square};

use crate::core::AppCore;

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Reply {
    pub account: String,
    pub id: String,
    pub opponent: String,
    pub fen: String,
    pub plies: u32,
    pub uci: String,
    pub san: String,
}

#[derive(Default)]
struct Pending(HashMap<String, Reply>);

impl Global for Pending {}

pub(crate) fn position(game: &OngoingGame) -> Option<String> {
    let placement = game.fen.split_whitespace().next()?;
    let board: shakmaty::Board = placement.parse().ok()?;
    let side = if game.color == Some(shakmaty::Color::Black) {
        "b"
    } else {
        "w"
    };
    let piece = |square: Square, letter: char| {
        board
            .piece_at(square)
            .is_some_and(|piece| piece.char() == letter)
    };
    let mut castling = String::new();
    for (king, rook, king_letter, rook_letter, right) in [
        (Square::E1, Square::H1, 'K', 'R', 'K'),
        (Square::E1, Square::A1, 'K', 'R', 'Q'),
        (Square::E8, Square::H8, 'k', 'r', 'k'),
        (Square::E8, Square::A8, 'k', 'r', 'q'),
    ] {
        if piece(king, king_letter) && piece(rook, rook_letter) {
            castling.push(right);
        }
    }
    if castling.is_empty() {
        castling.push('-');
    }
    let passed = passed_square(&board, game.last_move.as_deref())
        .map_or_else(|| "-".to_string(), |square| square.to_string());
    Some(format!("{placement} {side} {castling} {passed} 0 1"))
}

fn passed_square(board: &shakmaty::Board, last_move: Option<&str>) -> Option<Square> {
    let UciMove::Normal { from, to, .. } = last_move?.parse().ok()? else {
        return None;
    };
    let mover = board.piece_at(to)?;
    let start = |rank| Square::from_coords(from.file(), mover.color.relative_rank(rank));
    let advanced_two =
        mover.role == Role::Pawn && from == start(Rank::Second) && to == start(Rank::Fourth);
    advanced_two.then(|| start(Rank::Third))
}

pub(crate) fn read(game: &OngoingGame, text: &str) -> Option<Reply> {
    let fen = position(game)?;
    let variant = game.variant.known()?;
    let start = kchess_domain::rules::setup_start(variant, &fen)?;
    let uci = kchess_domain::position::typed_uci(&start, text)?;
    let played = kchess_domain::position::play_uci(&start, &uci)?;
    Some(Reply {
        account: game.account.clone(),
        id: game.game_id.clone(),
        opponent: game.opponent.name.clone(),
        fen,
        plies: 0,
        uci: played.uci,
        san: played.san,
    })
}

pub(crate) fn hold(tag: &str, reply: Reply, cx: &mut App) {
    cx.default_global::<Pending>()
        .0
        .insert(tag.to_string(), reply);
}

pub(crate) fn take(tag: &str, cx: &mut App) -> Option<Reply> {
    cx.default_global::<Pending>().0.remove(tag)
}

pub(crate) fn turn(reply: &Reply, cx: &mut App) -> gpui_kit::Task<Result<u32, String>> {
    let call = cx.global::<AppCore>().request(calls::build(|| {
        Ok(calls::CorrespondenceTurn {
            account: Username::new(reply.account.clone())?,
            id: GameId::new(reply.id.clone())?,
            fen: FullFen::new(reply.fen.clone())?,
        })
    }));
    cx.background_executor()
        .spawn(async move { call.await.map_err(|cause| cause.message) })
}

pub(crate) fn send(reply: &Reply, cx: &mut App) -> gpui_kit::Task<Result<(), String>> {
    let call = cx.global::<AppCore>().request(calls::build(|| {
        Ok(calls::PlayCorrespondence {
            account: Username::new(reply.account.clone())?,
            id: GameId::new(reply.id.clone())?,
            fen: FullFen::new(reply.fen.clone())?,
            plies: reply.plies,
            r#move: Uci::new(reply.uci.clone())?,
        })
    }));
    cx.background_executor()
        .spawn(async move { call.await.map_err(|cause| cause.message) })
}

#[cfg(test)]
mod tests {
    use super::{position, read};
    use serde_json::json;

    fn game(fen: &str, color: &str) -> kchess_contracts::types::OngoingGame {
        serde_json::from_value(json!({
            "gameId": "Corr1234",
            "account": "Tester",
            "opponent": { "name": "Bob" },
            "color": color,
            "fen": fen,
            "variant": "standard",
            "speed": "correspondence",
            "rated": false,
            "isMyTurn": true,
        }))
        .expect("a game in progress")
    }

    #[test]
    fn the_listed_placement_becomes_the_position_on_your_move() {
        let start = "rnbqkbnr/pppppppp/8/8/4P3/8/PPPP1PPP/RNBQKBNR";
        assert_eq!(
            position(&game(start, "black")).as_deref(),
            Some("rnbqkbnr/pppppppp/8/8/4P3/8/PPPP1PPP/RNBQKBNR b KQkq - 0 1")
        );
        let moved = "rnbq1bnr/ppppkppp/8/4p3/4P3/8/PPPP1PPP/RNBQKBN1";
        assert_eq!(
            position(&game(moved, "white")).as_deref(),
            Some("rnbq1bnr/ppppkppp/8/4p3/4P3/8/PPPP1PPP/RNBQKBN1 w Q - 0 1")
        );
        assert_eq!(position(&game("not a board", "white")), None);
    }

    #[test]
    fn a_pawn_that_just_moved_two_squares_can_be_taken_en_passant() {
        let mut white = game("rnbqkbnr/ppp1pppp/8/3pP3/8/8/PPPP1PPP/RNBQKBNR", "white");
        assert_eq!(
            read(&white, "exd6"),
            None,
            "nothing says the pawn just moved"
        );
        white.last_move = Some("d7d5".into());
        for typed in ["exd6", "e5d6"] {
            let reply = read(&white, typed).expect("a legal capture");
            assert_eq!((reply.uci.as_str(), reply.san.as_str()), ("e5d6", "exd6"));
        }
        white.last_move = Some("d6d5".into());
        assert_eq!(read(&white, "exd6"), None);

        let mut black = game("rnbqkbnr/pppp1ppp/8/8/3Pp3/8/PPP1PPPP/RNBQKBNR", "black");
        black.last_move = Some("d2d4".into());
        assert_eq!(
            read(&black, "exd3").map(|reply| reply.uci),
            Some("e4d3".into())
        );
    }

    #[test]
    fn a_reply_is_a_legal_move_in_san_or_uci() {
        let after_e4 = game("rnbqkbnr/pppppppp/8/8/4P3/8/PPPP1PPP/RNBQKBNR", "black");
        let reply = read(&after_e4, " Nf6 ").expect("a legal reply");
        assert_eq!((reply.uci.as_str(), reply.san.as_str()), ("g8f6", "Nf6"));
        assert_eq!(
            (reply.account.as_str(), reply.id.as_str()),
            ("Tester", "Corr1234")
        );
        assert_eq!(
            read(&after_e4, "e7e5").map(|reply| reply.san),
            Some("e5".into())
        );
        assert_eq!(read(&after_e4, "Ke2"), None);
        assert_eq!(read(&after_e4, "hello"), None);
    }
}
