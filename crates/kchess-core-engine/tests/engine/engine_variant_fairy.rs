use crate::support;

use std::sync::Arc;

use kchess_core_engine::engine::EngineContext;
use kchess_domain::misc::constants::EngineLevel;
use serde_json::json;
use support::search::best_move;

fn variant_search(
    engine: std::path::PathBuf,
    random: f64,
) -> kchess_core_engine::engine::search::Search {
    let host = support::host();
    let mut locations = support::locations();
    locations.variant = engine;
    let ctx = EngineContext::new(
        host.clone(),
        Arc::new(support::hub(&host)),
        support::scheduler(2, false),
        locations,
    );
    kchess_core_engine::engine::search::Search::with_random(ctx, Arc::new(move || random))
}

#[tokio::test]
#[cfg_attr(
    not(kchess_fairy_stockfish),
    ignore = "needs Fairy-Stockfish: set KCHESS_VARIANT_ENGINE_PATH"
)]
async fn the_computer_plays_a_variant_by_its_rules() {
    let engine = support::engine("KCHESS_VARIANT_ENGINE_PATH");
    let zh = "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR[] w KQkq - 0 1";
    let horde = "rnbqkbnr/pppppppp/8/1PP2PP1/PPPPPPPP/PPPPPPPP/PPPPPPPP/PPPPPPPP w kq - 0 1";
    let games = [
        (
            "crazyhouse",
            zh,
            vec!["e2e4", "d7d5", "e4d5", "d8d5", "P@e3"],
        ),
        ("horde", horde, vec!["d4d5"]),
    ];
    for random in [1.0, 0.0] {
        let search = variant_search(engine.clone(), random);
        for (variant, fen, moves) in &games {
            let level = if random == 0.0 {
                EngineLevel::Beginner
            } else {
                EngineLevel::Max
            };
            let reply = best_move(
                &search,
                moves,
                level,
                "",
                json!({ "fen": fen, "variant": variant, "movetime": 100 }),
            )
            .await
            .unwrap_or_else(|cause| panic!("{variant} {level:?}: {}", cause.message));
            let mut line: Vec<String> = moves.iter().map(|mv| mv.to_string()).collect();
            line.push(reply.clone());
            assert_eq!(
                kchess_domain::replay::replay_setup_count(
                    kchess_domain::variant::Variant::from_key(variant).unwrap(),
                    fen,
                    &line
                ),
                Some(line.len()),
                "{variant} {level:?} played {reply}"
            );
        }
        search.stop_engine(true);
    }
}
