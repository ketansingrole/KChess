use std::time::{Duration, Instant};

use crate::support;

use kchess_core_store::store::{
    games::{self, MAX_GAMES},
    insights, reviews, usage,
};
use serde_json::{Value, json};
use support::store::{Store, game_page, insights_query, profile};

const ACCOUNTS: [&str; 10] = [
    "Alice", "Bob", "Carol", "Dave", "Erin", "Frank", "Grace", "Heidi", "Ivan", "Judy",
];
const START: i64 = 1_700_000_000_000;
const STRIDE: i64 = 600_000;
const REVIEWED: i64 = 2_000;

fn migrated_profile() -> Store {
    let store = profile();
    store
        .read(|c| games::load_app_data(c.db))
        .expect("loadData");
    store
}

fn seeded(per_account: i64) -> Store {
    let store = migrated_profile();
    let accounts = ACCOUNTS
        .iter()
        .enumerate()
        .map(|(index, name)| format!("('{name}', {})", i64::from(index < 2)))
        .collect::<Vec<_>>()
        .join(", ");
    let names = ACCOUNTS
        .iter()
        .enumerate()
        .map(|(index, name)| format!("SELECT {index} AS n, '{name}' AS name"))
        .collect::<Vec<_>>()
        .join(" UNION ALL ");
    let accounts_n = ACCOUNTS.len();
    let moves = ["e4 e5 Nf3 Nc6 Bb5 a6 Ba4 Nf6"; 10].join(" ");
    let pgn = format!(
        "[Event \"Rated blitz game\"]\n[Site \"https://lichess.org/abcdefgh\"]\n[White \"a\"]\n[Black \"b\"]\n\n{}",
        ["1. e4 { [%clk 0:03:00] } e5 { [%clk 0:03:00] }"; 40].join(" ")
    );
    store.exec(&format!(
        "INSERT INTO accounts (username, connected) VALUES {accounts};
         WITH RECURSIVE seq(i) AS (SELECT 0 UNION ALL SELECT i + 1 FROM seq WHERE i < {total} - 1),
           names AS ({names})
         INSERT INTO games (account, id, createdAt, lastMoveAt, rated, speed, perf, status, winner,
             color, opponent, opponentRating, playerRating, ratingDiff, opening, moves, pgn)
         SELECT names.name, printf('g%07d', i), {START} + i * {STRIDE}, {START} + i * {STRIDE} + 300000,
           i % 3 != 0,
           CASE i % 4 WHEN 0 THEN 'bullet' WHEN 1 THEN 'blitz' WHEN 2 THEN 'rapid' ELSE 'classical' END,
           CASE i % 4 WHEN 0 THEN 'bullet' WHEN 1 THEN 'blitz' WHEN 2 THEN 'rapid' ELSE 'classical' END,
           CASE i % 5 WHEN 0 THEN 'draw' WHEN 1 THEN 'resign' WHEN 2 THEN 'outoftime' ELSE 'mate' END,
           CASE (i / {accounts_n}) % 5 WHEN 0 THEN NULL WHEN 1 THEN 'white' WHEN 2 THEN 'black' WHEN 3 THEN 'white' ELSE 'black' END,
           CASE (i / {accounts_n}) % 2 WHEN 0 THEN 'white' ELSE 'black' END,
           printf('opponent%d', i % 700), 1400 + i % 400, 1500 + i % 300, (i % 17) - 8,
           printf('Opening %d: Variation %d', i % 60, i % 7), '{moves}', '{pgn}'
         FROM seq JOIN names ON names.n = i % {accounts_n};
         WITH RECURSIVE seq(i) AS (SELECT 0 UNION ALL SELECT i + 1 FROM seq WHERE i < {reviewed} - 1)
         INSERT INTO reviews (key, gameId, source, complete, depth, data, summary, updatedAt)
         SELECT printf('review%07d', i), printf('g%07d', ({total} - 1 - i * {accounts_n}) / {accounts_n} * {accounts_n}),
           'local', 1, 18, '{{}}',
           '{{\"white\":{{\"accuracy\":81,\"acpl\":32,\"inaccuracy\":2,\"mistake\":1,\"blunder\":0}},\"black\":{{\"accuracy\":77,\"acpl\":41,\"inaccuracy\":3,\"mistake\":1,\"blunder\":1}}}}',
           {START} + i
         FROM seq;
         INSERT INTO game_reviews (gameId, reviewKey) SELECT gameId, key FROM reviews;",
        total = per_account * ACCOUNTS.len() as i64,
        reviewed = REVIEWED.min(per_account),
    ));
    store
}

