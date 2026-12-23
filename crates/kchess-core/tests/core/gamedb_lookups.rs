use kchess_core::{Config, Core};
use serde_json::{Value, json};

use crate::support;

const AFTER_NC6: &str = "r1bqkbnr/pppp1ppp/2n5/4p3/4P3/5N2/PPPP1PPP/RNBQKB1R w KQkq - 2 3";
const RUY: &str =
    "1. e4 e5 2. Nf3 Nc6 3. Bb5 a6 4. Ba4 Nf6 5. O-O Be7 6. Re1 b5 7. Bb3 d6 8. c3 O-O";
const ITALIAN: &str = "1. e4 e5 2. Nf3 Nc6 3. Bc4 Bc5 4. c3 Nf6 5. d3 d6 6. O-O O-O";

fn game(white: &str, year: u32, moves: &str) -> String {
    format!(
        "[White \"{white}\"]\n[Black \"Rival\"]\n[Date \"{year}.05.01\"]\n[WhiteElo \"2500\"]\n\
         [BlackElo \"2450\"]\n[Result \"1-0\"]\n\n{moves} 1-0\n\n"
    )
}

#[tokio::test]
async fn trends_similar_games_and_style_are_read_once_no_game_is_live() {
    let (profile, files) = (
        tempfile::tempdir().expect("profile"),
        tempfile::tempdir().expect("files"),
    );
    let core =
        Core::open(Config::new(profile.path().to_path_buf()), support::host()).expect("opens");
    let path = files.path().join("club.pgn");
    let pgn = [
        game("Ana", 2001, RUY),
        game("Ana", 2003, ITALIAN),
        game("Eve", 2003, ITALIAN),
    ];
    std::fs::write(&path, pgn.concat()).expect("writes");
    let imported = core
        .call(
            "gameDbImport",
            vec![json!(path.to_string_lossy()), Value::Null, json!("Club")],
        )
        .await
        .expect("imports");
    let club = imported["database"]["id"].clone();
    let asked = [
        ("gameDbOpeningTrends", vec![json!(AFTER_NC6)]),
        ("gameDbSimilar", vec![json!(AFTER_NC6)]),
        ("gameDbStyle", vec![club, json!("Ana")]),
    ];
    for (method, args) in &asked {
        let refused = core
            .call(method, args.clone())
            .await
            .expect_err("help is withheld until no game is live");
        assert_eq!(
            refused.kind,
            Some(kchess_contracts::ErrorKind::Withheld),
            "{method}"
        );
    }
    core.call("resumeOnline", vec![])
        .await
        .expect("no game is live");
    let mut answers = Vec::new();
    for (method, args) in asked {
        answers.push(core.call(method, args).await.expect(method));
    }
    let [trends, similar, style] = answers.try_into().expect("three answers");
    let years: Vec<_> = trends["years"]
        .as_array()
        .expect("years")
        .iter()
        .map(|year| (year["year"].clone(), year["tally"]["white"].clone()))
        .collect();
    assert_eq!(
        years,
        [(json!(2001), json!(1)), (json!(2003), json!(2))],
        "{trends}"
    );
    assert_eq!(
        trends["first"][0]["game"]["white"],
        json!("Ana"),
        "{trends}"
    );
    assert_eq!(similar, json!([]), "each reached the position itself");
    assert_eq!(style["games"], json!(2), "{style}");
}
