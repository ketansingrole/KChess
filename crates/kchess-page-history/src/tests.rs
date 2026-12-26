mod page;

use serde_json::json;

use super::{PlayedGame, played_game_pgn};

const START: &str = "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1";

fn saved(id: &str, source: &str, fields: serde_json::Value) -> PlayedGame {
    let mut game = json!({
        "id": id, "source": source, "white": "Ann", "black": "Bo", "result": "1-0",
        "finished": true, "reason": "Checkmate", "startedAt": 1, "updatedAt": 2,
        "timeControl": "-", "moves": ["e2e4", "e7e5"],
        "setup": { "variant": "standard", "fen": START },
    });
    if let (Some(game), serde_json::Value::Object(fields)) = (game.as_object_mut(), fields) {
        game.extend(fields);
    }
    serde_json::from_value(game).expect("a played game")
}

#[test]
fn a_saved_games_pgn_names_its_kind_and_its_clock() {
    let computer = saved(
        "g",
        "computer",
        json!({ "timeControl": "300+3 / 300+3", "startedAt": 0 }),
    );
    let text = played_game_pgn(&computer).expect("the PGN");
    assert!(text.contains("[Event \"KChess computer game\"]"), "{text}");
    assert!(text.contains("[TimeControl \"300+3\"]"), "{text}");
    assert!(text.contains("[Date \"1970.01.01\"]"), "{text}");
    assert!(text.contains("[Termination \"Checkmate\"]"), "{text}");
    assert!(!text.contains("WhiteTimeControl"), "{text}");
}

#[test]
fn a_split_clock_is_written_for_each_side() {
    let odds = saved("g", "board", json!({ "timeControl": "180+2 / 600+2" }));
    let text = played_game_pgn(&odds).expect("the PGN");
    assert!(
        text.contains("[Event \"KChess over-the-board game\"]"),
        "{text}"
    );
    assert!(text.contains("[TimeControl \"-\"]"), "{text}");
    assert!(text.contains("[WhiteTimeControl \"180+2\"]"), "{text}");
    assert!(text.contains("[BlackTimeControl \"600+2\"]"), "{text}");
}

#[test]
fn an_unfinished_games_pgn_is_unterminated() {
    let on = saved("g", "board", json!({ "result": "*", "finished": false }));
    let text = played_game_pgn(&on).expect("the PGN");
    assert!(text.contains("[Termination \"unterminated\"]"), "{text}");
}
