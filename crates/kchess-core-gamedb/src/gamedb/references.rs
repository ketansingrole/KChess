use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::AtomicBool;

use super::{
    GameDbService, StopOnDrop, endgames, insights, novelty, open_references, open_stoppable,
    opening, own, repertoire, similar, style, trends,
};
use kchess_contracts::error::{CoreError, Result};
use kchess_contracts::types::{
    GameDbNovelty, GameDbOpeningReport, GameDbOpeningTrends, GameDbSimilarGame, GameDbStyle,
};

type References = [(String, rusqlite::Connection)];

impl GameDbService {
    fn reference_files(&self) -> Vec<(String, PathBuf)> {
        self.inner
            .ids()
            .into_iter()
            .filter(|id| id != own::OWN_ID)
            .map(|id| {
                let file = self.inner.file(&id);
                (id, file)
            })
            .collect()
    }

    pub async fn opening_report(&self, fen: String) -> Result<GameDbOpeningReport> {
        let files = self.reference_files();
        let stop = StopOnDrop(Arc::new(AtomicBool::new(false)));
        let stopped = Arc::clone(&stop.0);
        let result = tokio::task::spawn_blocking(move || {
            opening::report(&open_references(files, &stopped), &fen, &stopped)
        })
        .await
        .map_err(|_| {
            CoreError::new(kchess_contracts::said::GAME_DATABASE_STOPPED_RETRY_THE_OPERATION)
        })
        .and_then(|result| result);
        drop(stop);
        self.inner.logged("opening report", result)
    }

