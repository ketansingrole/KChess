use super::*;
use rusqlite::Connection;
use rusqlite::types::Value as Sql;

fn text(rng: &mut random::Rng) -> String {
    let result = *rng.pick(&["1-0", "0-1", "1/2-1/2", "*"]).unwrap();
    let day = 1 + rng.below(3);
    let elo = 1_800 + 100 * rng.below(3);
    let headers = format!(
        "[Event \"E{}\"]\n[Date \"2026.10.0{day}\"]\n[White \"W{}\"]\n[Black \"B{}\"]\n\
         [Result \"{result}\"]\n[WhiteElo \"{elo}\"]\n",
        rng.below(4),
        rng.below(5),
        rng.below(5),
    );
    let (plies, choices) = *rng.pick(&[(8, 2), (90, 2), (60, 30)]).unwrap();
    let line = random_line(rng, plies, choices);
    let line = line.trim_end_matches('*').trim_end();
    match rng.below(12) {
        0 => format!("{headers}[Variant \"Atomic\"]\n\n1. e4 {result}"),
        1 => format!("{headers}\n1. e4 e5 2. Ke3 {result}"),
        2 => format!("{headers}\n{line} {result}\n\n{headers}\n1. d4 {result}"),
        3 => String::new(),
        _ => format!("{headers}\n{line} {result}"),
    }
}

fn put(db: &Connection, account: &str, id: usize, created: i64, pgn: &str, moves: &str) {
    db.execute(
        "INSERT INTO games (account, id, createdAt, lastMoveAt, rated, speed, perf, status,
           winner, color, opponent, moves, pgn)
         VALUES (?1, ?2, ?3, abs(random() % 1000000000), 1, 'blitz', 'blitz', 'mate', 'white', 'white', 'X', ?4, ?5)
         ON CONFLICT (account, id) DO UPDATE SET pgn = excluded.pgn, moves = excluded.moves,
           createdAt = excluded.createdAt, lastMoveAt = excluded.lastMoveAt",
        rusqlite::params![account, format!("g{id}"), created, moves, pgn],
    )
    .unwrap();
}

fn rows(db: &Connection, sql: &str) -> Vec<Vec<Sql>> {
    let mut select = db.prepare(sql).unwrap();
    let columns = select.column_count();
    select
        .query_map([], |row| (0..columns).map(|at| row.get(at)).collect())
        .unwrap()
        .map(|row| row.unwrap())
        .collect()
}

