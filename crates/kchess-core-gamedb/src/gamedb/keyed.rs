use rusqlite::{CachedStatement, Connection};

use crate::store::sql::Sql as _;
use kchess_contracts::error::Result;

pub(super) fn prepare<'db>(db: &'db Connection, sql: &str) -> Result<CachedStatement<'db>> {
    db.prepare_cached(&sql.replace('?', "+?")).sql()
}

#[cfg(test)]
mod tests {
    use std::path::{Path, PathBuf};
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, Ordering};

    use kchess_testkit::random;
    use rusqlite::hooks::{AuthContext, Authorization};

    use super::super::explore::Reached;
    use super::super::tests::random_line;
    use super::super::{edit, scan, schema, search, tree, write_database};
    use super::*;

    const GAMES: i64 = 60;

    fn analyzed_database(profile: &Path) -> PathBuf {
        let mut rng = random::Rng::new(3);
        let pgn: String = (1..=GAMES)
            .map(|game| {
                let line = random_line(&mut rng, 30, 4);
                format!("[White \"P{game}\"]\n[Black \"Q\"]\n[Result \"1-0\"]\n\n{line} 1-0\n\n")
            })
            .collect();
        let id = write_database(profile, "Many", &pgn).unwrap();
        let file = profile.join("databases").join(format!("{id}.kdb"));
        let statistics_of_an_earlier_release =
            "INSERT INTO lone SELECT key, mv, 1 FROM tree; ANALYZE; DELETE FROM lone;";
        Connection::open(&file)
            .unwrap()
            .execute_batch(statistics_of_an_earlier_release)
            .unwrap();
        file
    }

    fn assert_kept_compiled(
        what: &str,
        mut db: Connection,
        keys: &[i64],
        read: impl Fn(&Connection, i64),
    ) {
        let compiling = Arc::new(AtomicBool::new(false));
        let seen = Arc::clone(&compiling);
        db.authorizer(Some(move |_: AuthContext<'_>| {
            seen.store(true, Ordering::Relaxed);
            Authorization::Allow
        }))
        .unwrap();
        assert!(keys.len() > 10, "{what}: too few to tell");
        keys.iter().for_each(|key| read(&db, *key));
        assert!(compiling.swap(false, Ordering::Relaxed), "{what}: not seen");
        let again = keys.iter().filter(|key| {
            read(&db, **key);
            compiling.swap(false, Ordering::Relaxed)
        });
        assert_eq!(again.count(), 0, "{what} was compiled again");
    }

    #[test]
    fn games_and_positions_read_again_compile_nothing() {
        let profile = tempfile::tempdir().unwrap();
        let file = analyzed_database(profile.path());
        let never = AtomicBool::new(false);
        let read = || schema::open_read(&file).unwrap();
        let ids: Vec<i64> = (2..=GAMES).collect();
        assert_kept_compiled("a game", read(), &ids, |db, id| {
            assert!(search::stored(db, id as u64).unwrap().is_some());
        });
        assert_kept_compiled("a game's row", read(), &ids, |db, id| {
            assert_eq!(search::rows(db, &[id]).unwrap().len(), 1);
        });
        assert_kept_compiled("a chosen game", read(), &ids, |db, id| {
            let chosen = edit::Selection::Games(vec![id as u64]);
            assert_eq!(edit::selected(db, &chosen, &never).unwrap(), [id]);
        });
        assert_kept_compiled("a game scanned", read(), &ids, |db, id| {
            let game = Reached {
                id,
                result: None,
                rating: None,
                date: 0,
            };
            let seen = scan::scanned(db, &[game], &never, |_| Some(())).unwrap();
            assert_eq!(seen.len(), 1);
        });
        assert_kept_compiled("a position", read(), &positions(&read()), |db, key| {
            assert!(!tree::moves(db, key as u64).unwrap().is_empty());
        });
    }

    fn positions(db: &Connection) -> Vec<i64> {
        db.prepare("SELECT DISTINCT key FROM tree")
            .unwrap()
            .query_map([], |row| row.get(0))
            .unwrap()
            .map(|key| key.unwrap())
            .collect()
    }
}