    async fn over_references<T: Send + 'static>(
        &self,
        what: &'static str,
        work: impl FnOnce(&References, &Arc<AtomicBool>) -> Result<T> + Send + 'static,
    ) -> Result<T> {
        let files = self.reference_files();
        let stop = StopOnDrop(Arc::new(AtomicBool::new(false)));
        let stopped = Arc::clone(&stop.0);
        let result =
            tokio::task::spawn_blocking(move || work(&open_references(files, &stopped), &stopped))
                .await
                .map_err(|_| {
                    CoreError::new(kchess_contracts::said::THE_DATABASES_COULD_NOT_BE_READ_TRY)
                })
                .and_then(|found| found);
        drop(stop);
        self.inner.logged(what, result)
    }

    pub async fn opening_trends(&self, fen: String) -> Result<GameDbOpeningTrends> {
        self.over_references("opening trends", move |databases, stop| {
            trends::trends(databases, &fen, stop)
        })
        .await
    }

    pub async fn similar(&self, fen: String) -> Result<Vec<GameDbSimilarGame>> {
        self.over_references("similar games", move |databases, stop| {
            similar::find(databases, &fen, stop)
        })
        .await
    }

    pub async fn style(&self, database: String, name: String) -> Result<GameDbStyle> {
        if self.inner.info(&database).await?.is_none() {
            return Err(CoreError::new(
                kchess_contracts::said::THAT_DATABASE_IS_GONE,
            ));
        }
        let file = self.inner.file(&database);
        self.over_references("player style", move |databases, stop| {
            style::style(&open_stoppable(&file, stop)?, databases, &name, stop)
        })
        .await
    }

    pub async fn novelty(&self, line: novelty::Line) -> Result<GameDbNovelty> {
        let files = self.reference_files();
        let stop = StopOnDrop(Arc::new(AtomicBool::new(false)));
        let stopped = Arc::clone(&stop.0);
        let result = tokio::task::spawn_blocking(move || {
            novelty::find(&open_references(files, &stopped), &line, &stopped)
        })
        .await
        .map_err(|_| CoreError::new(kchess_contracts::said::THE_DATABASES_COULD_NOT_BE_READ_TRY))
        .and_then(|found| found);
        drop(stop);
        self.inner.logged("novelty", result)
    }

    pub async fn repertoire(
        &self,
        steps: Vec<kchess_contracts::types::RepertoireStep>,
    ) -> Result<Vec<kchess_contracts::types::GameDbRepertoireCheck>> {
        let files = self.reference_files();
        let stop = StopOnDrop(Arc::new(AtomicBool::new(false)));
        let stopped = Arc::clone(&stop.0);
        let result = tokio::task::spawn_blocking(move || {
            repertoire::check(&open_references(files, &stopped), &steps, &stopped)
        })
        .await
        .map_err(|_| CoreError::new(kchess_contracts::said::THE_DATABASES_COULD_NOT_BE_READ_TRY))
        .and_then(|found| found);
        drop(stop);
        self.inner.logged("repertoire check", result)
    }

    pub async fn repertoire_games(
        &self,
        steps: Vec<kchess_contracts::types::RepertoireStep>,
        color: shakmaty::Color,
        names: Vec<String>,
    ) -> Result<kchess_contracts::types::GameDbRepertoireGames> {
        if !self.inner.ids().iter().any(|id| id == own::OWN_ID) {
            return Ok(Default::default());
        }
        let file = self.inner.file(own::OWN_ID);
        let stop = StopOnDrop(Arc::new(AtomicBool::new(false)));
        let stopped = Arc::clone(&stop.0);
        let result = tokio::task::spawn_blocking(move || {
            let db = open_stoppable(&file, &stopped)?;
            repertoire::your_games(&db, &steps, color, &names, &stopped)
        })
        .await
        .map_err(|_| CoreError::new(kchess_contracts::said::YOUR_GAMES_COULD_NOT_BE_READ_TRY))
        .and_then(|found| found);
        drop(stop);
        self.inner.logged("repertoire check of your games", result)
    }

    pub async fn repertoire_player(
        &self,
        steps: Vec<kchess_contracts::types::RepertoireStep>,
        color: shakmaty::Color,
        database: String,
    ) -> Result<kchess_contracts::types::GameDbRepertoireGames> {
        let Some(info) = self.inner.info(&database).await? else {
            return Err(CoreError::new(
                kchess_contracts::said::THAT_DATABASE_IS_GONE,
            ));
        };
        let Some(player) = info.player else {
            return Err(CoreError::new(
                kchess_contracts::said::CHOOSE_A_PLAYERS_GAMES,
            ));
        };
        let file = self.inner.file(&database);
        let stop = StopOnDrop(Arc::new(AtomicBool::new(false)));
        let stopped = Arc::clone(&stop.0);
        let result = tokio::task::spawn_blocking(move || {
            let db = open_stoppable(&file, &stopped)?;
            repertoire::player_games(&db, &steps, color, &player.username, &stopped)
        })
        .await
        .map_err(|_| CoreError::new(kchess_contracts::said::THE_PLAYERS_GAMES_COULD_NOT_BE_READ))
        .and_then(|found| found);
        drop(stop);
        self.inner
            .logged("repertoire check of a player's games", result)
    }

    pub async fn insights(
        &self,
        database: String,
        filters: kchess_contracts::types::InsightsFilters,
        tablebases: crate::tablebase::Tablebases,
    ) -> Result<kchess_contracts::types::InsightsReport> {
        let Some(info) = self.inner.info(&database).await? else {
            return Err(CoreError::new(
                kchess_contracts::said::THAT_DATABASE_IS_GONE,
            ));
        };
        let Some(player) = info.player else {
            return Err(CoreError::new(
                kchess_contracts::said::CHOOSE_A_PLAYERS_GAMES,
            ));
        };
        let file = self.inner.file(&database);
        let host = Arc::clone(&self.inner.host);
        let now = crate::time::now_ms() as f64;
        let stop = StopOnDrop(Arc::new(AtomicBool::new(false)));
        let stopped = Arc::clone(&stop.0);
        let result = tokio::task::spawn_blocking(move || {
            let tables = tablebases.tables();
            let db = open_stoppable(&file, &stopped)?;
            insights::insights(
                &*host,
                &db,
                &filters.of(&player.username),
                player.rated,
                now,
                tables.as_deref(),
                &stopped,
            )
        })
        .await
        .map_err(|_| CoreError::new(kchess_contracts::said::THE_PLAYERS_GAMES_COULD_NOT_BE_READ))
        .and_then(|report| report);
        drop(stop);
        self.inner.logged("player insights", result)
    }

    pub async fn your_endgames(
        &self,
        names: Vec<String>,
        tablebases: crate::tablebase::Tablebases,
    ) -> Result<kchess_contracts::types::YourEndgames> {
        use kchess_contracts::types::YourEndgames;
        let own = self.inner.ids().iter().any(|id| id == own::OWN_ID);
        let file = self.inner.file(own::OWN_ID);
        let stop = StopOnDrop(Arc::new(AtomicBool::new(false)));
        let stopped = Arc::clone(&stop.0);
        let result = tokio::task::spawn_blocking(move || {
            let Some(tables) = tablebases.tables() else {
                return Ok(YourEndgames::default());
            };
            if !own {
                return Ok(YourEndgames {
                    tables: true,
                    ..YourEndgames::default()
                });
            }
            let db = open_stoppable(&file, &stopped)?;
            let (games, endgames) = endgames::your_endgames(&db, &names, &tables, &stopped)?;
            Ok(YourEndgames {
                tables: true,
                games,
                endgames,
            })
        })
        .await
        .map_err(|_| CoreError::new(kchess_contracts::said::YOUR_GAMES_COULD_NOT_BE_READ_TRY))
        .and_then(|found| found);
        drop(stop);
        self.inner.logged("your endgames", result)
    }

    pub async fn repertoire_build(
        &self,
        color: shakmaty::Color,
        database: String,
        names: Vec<String>,
    ) -> Result<kchess_contracts::types::GameDbRepertoireBuilt> {
        let Some(info) = self.inner.info(&database).await? else {
            return Err(CoreError::new(
                kchess_contracts::said::THAT_DATABASE_IS_GONE,
            ));
        };
        let names = match info.player {
            Some(player) => vec![player.username.clone()],
            None if database == own::OWN_ID => names,
            None => {
                return Err(CoreError::new(
                    kchess_contracts::said::CHOOSE_YOUR_GAMES_OR_A_PLAYERS_GAMES,
                ));
            }
        };
        let file = self.inner.file(&database);
        let stop = StopOnDrop(Arc::new(AtomicBool::new(false)));
        let stopped = Arc::clone(&stop.0);
        let result = tokio::task::spawn_blocking(move || {
            let db = open_stoppable(&file, &stopped)?;
            let (games, tree) = repertoire::build(&db, color, &names, &stopped)?;
            let moves = tree_moves(&tree);
            let pgn = tree.to_pgn();
            Ok(kchess_contracts::types::GameDbRepertoireBuilt { games, moves, pgn })
        })
        .await
        .map_err(|_| CoreError::new(kchess_contracts::said::THE_GAMES_COULD_NOT_BE_READ_TRY))
        .and_then(|built| built);
        drop(stop);
        self.inner.logged("repertoire from games", result)
    }
}

