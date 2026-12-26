use kchess_core::{Config, Core};
use serde_json::{Value, json};

use crate::support;

const START: &str = "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1";

fn game(white: &str, black: &str, moves: &str) -> String {
    format!("[White \"{white}\"]\n[Black \"{black}\"]\n[Result \"1-0\"]\n\n{moves} 1-0\n\n")
}

async fn import(core: &Core, files: &std::path::Path, name: &str, pgn: &str) -> String {
    let path = files.join(format!("{name}.pgn"));
    std::fs::write(&path, pgn).expect("writes");
    let imported = core
        .call(
            "gameDbImport",
            vec![json!(path.to_string_lossy()), Value::Null, json!(name)],
        )
        .await
        .expect("imports");
    imported["database"]["id"].as_str().expect("an id").into()
}

async fn novelty(core: &Core, moves: &str, rest: Vec<Value>) -> Value {
    let moves: Vec<&str> = moves.split(' ').collect();
    let mut args = vec![json!(START), json!(moves)];
    args.extend(rest);
    core.call("gameDbNovelty", args).await.expect("finds it")
}

#[tokio::test]
async fn a_line_leaves_the_databases_at_its_first_unplayed_move() {
    let (profile, files) = (
        tempfile::tempdir().expect("profile"),
        tempfile::tempdir().expect("files"),
    );
    let core =
        Core::open(Config::new(profile.path().to_path_buf()), support::host()).expect("opens");
    let ruy = "e2e4 e7e5 g1f3 b8c6 f1b5";
    let refused = core
        .call(
            "gameDbNovelty",
            vec![json!(START), json!(ruy.split(' ').collect::<Vec<_>>())],
        )
        .await
        .expect_err("help is withheld until no game is live");
    assert_eq!(refused.kind, Some(kchess_contracts::ErrorKind::Withheld));
    core.call("resumeOnline", vec![])
        .await
        .expect("no game is live");
    let without_databases = novelty(&core, ruy, vec![]).await;
    assert_eq!(without_databases, json!({ "games": 0, "played": [] }));
    let club = import(
        &core,
        files.path(),
        "Club",
        &[
            game("Ana", "Ben", "1. e4 e5 2. Nf3 Nc6 3. Bb5 a6"),
            game("Carl", "Dora", "1. e4 e5 2. Nf3 Nc6 3. Bc4 Bc5"),
            game("Eve", "Finn", "1. e4 e5 2. Nf3 Nf6"),
        ]
        .concat(),
    )
    .await;
    let unplayed_reply = novelty(&core, "e2e4 e7e5 g1f3 b8c6 f1b5 g8f6", vec![]).await;
    assert_eq!(
        unplayed_reply,
        json!({ "ply": 5, "games": 1, "played": [{ "san": "a6", "uci": "a7a6", "games": 1 }] })
    );
    let unplayed_third_move = novelty(&core, "e2e4 e7e5 g1f3 b8c6 d2d4", vec![]).await;
    assert_eq!(unplayed_third_move["ply"], 4);
    assert_eq!(unplayed_third_move["games"], 2);
    let sans: Vec<&str> = unplayed_third_move["played"]
        .as_array()
        .expect("moves")
        .iter()
        .filter_map(|m| m["san"].as_str())
        .collect();
    assert_eq!(sans.len(), 2);
    assert!(sans.contains(&"Bb5") && sans.contains(&"Bc4"), "{sans:?}");
    import(
        &core,
        files.path(),
        "Other",
        &game("Gus", "Hal", "1. Nf3 Nc6 2. e4 e5 3. d4"),
    )
    .await;
    let played_by_transposition = novelty(&core, "e2e4 e7e5 g1f3 b8c6 d2d4", vec![]).await;
    assert_eq!(played_by_transposition, json!({ "games": 0, "played": [] }));
    let own = "e2e4 e7e5 g1f3 b8c6 f1b5 a7a6";
    assert_eq!(novelty(&core, own, vec![]).await["ply"], Value::Null);
    let by_players = novelty(&core, own, vec![json!("Ana"), json!("Ben")]).await;
    let expected = json!({
        "ply": 4, "games": 2, "played": [
            { "san": "Bc4", "uci": "f1c4", "games": 1 },
            { "san": "d4", "uci": "d2d4", "games": 1 },
        ]
    });
    assert_eq!(by_players, expected);
    let page = core
        .call(
            "gameDbGames",
            vec![json!({ "database": club, "player": "ana", "offset": 0, "limit": 5 })],
        )
        .await
        .expect("searches");
    let id = page["games"][0]["id"].clone();
    let opened = novelty(
        &core,
        own,
        vec![Value::Null, Value::Null, json!(club), id.clone()],
    )
    .await;
    assert_eq!(opened, expected);
    let changed_after_its_own_moves = novelty(
        &core,
        "e2e4 e7e5 g1f3 b8c6 f1b5 g8f6",
        vec![Value::Null, Value::Null, json!(club), id],
    )
    .await;
    assert_eq!(
        changed_after_its_own_moves["ply"], 4,
        "{changed_after_its_own_moves}"
    );
    core.close().await;
}