fn contents(file: &Path) -> Vec<(&'static str, Vec<Vec<Sql>>)> {
    let db = schema::open_read(file).unwrap();
    let orphans = "SELECT (SELECT COUNT(*) FROM own_sources s WHERE games > 0 AND
          (SELECT COUNT(*) FROM games WHERE id BETWEEN s.first AND s.first + s.games - 1)
             <> s.games)";
    let place = |id: &str| format!("(SELECT COUNT(*) FROM games o WHERE o.id < {id})");
    let mut all = vec![
        (
            "games",
            rows(
                &db,
                "SELECT w.name, b.name, e.name, g.site, g.date, g.date_key, g.year, g.round,
                   g.white_elo, g.black_elo, g.rating, g.low_elo, g.result, g.eco, g.opening,
                   g.fen, g.plies, g.moves, g.extra, i.score
                 FROM games g JOIN players w ON w.id = g.white JOIN players b ON b.id = g.black
                   LEFT JOIN events e ON e.id = g.event LEFT JOIN interest i ON i.game = g.id
                 ORDER BY g.id",
            ),
        ),
        (
            "tree",
            rows(
                &db,
                &format!(
                    "SELECT key, mv, white, draws, black, elo_sum, elo_n, {}, best_elo, {},
                       last_date FROM tree ORDER BY key, mv",
                    place("best_game"),
                    place("last_game")
                ),
            ),
        ),
        (
            "names",
            rows(
                &db,
                "SELECT name, norm FROM players UNION ALL SELECT name, norm FROM events
                 ORDER BY 1",
            ),
        ),
        (
            "words",
            rows(
                &db,
                "SELECT w.word, p.name FROM player_words w JOIN players p USING (id)
                 UNION ALL SELECT w.word, e.name FROM event_words w JOIN events e USING (id)
                 ORDER BY 1, 2",
            ),
        ),
        (
            "imports",
            rows(&db, "SELECT games, skipped, file FROM imports"),
        ),
        (
            "sources",
            rows(
                &db,
                "SELECT played, account, id, at, mark, games, skipped FROM own_sources
                 ORDER BY 1, 2, 3",
            ),
        ),
        ("orphans", rows(&db, orphans)),
    ];
    let places: HashMap<i64, i64> = rows(&db, "SELECT id FROM games ORDER BY id")
        .into_iter()
        .zip(0..)
        .map(|(row, place)| match row[0] {
            Sql::Integer(id) => (id, place),
            _ => unreachable!(),
        })
        .collect();
    let mut keys: HashSet<u64> = HashSet::new();
    let mut structures: HashSet<u32> = HashSet::new();
    let mut select = db.prepare("SELECT fen, moves FROM games").unwrap();
    let played = select
        .query_map([], |row| {
            Ok((row.get::<_, Option<String>>(0)?, row.get::<_, Vec<u8>>(1)?))
        })
        .unwrap();
    for (fen, code) in played.map(|row| row.unwrap()) {
        let start = gamedb::start_of(fen.as_deref()).unwrap();
        gamedb::walk_line(&start, &code, |pos, _| {
            keys.insert(gamedb::position_key(pos));
            structures.insert(gamedb::structure_key(pos));
            true
        });
    }
    let mut keys: Vec<u64> = keys.into_iter().collect();
    keys.sort_unstable();
    let looked_up = keys.into_iter().flat_map(|key| {
        tree::moves(&db, key).unwrap().into_iter().map(move |m| {
            let s = m.stats;
            [
                key as i64,
                i64::from(m.mv),
                i64::from(s.white),
                i64::from(s.draws),
                i64::from(s.black),
                s.elo_sum as i64,
                s.best_game,
                s.last_game,
            ]
        })
    });
    let looked_up = looked_up
        .map(|mut row| {
            row[6] = places[&row[6]];
            row[7] = places[&row[7]];
            row.into_iter().map(Sql::Integer).collect()
        })
        .collect();
    all.push(("lookups", looked_up));
    let mut structures: Vec<u32> = structures.into_iter().collect();
    structures.sort_unstable();
    let reached = structures
        .into_iter()
        .map(|key| {
            let games = deep::games(&db, key).unwrap();
            let places = games.iter().map(|id| Sql::Integer(places[id]));
            std::iter::once(Sql::Integer(i64::from(key)))
                .chain(places)
                .collect()
        })
        .collect();
    all.push(("reached", reached));
    all
}

impl Own {
    fn file(&self) -> PathBuf {
        self.games.inner.file(own::OWN_ID)
    }

    async fn change(&self, change: impl FnOnce(&Connection) + Send + 'static) {
        self.database
            .write_async(move |ctx| {
                change(ctx.db);
                Ok(())
            })
            .await
            .unwrap();
    }

    async fn assert_as_written_afresh(&self, step: &str) {
        self.assert_written_afresh_gives(&self.file(), step).await;
    }

    async fn assert_written_afresh_gives(&self, file: &Path, step: &str) {
        let other = tempfile::tempdir().unwrap();
        let afresh = GameDbService::new(&Config::new(other.path().to_path_buf()), TestHost::new());
        afresh.keep_own_after(Arc::clone(&self.database), NEVER_QUIET);
        assert_eq!(afresh.settle_own().await.passes, 1);
        let expected = afresh.inner.file(own::OWN_ID);
        assert_eq!(file.is_file(), expected.is_file(), "{step}");
        if expected.is_file() {
            for ((table, now), (_, afresh)) in contents(file).iter().zip(&contents(&expected)) {
                assert!(now == afresh, "{step}: {table}\n{now:?}\n{afresh:?}");
            }
        }
        afresh.close().await;
    }

    async fn ids(&self) -> Vec<u64> {
        let page = self.games.games(query(own::OWN_ID)).await.unwrap();
        page.games.iter().map(|game| game.id).collect()
    }
}