fn tree_moves(tree: &kchess_domain::tree::TreeNode) -> u64 {
    let mut count = 0;
    let mut open = vec![tree];
    while let Some(node) = open.pop() {
        count += node.children.len() as u64;
        open.extend(node.children.iter());
    }
    count
}

#[cfg(test)]
mod tests {
    use super::super::tests::{GAMES, imported, service, source};
    use super::*;

    const START: &str = "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1";

    #[tokio::test]
    async fn the_opening_report_leaves_out_your_games() {
        let (profile, files) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
        let (games, _) = service(profile.path());
        let first = imported(&games, source(files.path(), "a.pgn", GAMES.as_bytes()))
            .await
            .database
            .id;
        let one = games.opening_report(START.into()).await.unwrap();
        assert_eq!((one.white, one.draws, one.black), (1, 1, 1));
        let dir = profile.path().join("databases");
        std::fs::copy(
            dir.join(format!("{first}.kdb")),
            dir.join(format!("{}.kdb", own::OWN_ID)),
        )
        .unwrap();
        let with_own = games.opening_report(START.into()).await.unwrap();
        assert_eq!((with_own.white, with_own.draws, with_own.black), (1, 1, 1));
        imported(&games, source(files.path(), "b.pgn", GAMES.as_bytes())).await;
        let two = games.opening_report(START.into()).await.unwrap();
        assert_eq!((two.white, two.draws, two.black), (2, 2, 2));
    }
}
