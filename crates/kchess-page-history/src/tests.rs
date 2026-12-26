mod page;

use serde_json::json;

use super::PlayedGame;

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