#[test]
fn your_games_changed_at_random_are_what_writing_them_afresh_gives() {
    random::check(8, |rng| {
        let runtime = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .enable_all()
            .build()
            .unwrap();
        runtime.block_on(changed_at_random(rng));
    });
}

async fn changed_at_random(rng: &mut random::Rng) {
    let mut own = Own::new(tempfile::tempdir().unwrap()).await;
    let first: Vec<_> = (0..40)
        .map(|id| (id, 1_000 * rng.below(60) as i64, text(rng)))
        .collect();
    own.change(move |db| {
        for (id, created, pgn) in &first {
            put(db, "Alice", *id, *created, pgn, "e4 e5");
        }
    })
    .await;
    own.keep(NEVER_QUIET);
    own.games.settle_own().await;
    let mut now = 100_000;
    for step in 0..24 {
        let account = *rng.pick(&["Alice", "bob"]).unwrap();
        let id = rng.below(60);
        let what = rng.below(12);
        let step = format!("step {step}, change {what} of {account} {id}");
        match what {
            0..=2 => {
                let games: Vec<_> = (0..1 + rng.below(4))
                    .map(|n| (100 + now as usize + n, text(rng)))
                    .collect();
                now += 1_000;
                own.change(move |db| {
                    for (id, pgn) in &games {
                        put(db, account, *id, now, pgn, "");
                    }
                    db.execute(
                        "DELETE FROM games WHERE rowid = (SELECT rowid FROM games
                           WHERE account = ?1 ORDER BY createdAt LIMIT 1)",
                        [account],
                    )
                    .unwrap();
                })
                .await;
            }
            3 | 4 => {
                let (created, pgn) = (1_000 * rng.below(60) as i64, text(rng));
                own.change(move |db| put(db, account, id, created, &pgn, "d4 d5 c4"))
                    .await;
            }
            5 => {
                let pgn = text(rng);
                own.change(move |db| {
                    put(db, "Alice", id, 5_000, &pgn, "");
                    put(db, "bob", id, 5_000, &pgn, "");
                })
                .await;
            }
            6 => {
                own.change(move |db| {
                    db.execute("DELETE FROM games WHERE id = ?1", [format!("g{id}")])
                        .unwrap();
                })
                .await;
            }
            7 => {
                own.change(move |db| {
                    db.execute(
                        "UPDATE games SET pgn = replace(pgn, 'W1', 'W2'), ratingDiff = 1,
                           createdAt = createdAt + 1 WHERE rowid % 7 = 0",
                        [],
                    )
                    .unwrap();
                })
                .await;
            }
            8 | 9 => {
                own.play(&format!("p{}", rng.below(6)), rng.chance(80))
                    .await
            }
            10 => {
                own.change(move |db| {
                    let gone = format!("p{}", id % 6);
                    db.execute("DELETE FROM archived_games WHERE id = ?1", [gone])
                        .unwrap();
                })
                .await;
            }
            _ if rng.chance(30) => {
                own.database
                    .write_async(move |ctx| {
                        crate::store::games::clear_account_data(ctx.db, account)
                    })
                    .await
                    .unwrap();
            }
            _ => {
                let pgn = text(rng);
                own = own.reopened().await;
                own.change(move |db| put(db, account, id, 7_000, &pgn, ""))
                    .await;
                own.keep(NEVER_QUIET);
            }
        }
        own.games.settle_own().await;
        own.assert_as_written_afresh(&step).await;
    }
    own.games.close().await;
}

fn many(games: usize) -> Vec<LichessGame> {
    (0..games)
        .map(|n| {
            let mut game = synced(&format!("g{n:04}"), &["e4", "e5", "Nf3"], true);
            game.created_at = 1_000_000 + 1_000 * n as i64;
            game
        })
        .collect()
}