#[tokio::test]
async fn an_unfinished_game_is_not_taken_off_the_moves_others_played() {
    let (profile, files) = (
        tempfile::tempdir().expect("profile"),
        tempfile::tempdir().expect("files"),
    );
    let core =
        Core::open(Config::new(profile.path().to_path_buf()), support::host()).expect("opens");
    core.call("resumeOnline", vec![])
        .await
        .expect("no game is live");
    let unfinished =
        "[White \"Eve\"]\n[Black \"Finn\"]\n[Result \"*\"]\n\n1. e4 e5 2. Nf3 Nc6 *\n\n";
    let club = import(
        &core,
        files.path(),
        "Club",
        &[
            &game("Ana", "Ben", "1. e4 e5 2. Nf3 Nc6"),
            &game("Carl", "Dora", "1. d4 d5"),
            unfinished,
        ]
        .concat(),
    )
    .await;
    let line = "e2e4 e7e5 g1f3 b8c6";
    let none = json!({ "games": 0, "played": [] });
    let by_players = novelty(&core, line, vec![json!("Eve"), json!("Finn")]).await;
    assert_eq!(by_players, none);
    let page = core
        .call(
            "gameDbGames",
            vec![json!({ "database": club, "player": "eve", "offset": 0, "limit": 5 })],
        )
        .await
        .expect("searches");
    let id = page["games"][0]["id"].clone();
    let opened = novelty(&core, line, vec![Value::Null, Value::Null, json!(club), id]).await;
    assert_eq!(opened, none);
    core.close().await;
}

#[tokio::test]
async fn a_novelty_its_own_game_played_twice_is_still_new() {
    let (profile, files) = (
        tempfile::tempdir().expect("profile"),
        tempfile::tempdir().expect("files"),
    );
    let core =
        Core::open(Config::new(profile.path().to_path_buf()), support::host()).expect("opens");
    core.call("resumeOnline", vec![])
        .await
        .expect("no game is live");
    import(
        &core,
        files.path(),
        "Club",
        &[
            game("Ana", "Ben", "1. e4 e5 2. Nf3 Nc6 3. Bb5"),
            game(
                "Eve",
                "Finn",
                "1. e4 e5 2. Nf3 Nc6 3. Nc3 Nf6 4. Nb1 Ng8 5. Nc3 d6",
            ),
        ]
        .concat(),
    )
    .await;
    let found = novelty(
        &core,
        "e2e4 e7e5 g1f3 b8c6 b1c3 g8f6 c3b1 f6g8 b1c3 d7d6",
        vec![json!("Eve"), json!("Finn")],
    )
    .await;
    let bishop = json!([{ "san": "Bb5", "uci": "f1b5", "games": 1 }]);
    assert_eq!(found, json!({ "ply": 4, "games": 1, "played": bishop }));
    core.close().await;
}
