use std::sync::Arc;
use std::sync::atomic::AtomicBool;

use super::{GameDbService, StopOnDrop, event, explore, names, report, scan, search, tree};
use kchess_contracts::error::{CoreError, Result};
use kchess_contracts::types::{
    GameDbEventReport, GameDbNameGroup, GameDbPage, GameDbPlayerReport, GameDbQueryFields,
    LookupOptionsFields, PositionLookup,
};

impl GameDbService {
    pub async fn player_report(&self, id: &str, name: String) -> Result<GameDbPlayerReport> {
        let lane = self.inner.reader(id)?;
        let result = lane.run(move |db| report::player(db, &name)).await;
        self.inner.logged("player report", result)
    }

    pub async fn event_report(&self, id: &str, game: u64) -> Result<GameDbEventReport> {
        let lane = self.inner.reader(id)?;
        let result = lane.run(move |db| event::report(db, game)).await;
        self.inner.logged("event report", result)
    }

    pub async fn name_groups(&self, id: &str) -> Result<Vec<GameDbNameGroup>> {
        let lane = self.inner.reader(id)?;
        let result = lane.run(names::groups).await;
        self.inner.logged("name groups", result)
    }

    pub async fn games(&self, query: GameDbQueryFields) -> Result<GameDbPage> {
        let stop = StopOnDrop(Arc::new(AtomicBool::new(false)));
        let stopped = Arc::clone(&stop.0);
        let listed = Arc::clone(&self.inner.listed);
        let result = match self.inner.reader(&query.database) {
            Ok(lane) if query.position.is_some() || scan::deep(&query) => {
                let flag = Arc::clone(&stopped);
                lane.run_stoppable(stopped, move |db| {
                    explore::games_at(db, &query, &listed, &flag)
                })
                .await
            }
            Ok(lane) => {
                lane.run_stoppable(stopped, move |db| search::games(db, &query))
                    .await
            }
            Err(error) => Err(error),
        };
        drop(stop);
        self.inner.logged("games", result)
    }

    pub async fn game(&self, id: &str, game: u64) -> Result<String> {
        let result = match self.inner.reader(id) {
            Ok(lane) => lane.run(move |db| search::pgn(db, game)).await,
            Err(error) => Err(error),
        };
        self.inner.logged("game", result)
    }

    #[doc(hidden)]
    pub async fn tree(&self, id: &str, key: u64) -> Result<Vec<tree::TreeMove>> {
        let result = match self.inner.reader(id) {
            Ok(lane) => lane.run(move |db| tree::moves(db, key)).await,
            Err(error) => Err(error),
        };
        self.inner.logged("tree", result)
    }

    pub async fn lookup(
        &self,
        fen: String,
        options: LookupOptionsFields,
    ) -> Result<PositionLookup> {
        let Some(id) = options.database.clone() else {
            return Err(CoreError::new(
                kchess_contracts::said::CHECK_CHOOSE_A_GAME_DATABASE,
            ));
        };
        let stop = StopOnDrop(Arc::new(AtomicBool::new(false)));
        let stopped = Arc::clone(&stop.0);
        let result = match self.inner.reader(&id) {
            Ok(lane) => {
                let flag = Arc::clone(&stopped);
                lane.run_stoppable(stopped, move |db| {
                    explore::lookup(db, &id, &fen, &options, crate::time::now_ms(), &flag)
                })
                .await
            }
            Err(error) => Err(error),
        };
        drop(stop);
        let saved = self.inner.logged("lookup", result)?;
        Ok(PositionLookup {
            saved,
            cached: false,
            stale: false,
            message: None,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::{GAMES, imported, query, service, source};
    use super::*;

    #[tokio::test]
    async fn a_page_past_the_last_game_is_empty_and_still_counts_them() {
        let (profile, files) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
        let (games, _) = service(profile.path());
        let id = imported(&games, source(files.path(), "g.pgn", GAMES.as_bytes()))
            .await
            .database
            .id;
        let page = |offset: u32, limit: u32| {
            let query = GameDbQueryFields {
                offset,
                limit,
                ..query(&id)
            };
            games.games(query)
        };
        let last = page(2, 2).await.unwrap();
        assert_eq!((last.total, last.games.len(), last.offset), (3, 1, 2));
        for offset in [3, 50] {
            let past = page(offset, 2).await.unwrap();
            assert_eq!((past.total, past.games.len()), (3, 0), "offset {offset}");
        }
        let mut seen = Vec::new();
        for offset in 0..3 {
            let one = page(offset, 1).await.unwrap();
            assert_eq!(one.games.len(), 1);
            seen.push(one.games[0].id);
        }
        seen.sort_unstable();
        seen.dedup();
        assert_eq!(seen.len(), 3);
    }

    #[tokio::test]
    async fn what_is_not_there_is_refused_and_nothing_is_made_for_it() {
        let (profile, files) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
        let (games, _) = service(profile.path());
        let id = imported(&games, source(files.path(), "g.pgn", GAMES.as_bytes()))
            .await
            .database
            .id;
        let gone = "That database is not on this computer.";
        for database in ["games-000000", "../g", ""] {
            assert_eq!(
                games.game(database, 1).await.unwrap_err().message,
                gone,
                "{database:?}"
            );
            assert_eq!(
                games.games(query(database)).await.unwrap_err().message,
                gone
            );
            assert_eq!(games.tree(database, 0).await.unwrap_err().message, gone);
            let report = games.player_report(database, "Smith".into()).await;
            assert_eq!(report.unwrap_err().message, gone);
        }
        let missing = games.game(&id, 999).await.unwrap_err();
        assert_eq!(missing.message, "That game is not in this database.");
        let in_folder = std::fs::read_dir(profile.path().join("databases"))
            .unwrap()
            .filter(|entry| {
                let name = entry.as_ref().unwrap().file_name();
                let name = name.to_string_lossy();
                !name.ends_with("-wal") && !name.ends_with("-shm")
            })
            .count();
        assert_eq!(in_folder, 1);
    }
}