#[tokio::test]
async fn a_few_changed_games_leave_every_other_game_as_it_was_written() {
    let own = Own::new(tempfile::tempdir().unwrap()).await;
    own.sync(many(40)).await;
    own.play("won", true).await;
    own.keep(NEVER_QUIET);
    let report = own.games.settle_own().await;
    assert_eq!((report.rebuilds, report.from_every_game), (1, 1));
    let before = own.ids().await;
    let newest = |n: i64| {
        let mut game = synced(&format!("new{n}"), &["d4", "d5"], true);
        game.created_at = 2_000_000 + n;
        game
    };
    for n in 0..5 {
        own.sync(vec![newest(n)]).await;
        own.change(move |db| {
            db.execute("DELETE FROM games WHERE id = ?1", [format!("g{n:04}")])
                .unwrap();
        })
        .await;
        own.play(&format!("lost{n}"), true).await;
        let report = own.games.settle_own().await;
        assert_eq!(
            (report.rebuilds, report.from_every_game),
            (2 + n as u64, 1),
            "one game more and one less is no reason to write the others"
        );
    }
    let after: HashSet<u64> = own.ids().await.into_iter().collect();
    assert_eq!(after.len(), 46);
    assert_eq!(before.iter().filter(|id| after.contains(id)).count(), 36);
    own.sync(vec![newest(4)]).await;
    let report = own.games.settle_own().await;
    assert_eq!((report.rebuilds, report.from_every_game), (6, 1));
    own.assert_as_written_afresh("one by one").await;
    let own = own.reopened().await;
    own.change(|db| {
        db.execute("DELETE FROM games WHERE id = 'g0030'", [])
            .unwrap();
    })
    .await;
    own.keep(NEVER_QUIET);
    let report = own.games.settle_own().await;
    assert_eq!((report.rebuilds, report.from_every_game), (1, 0));
    own.assert_as_written_afresh("changed while KChess was not following")
        .await;
    own.games.close().await;
}

#[tokio::test]
async fn one_changed_game_writes_a_small_part_of_a_large_file() {
    let own = Own::new(tempfile::tempdir().unwrap()).await;
    own.sync(many(1_500)).await;
    own.keep(NEVER_QUIET);
    own.games.settle_own().await;
    let log = |own: &Own| {
        let mut name = own.file().into_os_string();
        name.push("-wal");
        std::fs::metadata(name).map_or(0, |file| file.len())
    };
    let held_open = schema::open_read(&own.file()).unwrap();
    let games = |db: &Connection| rows(db, "SELECT COUNT(*) FROM games");
    games(&held_open);
    let mut game = synced("new", &["d4", "d5"], true);
    game.created_at = 9_000_000;
    own.sync(vec![game]).await;
    own.games.settle_own().await;
    let whole = std::fs::metadata(own.file()).unwrap().len();
    let written = log(&own);
    assert!(0 < written && written * 3 < whole, "{written} of {whole}");
    assert_eq!(games(&held_open), [[Sql::Integer(1_501)]]);
    own.games.close().await;
}

#[tokio::test]
async fn a_file_that_cannot_be_followed_is_written_from_every_game() {
    let own = Own::new(tempfile::tempdir().unwrap()).await;
    own.sync(many(5)).await;
    own.keep(NEVER_QUIET);
    own.games.settle_own().await;
    let spoil = [
        "UPDATE imports SET file = 'the hash an earlier release kept'",
        "DROP TABLE own_sources",
        "DROP TABLE tree",
        "UPDATE imports SET started_at = started_at - 8 * 24 * 60 * 60 * 1000;
         DELETE FROM tree; DELETE FROM lone_games; DELETE FROM deep;",
        "UPDATE imports SET started_at = started_at + 60 * 60 * 1000",
        "DELETE FROM games WHERE id = (SELECT MIN(id) FROM games)",
        "UPDATE own_sources SET games = 2 WHERE id = 'g0001'",
        "UPDATE imports SET file = NULL; UPDATE interest SET game = game + 3000000000;
         UPDATE games SET id = id + 3000000000",
    ];
    for (n, spoil) in (0..).zip(spoil) {
        Connection::open(own.file())
            .unwrap()
            .execute_batch(spoil)
            .unwrap();
        let mut game = synced(&format!("new{n}"), &["d4", "d5"], true);
        game.created_at = 5_000_000;
        own.sync(vec![game]).await;
        let report = own.games.settle_own().await;
        assert_eq!(report.from_every_game, 2 + n, "{spoil}");
        own.assert_as_written_afresh(spoil).await;
    }
    std::fs::write(own.file(), b"not a database").unwrap();
    own.play("won", true).await;
    assert_eq!(own.games.settle_own().await.from_every_game, 10);
    own.assert_as_written_afresh("damaged").await;
    own.games.close().await;
}