type Read = Box<dyn Fn(&Store) -> Value>;

fn reads() -> Vec<(&'static str, Read)> {
    let page = |query: Value| -> Read {
        Box::new(move |store: &Store| {
            store
                .read(|c| game_page(c, &query.clone()))
                .expect("gamePage")
        })
    };
    vec![
        (
            "loadData",
            Box::new(|store: &Store| {
                store
                    .read(|c| games::load_app_data(c.db))
                    .expect("loadData")
            }),
        ),
        ("gamePage all", page(json!({ "offset": 0, "limit": 50 }))),
        (
            "gamePage all, deep",
            page(json!({ "offset": 40_000, "limit": 50 })),
        ),
        (
            "gamePage account+result",
            page(json!({ "account": "alice", "result": "loss", "offset": 0, "limit": 50 })),
        ),
        (
            "gamePage rated",
            page(json!({ "rated": true, "offset": 0, "limit": 50 })),
        ),
        (
            "gamePage search",
            page(json!({ "search": "opponent42", "offset": 0, "limit": 50 })),
        ),
        (
            "gameLibraryOverview",
            Box::new(|store: &Store| {
                store
                    .read(games::game_library_overview)
                    .expect("gameLibraryOverview")
            }),
        ),
        (
            "gameRatingHistory",
            Box::new(|store: &Store| {
                store
                    .read(|c| games::rating_history(c.db, "Alice"))
                    .expect("gameRatingHistory")
            }),
        ),
        (
            "gamesBySpeed",
            Box::new(|store: &Store| {
                store
                    .read(|c| insights::games_by_speed(c.db, "Alice"))
                    .expect("gamesBySpeed")
            }),
        ),
        (
            "insights",
            Box::new(|store: &Store| {
                let query = insights_query(&json!({ "account": "Alice" }));
                store
                    .read(|c| {
                        insights::insights(
                            c.host,
                            c.db,
                            &query,
                            kchess_core_base::time::now_ms() as f64,
                        )
                    })
                    .expect("insights")
            }),
        ),
        (
            "insights replay",
            Box::new(|store: &Store| {
                let query = insights_query(&json!({ "account": "Alice" }));
                store
                    .read(|c| {
                        insights::replayed_games(
                            c.db,
                            &query,
                            kchess_core_base::time::now_ms() as f64,
                            None,
                        )
                    })
                    .expect("replay")
            }),
        ),
        (
            "gamesToReview",
            Box::new(|store: &Store| {
                let accounts = ["Alice".to_string(), "Bob".to_string()];
                store
                    .read(|c| reviews::games_to_review(c.db, &accounts, 0.0, 300.0))
                    .expect("gamesToReview")
            }),
        ),
        (
            "usageReport",
            Box::new(|store: &Store| store.read(usage::usage_report).expect("usageReport")),
        ),
        (
            "accountsStorage",
            Box::new(|store: &Store| {
                store
                    .read(usage::accounts_storage)
                    .expect("accountsStorage")
            }),
        ),
    ]
}

fn measure(store: &Store, read: &Read, runs: usize) -> (Duration, Duration, usize) {
    let start = Instant::now();
    let value = read(store);
    let cold = start.elapsed();
    let mut times: Vec<Duration> = (0..runs)
        .map(|_| {
            let start = Instant::now();
            read(store);
            start.elapsed()
        })
        .collect();
    times.sort();
    let size = serde_json::to_string(&value).map_or(0, |text| text.len());
    (cold, times[times.len() / 2], size)
}

#[test]
#[ignore = "a timing probe: cargo test --release -p kchess-core-store --test store library_scale_probe -- --ignored --nocapture"]
fn library_scale_probe() {
    let store = seeded(MAX_GAMES);
    eprintln!("{} games", MAX_GAMES * ACCOUNTS.len() as i64);
    for (label, read) in reads() {
        let (cold, warm, size) = measure(&store, &read, 7);
        eprintln!(
            "{label:<28} cold {:>9.3} ms  warm {:>9.3} ms  {size:>8} bytes",
            cold.as_secs_f64() * 1000.0,
            warm.as_secs_f64() * 1000.0
        );
    }
}