#[tokio::test]
async fn more_games_changed_than_are_followed_are_written_from_every_game() {
    let own = Own::new(tempfile::tempdir().unwrap()).await;
    own.sync(many(own_write::MOST_CHANGED * 2 + 3)).await;
    own.play("won", true).await;
    own.keep(NEVER_QUIET);
    own.games.settle_own().await;
    for (oldest, from_every_game) in [
        (own_write::MOST_CHANGED, 1),
        (own_write::MOST_CHANGED + 1, 2),
    ] {
        own.change(move |db| {
            db.execute(
                "DELETE FROM games WHERE rowid IN
                   (SELECT rowid FROM games ORDER BY createdAt LIMIT ?1)",
                [oldest as i64],
            )
            .unwrap();
        })
        .await;
        let report = own.games.settle_own().await;
        assert_eq!(report.from_every_game, from_every_game, "{oldest} fewer");
        own.assert_as_written_afresh(&format!("{oldest} fewer"))
            .await;
    }
    own.games.close().await;
}

#[tokio::test]
async fn a_power_cut_at_any_point_of_a_pass_is_followed_by_the_next_start() {
    let own = Own::new(tempfile::tempdir().unwrap()).await;
    own.sync(many(60)).await;
    own.play("won", true).await;
    own.keep(NEVER_QUIET);
    own.games.settle_own().await;
    let held_open = schema::open_read(&own.file()).unwrap();
    rows(&held_open, "SELECT COUNT(*) FROM games");
    own.change(|db| {
        db.execute("DELETE FROM games WHERE id IN ('g0000', 'g0007')", [])
            .unwrap();
    })
    .await;
    own.sync(vec![synced("new", &["d4", "d5"], true)]).await;
    assert_eq!(own.games.settle_own().await.from_every_game, 1);
    let mut log = own.file().into_os_string();
    log.push("-wal");
    let log = std::fs::read(log).unwrap();
    assert!(!log.is_empty());
    let parts = 12;
    for part in 0..=parts {
        let other = tempfile::tempdir().unwrap();
        let (games, _) = service(other.path());
        let file = games.inner.file(own::OWN_ID);
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        std::fs::copy(own.file(), &file).unwrap();
        let mut name = file.clone().into_os_string();
        name.push("-wal");
        std::fs::write(name, &log[..log.len() * part / parts]).unwrap();
        games.keep_own_after(Arc::clone(&own.database), NEVER_QUIET);
        let report = games.settle_own().await;
        let already = u64::from(part == parts);
        assert_eq!(
            (report.rebuilds, report.from_every_game),
            (1 - already, 0),
            "{part} of {parts} written"
        );
        own.assert_written_afresh_gives(&file, &format!("{part} of {parts} written"))
            .await;
        games.close().await;
    }
    drop(held_open);
    own.games.close().await;
}

#[tokio::test]
async fn games_squeezed_between_two_others_are_kept_in_their_order() {
    let own = Own::new(tempfile::tempdir().unwrap()).await;
    own.sync(many(2)).await;
    own.keep(NEVER_QUIET);
    own.games.settle_own().await;
    for n in 0..12 {
        let mut game = synced(&format!("new{n}"), &["d4", "d5"], true);
        game.created_at = 1_000_500 - n;
        own.sync(vec![game]).await;
        own.games.settle_own().await;
        own.assert_as_written_afresh(&format!("game {n} squeezed in"))
            .await;
    }
    let written = own.games.settle_own().await.from_every_game;
    assert!((2..8).contains(&written), "{written}");
    own.games.close().await;
}

#[tokio::test]
async fn changes_of_a_pass_that_was_stopped_are_read_by_the_next() {
    let own = Own::new(tempfile::tempdir().unwrap()).await;
    own.sync(many(5)).await;
    own.keep(NEVER_QUIET);
    own.games.settle_own().await;
    own.play("won", true).await;
    let settled = {
        let games = Arc::clone(&own.games);
        crate::tasks::spawn(async move { games.settle_own().await })
    };
    let build = tokio::time::timeout(Duration::from_secs(60), async {
        loop {
            if let Some(build) = lock(&own.games.inner.own.build).clone() {
                return build;
            }
            tokio::task::yield_now().await;
        }
    })
    .await
    .expect("a pass begins");
    build.cancel();
    let report = settled.await.unwrap();
    assert_eq!((report.passes, report.rebuilds), (2, 2));
    assert_eq!(report.from_every_game, 1);
    assert_eq!(own.own().await.unwrap().games, 6);
    own.assert_as_written_afresh("stopped").await;
    own.games.close().await;
}

#[tokio::test]
async fn your_games_are_searched_by_the_same_plans_as_the_same_games_imported() {
    const GAMES: usize = 1_500;
    let played = |n: usize| {
        let result = ["1-0", "0-1", "1/2-1/2"][n % 3];
        let elo = 1_400 + n / 3 + n * 7 % 300;
        format!(
            "[Event \"E\"]\n[Date \"{}.01.01\"]\n[White \"W{n}\"]\n[Black \"B\"]\n\
             [Result \"{result}\"]\n[WhiteElo \"{elo}\"]\n[BlackElo \"{elo}\"]\n\n\
             1. e4 e5 {result}\n\n",
            2_016 + n * 10 / GAMES,
        )
    };
    let own = Own::new(tempfile::tempdir().unwrap()).await;
    own.change(move |db| {
        for n in 0..GAMES {
            put(db, "Alice", n, 1_000 * n as i64, &played(n), "");
        }
    })
    .await;
    own.keep(NEVER_QUIET);
    own.games.settle_own().await;
    let other = tempfile::tempdir().unwrap();
    let pgn: String = (0..GAMES).map(played).collect();
    let id = write_database(other.path(), "Imported", &pgn).unwrap();
    let imported = other.path().join("databases").join(format!("{id}.kdb"));
    let dbs = [own.file(), imported].map(|file| schema::open_read(&file).unwrap());
    let all = GameDbQueryFields {
        limit: 20,
        ..GameDbQueryFields::default()
    };
    let draws = GameDbQueryFields {
        result: Some(GameDbResult::Draw),
        ..all.clone()
    };
    let rated = |min_elo| GameDbQueryFields {
        min_elo: Some(min_elo),
        ..all.clone()
    };
    let in_a_year = GameDbQueryFields {
        year_from: Some(2_020),
        year_to: Some(2_020),
        ..all.clone()
    };
    for filter in [
        all.clone(),
        draws.clone(),
        in_a_year,
        rated(1_500),
        rated(1_900),
        rated(2_150),
    ] {
        let total = search::games(&dbs[0], &filter).unwrap().total;
        for sort in [
            GameDbSort::Newest,
            GameDbSort::Oldest,
            GameDbSort::Rating,
            GameDbSort::Interest,
        ] {
            for offset in [0, total / 2, total * 4 / 5, total - 1] {
                let query = GameDbQueryFields {
                    sort: Some(sort),
                    offset: offset as u32,
                    ..filter.clone()
                };
                let [own, imported] = dbs.each_ref().map(|db| {
                    let page = planned_page(db, &query);
                    let (clauses, _) = search::filters(&query, 1, true);
                    let count = search::count_sql(db, &query, &clauses).unwrap();
                    (page.steps, page.from_the_end, page.skipped, count)
                });
                assert_eq!(own, imported, "{query:?}");
            }
        }
    }
    let [own_runs, imported_runs] = dbs.each_ref().map(|db| {
        let found = scan::candidates(db, &draws).unwrap();
        let widest = scan::widest_gap_read_through(db).unwrap();
        scan::runs_of_neighbours(&found, widest).count()
    });
    assert_eq!((own_runs, imported_runs), (1, 1));
    own.games.close().await;
}
