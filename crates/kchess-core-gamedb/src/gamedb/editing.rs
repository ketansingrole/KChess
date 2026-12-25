use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::AtomicBool;

use super::{
    COPY_PREFIX, FEW_ROWS, GameDbService, Reporter, StopOnDrop, TREE_ROWS, edit, failed, import,
    names, new_id, own, progress, schema, search,
};
use crate::store::sql::Sql as _;
use crate::tasks::lock;
use kchess_contracts::check::PgnPacking;
use kchess_contracts::error::{CoreError, Result};
use kchess_contracts::types::{DatabaseSource, GameDbImported, GameDbPhase as Phase, GameDbSaved};
use kchess_domain::gamedb;

impl GameDbService {
    async fn selected(&self, id: &str, selection: edit::Selection) -> Result<Vec<i64>> {
        if let edit::Selection::Search(query) = &selection
            && query.database != id
        {
            return Err(CoreError::new(
                kchess_contracts::said::THAT_SEARCH_IS_OF_ANOTHER_DATABASE,
            ));
        }
        let stop = StopOnDrop(Arc::new(AtomicBool::new(false)));
        let stopped = Arc::clone(&stop.0);
        let lane = self.inner.reader(id)?;
        let flag = Arc::clone(&stopped);
        lane.run_stoppable(stopped, move |db| edit::selected(db, &selection, &flag))
            .await
    }

    async fn save_inner(
        &self,
        into: edit::Into,
        pgn: String,
        replacing: Option<u64>,
    ) -> Result<GameDbSaved> {
        let (id, target) = match into {
            edit::Into::Existing(id) => {
                own::refuse(
                    &id,
                    kchess_contracts::said::YOUR_GAMES_HOLDS_ONLY_YOUR_OWN_GAMES,
                )?;
                let file = self.inner.file(&id);
                if !file.is_file() {
                    return Err(CoreError::new(
                        kchess_contracts::said::THAT_DATABASE_IS_NOT_ON_THIS_COMPUTER,
                    ));
                }
                let target = match replacing {
                    Some(old) => import::Target::Swap {
                        file,
                        old: i64::try_from(old).unwrap_or(i64::MAX),
                    },
                    None => import::Target::Existing { file },
                };
                (id, target)
            }
            edit::Into::New(name) => {
                let id = new_id(&name);
                std::fs::create_dir_all(&self.inner.dir).map_err(|e| {
                    CoreError::caused_by(
                        kchess_contracts::said::COULD_NOT_CREATE_THE_DATABASES_FOLDER,
                        e,
                    )
                })?;
                let target = self
                    .inner
                    .new_target(&id, name, DatabaseSource::Imported, None);
                (id, target)
            }
        };
        let id = id.as_str();
        let file = self.inner.file(id);
        let mut guard = self.claim(id)?;
        let running = Arc::clone(&guard.running);
        let mut reporter = Reporter::new(&self.inner.host, id, &running.cancel);
        let dir = self.inner.dir.clone();
        let outcome = tokio::task::spawn_blocking(move || {
            let total_bytes = pgn.len() as u64;
            let input = import::Input {
                reader: std::io::Cursor::new(pgn.into_bytes()),
                total_bytes,
                packing: PgnPacking::Plain,
                label: None,
                keep: None,
                entry: None,
            };
            let count = import::read_into(input, &target, &dir, FEW_ROWS, &mut reporter)?;
            if count.games == 0 {
                if let import::Target::New { file, .. } = &target {
                    import::remove_files(file);
                }
                return Err(CoreError::new(
                    kchess_contracts::said::NO_GAME_COULD_BE_READ_FROM_THAT,
                ));
            }
            if let import::Target::New { file, .. } = &target {
                crate::store::restrict_database(file, reporter.host.as_ref(), "gamedb");
            }
            let game: i64 = schema::open_read(&file)?
                .query_row("SELECT MAX(id) FROM games", [], |row| row.get(0))
                .sql()?;
            Ok((count, game as u64))
        })
        .await
        .map_err(|_| CoreError::new(kchess_contracts::said::THE_GAME_COULD_NOT_BE_SAVED_TRY))
        .and_then(|outcome| outcome);
        let (count, game) = match outcome {
            Ok(saved) => saved,
            Err(error) => {
                guard.end = Some(failed(&running, id, &error));
                return Err(error);
            }
        };
        self.inner.listed.forget();
        let database = self.inner.info(id).await?.ok_or_else(|| {
            CoreError::new(kchess_contracts::said::THE_DATABASE_COULD_NOT_BE_READ_AFTER_2)
        })?;
        guard.end = Some(progress(Phase::Done, id, count, None));
        Ok(GameDbSaved { database, game })
    }

    pub async fn add_games(&self, into: edit::Into, pgn: String) -> Result<GameDbSaved> {
        let result = self.save_inner(into, pgn, None).await;
        self.inner.logged("add", result)
    }

    pub async fn replace_game(&self, id: &str, game: u64, pgn: String) -> Result<GameDbSaved> {
        let into = edit::Into::Existing(id.to_string());
        let result = self.save_inner(into, pgn, Some(game)).await;
        self.inner.logged("replace", result)
    }

    pub async fn delete_games(&self, id: &str, selection: edit::Selection) -> Result<u64> {
        let result = self.delete_games_inner(id, selection).await;
        self.inner.logged("delete games", result)
    }

    async fn delete_games_inner(&self, id: &str, selection: edit::Selection) -> Result<u64> {
        own::refuse(
            id,
            kchess_contracts::said::YOUR_GAMES_FOLLOWS_THE_GAMES_YOU_SYNC_2,
        )?;
        let mut guard = self.claim(id)?;
        let running = Arc::clone(&guard.running);
        let ids = match self.selected(id, selection).await {
            Ok(ids) => ids,
            Err(error) => {
                guard.end = Some(failed(&running, id, &error));
                return Err(error);
            }
        };
        if ids.is_empty() {
            guard.end = Some(progress(Phase::Done, id, import::Count::default(), None));
            return Ok(0);
        }
        let mut reporter = Reporter::new(&self.inner.host, id, &running.cancel);
        reporter.send(Phase::Indexing, import::Count::default(), true);
        let (file, dir) = (self.inner.file(id), self.inner.dir.clone());
        let outcome = tokio::task::spawn_blocking(move || {
            let kept = keep_deleted(&file, &ids);
            edit::remove(&file, &dir, &ids, TREE_ROWS, &mut reporter).map(|removed| (removed, kept))
        })
        .await
        .map_err(|_| CoreError::new(kchess_contracts::said::THE_GAMES_COULD_NOT_BE_DELETED_TRY))
        .and_then(|outcome| outcome);
        match outcome {
            Ok((removed, kept)) => {
                let mut deleted = lock(&self.inner.deleted);
                match kept {
                    Some(kept) => deleted.insert(id.to_string(), kept),
                    None => deleted.remove(id),
                };
                drop(deleted);
                self.inner.listed.forget();
                guard.end = Some(progress(Phase::Done, id, import::Count::default(), None));
                Ok(removed)
            }
            Err(error) => {
                guard.end = Some(failed(&running, id, &error));
                Err(error)
            }
        }
    }

    pub async fn restore_deleted(&self, id: &str) -> Result<GameDbImported> {
        let kept = lock(&self.inner.deleted).remove(id);
        let Some(kept) = kept else {
            return Err(CoreError::new(
                kchess_contracts::said::THOSE_GAMES_CAN_NO_LONGER_BE_PUT,
            ));
        };
        let path = kept.to_string_lossy().into_owned();
        let result = self
            .import(
                path,
                PgnPacking::Plain,
                Some(id.to_string()),
                None,
                DatabaseSource::Imported,
            )
            .await;
        if result.is_err() {
            lock(&self.inner.deleted).insert(id.to_string(), kept);
        }
        result
    }

    pub async fn duplicates(&self, id: &str) -> Result<u64> {
        let result = self
            .selected(id, edit::Selection::Duplicates)
            .await
            .map(|ids| ids.len() as u64);
        self.inner.logged("duplicates", result)
    }

    pub async fn merge_names(&self, id: &str, into: String, names: Vec<String>) -> Result<u64> {
        own::refuse(
            id,
            kchess_contracts::said::YOUR_GAMES_NAMES_THE_PLAYERS_AS_THEIR,
        )?;
        let file = self.inner.file(id);
        if !file.is_file() {
            return Err(CoreError::new(
                kchess_contracts::said::THAT_DATABASE_IS_NOT_ON_THIS_COMPUTER,
            ));
        }
        let mut guard = self.claim(id)?;
        let result = tokio::task::spawn_blocking(move || names::merge(&file, &into, &names))
            .await
            .map_err(|_| CoreError::new(kchess_contracts::said::THE_NAMES_COULD_NOT_BE_MERGED_TRY))
            .and_then(|result| result);
        guard.end = Some(match &result {
            Ok(_) => progress(Phase::Done, id, import::Count::default(), None),
            Err(error) => failed(&guard.running, id, error),
        });
        if result.is_ok() {
            self.inner.listed.forget();
        }
        self.inner.logged("merge names", result)
    }

    pub async fn copy_games(
        &self,
        from: &str,
        selection: edit::Selection,
        into: Option<String>,
        name: Option<String>,
    ) -> Result<GameDbImported> {
        let result = self.copy_games_inner(from, selection, into, name).await;
        self.inner.logged("copy games", result)
    }

    async fn copy_games_inner(
        &self,
        from: &str,
        selection: edit::Selection,
        into: Option<String>,
        name: Option<String>,
    ) -> Result<GameDbImported> {
        let source = self.inner.info(from).await?.ok_or_else(|| {
            CoreError::new(kchess_contracts::said::THAT_DATABASE_IS_NOT_ON_THIS_COMPUTER)
        })?;
        let id = match &into {
            Some(into) if into == from => {
                return Err(CoreError::new(
                    kchess_contracts::said::CHOOSE_ANOTHER_DATABASE_TO_COPY_THEM_INTO,
                ));
            }
            Some(into) => {
                own::refuse(
                    into,
                    kchess_contracts::said::YOUR_GAMES_HOLDS_ONLY_YOUR_OWN_GAMES,
                )?;
                if !self.inner.file(into).is_file() {
                    return Err(CoreError::new(
                        kchess_contracts::said::THAT_DATABASE_IS_NOT_ON_THIS_COMPUTER,
                    ));
                }
                into.clone()
            }
            None => new_id(name.as_deref().unwrap_or(&source.name)),
        };
        let mut guard = self.claim(&id)?;
        let running = Arc::clone(&guard.running);
        let ids = match self.selected(from, selection).await {
            Ok(ids) => ids,
            Err(error) => {
                guard.end = Some(failed(&running, &id, &error));
                return Err(error);
            }
        };
        let target = match into {
            Some(_) => import::Target::Existing {
                file: self.inner.file(&id),
            },
            None => self.inner.new_target(
                &id,
                name.unwrap_or_else(|| source.name.clone()),
                DatabaseSource::Imported,
                None,
            ),
        };
        let mut reporter = Reporter::new(&self.inner.host, &id, &running.cancel);
        reporter.send(Phase::Reading, import::Count::default(), true);
        let (from_file, dir) = (self.inner.file(from), self.inner.dir.clone());
        let label = source.name.clone();
        let outcome = tokio::task::spawn_blocking(move || {
            let mut copy = tempfile::Builder::new()
                .prefix(COPY_PREFIX)
                .suffix(".pgn")
                .tempfile_in(&dir)
                .map_err(|cause| {
                    CoreError::caused_by(kchess_contracts::said::COULD_NOT_COPY_THE_GAMES, cause)
                })?;
            {
                let db = schema::open_read(&from_file)?;
                let cancelled = || reporter.cancel.is_cancelled();
                let mut out = std::io::BufWriter::new(copy.as_file_mut());
                edit::write_pgn(&db, &ids, &mut out, &cancelled)?;
            }
            let file = copy.reopen().map_err(|cause| {
                CoreError::caused_by(kchess_contracts::said::COULD_NOT_COPY_THE_GAMES, cause)
            })?;
            let total_bytes = file.metadata().map_or(0, |meta| meta.len());
            let input = import::Input {
                reader: file,
                total_bytes,
                packing: PgnPacking::Plain,
                label: Some(label),
                keep: None,
                entry: None,
            };
            let count = import::read_into(input, &target, &dir, TREE_ROWS, &mut reporter)?;
            if let import::Target::New { file, .. } = &target {
                crate::store::restrict_database(file, reporter.host.as_ref(), "gamedb");
            }
            Ok(count)
        })
        .await
        .map_err(|_| CoreError::new(kchess_contracts::said::THE_GAMES_COULD_NOT_BE_COPIED_TRY))
        .and_then(|outcome| outcome);
        let count = match outcome {
            Ok(count) => count,
            Err(error) => {
                guard.end = Some(failed(&running, &id, &error));
                return Err(error);
            }
        };
        let database = self.inner.info(&id).await?.ok_or_else(|| {
            CoreError::new(kchess_contracts::said::THE_DATABASE_COULD_NOT_BE_READ_AFTER_3)
        })?;
        guard.end = Some(progress(Phase::Done, &id, count, None));
        Ok(GameDbImported {
            database,
            added: count.games,
            skipped: count.skipped,
        })
    }

    pub async fn export(&self, id: &str, selection: edit::Selection, path: String) -> Result<u64> {
        let result = self.export_inner(id, selection, path).await;
        self.inner.logged("export", result)
    }

    async fn export_inner(
        &self,
        id: &str,
        selection: edit::Selection,
        path: String,
    ) -> Result<u64> {
        let ids = self.selected(id, selection).await?;
        let (file, profile) = (self.inner.file(id), self.inner.profile.clone());
        tokio::task::spawn_blocking(move || {
            let path = PathBuf::from(path);
            let unwritable = |cause| {
                CoreError::caused_by(
                    kchess_contracts::said::COULD_NOT_SAVE_THE_GAMES_THERE,
                    cause,
                )
            };
            let folder = path.parent().ok_or_else(|| {
                CoreError::new(kchess_contracts::said::COULD_NOT_SAVE_THE_GAMES_THERE_CHOOSE)
            })?;
            let real = std::fs::canonicalize(folder).map_err(unwritable)?;
            if let Ok(profile) = std::fs::canonicalize(&profile)
                && real.starts_with(&profile)
            {
                return Err(CoreError::new(
                    kchess_contracts::said::SAVE_THEM_OUTSIDE_KCHESSS_OWN_FOLDER,
                ));
            }
            let mut out = tempfile::Builder::new()
                .prefix(".kchess-export-")
                .tempfile_in(&real)
                .map_err(unwritable)?;
            let db = schema::open_read(&file)?;
            let written = {
                let mut writer = std::io::BufWriter::new(out.as_file_mut());
                edit::write_pgn(&db, &ids, &mut writer, &|| false)?
            };
            out.persist(&path).map_err(|cause| {
                CoreError::caused_by(
                    kchess_contracts::said::COULD_NOT_SAVE_THE_GAMES_THERE,
                    cause.error,
                )
            })?;
            Ok(written)
        })
        .await
        .map_err(|_| CoreError::new(kchess_contracts::said::THE_GAMES_COULD_NOT_BE_SAVED_TRY))?
    }

    pub async fn merge_games(
        &self,
        id: &str,
        selection: edit::Selection,
    ) -> Result<(kchess_domain::tree::merge::Merged, String)> {
        let result = self.merge_games_inner(id, selection).await;
        self.inner.logged("merge games", result)
    }

    async fn merge_games_inner(
        &self,
        id: &str,
        selection: edit::Selection,
    ) -> Result<(kchess_domain::tree::merge::Merged, String)> {
        use kchess_domain::tree::merge::Merger;
        let info = self.inner.info(id).await?.ok_or_else(|| {
            CoreError::new(kchess_contracts::said::THAT_DATABASE_IS_NOT_ON_THIS_COMPUTER)
        })?;
        let ids = self.selected(id, selection).await?;
        if ids.is_empty() {
            return Err(CoreError::new(kchess_contracts::said::NO_GAMES_TO_MERGE));
        }
        let lane = self.inner.reader(id)?;
        let merged = lane
            .run(move |db| {
                let mut merger = Merger::new();
                for (read, &game) in ids.iter().enumerate() {
                    if merger.full() {
                        merger.no_room_for(ids.len() - read);
                        break;
                    }
                    let stored = search::stored(db, game as u64)?;
                    match stored.as_ref().and_then(gamedb::game_of) {
                        Some(game) => {
                            merger.add(&game);
                        }
                        None => merger.unreadable(),
                    }
                }
                merger.finish().ok_or_else(|| {
                    CoreError::new(kchess_contracts::said::NONE_OF_THESE_GAMES_COULD_BE_MERGED)
                })
            })
            .await?;
        Ok((merged, info.name))
    }
}

fn keep_deleted(file: &std::path::Path, ids: &[i64]) -> Option<tempfile::TempPath> {
    let mut kept = tempfile::Builder::new()
        .prefix("kchess-deleted-")
        .suffix(".pgn")
        .tempfile()
        .ok()?;
    let db = schema::open_read(file).ok()?;
    let written = {
        let mut out = std::io::BufWriter::new(kept.as_file_mut());
        edit::write_pgn(&db, ids, &mut out, &|| false).ok()?
    };
    (written > 0).then(|| kept.into_temp_path())
}

#[cfg(test)]
mod tests {
    use super::super::tests::{GAMES, imported, service, source};

    #[tokio::test]
    async fn a_replacement_with_no_game_leaves_the_game_it_would_replace() {
        let (profile, files) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
        let (games, host) = service(profile.path());
        let id = imported(&games, source(files.path(), "g.pgn", GAMES.as_bytes()))
            .await
            .database
            .id;
        let before = games.game(&id, 1).await.unwrap();
        let error = games
            .replace_game(&id, 1, "[White \"Bad\"]\n\n1. e4 e5 2. Ke3 *\n".into())
            .await
            .unwrap_err();
        assert_eq!(error.message, "No game could be read from that PGN.");
        assert_eq!(games.game(&id, 1).await.unwrap(), before);
        assert_eq!(games.status().await.unwrap().databases[0].games, 3);
        assert_eq!(
            host.named("gamedb:progress").last().unwrap()["phase"],
            "failed"
        );
    }

    #[tokio::test]
    async fn a_replacement_that_cannot_remove_the_old_game_adds_nothing() {
        let (profile, files) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
        let (games, _host) = service(profile.path());
        let id = imported(&games, source(files.path(), "g.pgn", GAMES.as_bytes()))
            .await
            .database
            .id;
        let before = games.game(&id, 1).await.unwrap();
        rusqlite::Connection::open(games.inner.file(&id))
            .unwrap()
            .execute_batch(
                "CREATE TRIGGER held BEFORE DELETE ON games WHEN OLD.id = 1
                 BEGIN SELECT RAISE(ABORT, 'held'); END;",
            )
            .unwrap();
        let replacement = "[White \"New\"]\n\n1. d4 d5 *\n";
        games
            .replace_game(&id, 1, replacement.into())
            .await
            .unwrap_err();
        assert_eq!(games.game(&id, 1).await.unwrap(), before);
        assert_eq!(games.status().await.unwrap().databases[0].games, 3);

        rusqlite::Connection::open(games.inner.file(&id))
            .unwrap()
            .execute_batch("DROP TRIGGER held;")
            .unwrap();
        let saved = games
            .replace_game(&id, 1, replacement.into())
            .await
            .unwrap();
        assert_eq!(
            saved.database.games, 3,
            "the new game took the old one's place"
        );
        games.game(&id, 1).await.unwrap_err();
        assert!(games.game(&id, saved.game).await.is_ok());
    }

    #[tokio::test]
    async fn a_save_clears_the_games_of_an_import_that_never_finished() {
        let (profile, files) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
        let (games, _host) = service(profile.path());
        let id = imported(&games, source(files.path(), "g.pgn", GAMES.as_bytes()))
            .await
            .database
            .id;
        let file = games.inner.file(&id);
        rusqlite::Connection::open(&file)
            .unwrap()
            .execute_batch(
                "INSERT INTO imports (id, started_at) VALUES (50, 1);
                 CREATE TEMP TABLE left_behind AS SELECT * FROM games;
                 UPDATE left_behind SET id = id + 100, import_id = 50;
                 INSERT INTO games SELECT * FROM left_behind;",
            )
            .unwrap();

        let saved = games
            .add_games(
                super::edit::Into::Existing(id),
                "[White \"New\"]\n\n1. d4 d5 *\n".into(),
            )
            .await
            .unwrap();

        assert_eq!(saved.database.games, 4);
        let db = rusqlite::Connection::open(&file).unwrap();
        let ids: Vec<i64> = db
            .prepare("SELECT id FROM games ORDER BY id")
            .unwrap()
            .query_map([], |row| row.get(0))
            .unwrap()
            .collect::<rusqlite::Result<_>>()
            .unwrap();
        assert_eq!(ids, [1, 2, 3, saved.game as i64]);
        let unfinished: i64 = db
            .query_row(
                "SELECT count(*) FROM imports WHERE finished_at IS NULL",
                [],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(unfinished, 0);
    }

    #[tokio::test]
    async fn a_new_database_for_a_game_that_cannot_be_stored_is_not_left_behind() {
        let profile = tempfile::tempdir().unwrap();
        let (games, _host) = service(profile.path());
        let atomic = "[Variant \"Atomic\"]\n\n1. e4 e5 *\n";
        let error = games
            .add_games(super::edit::Into::New("Atomic".into()), atomic.into())
            .await
            .unwrap_err();
        assert_eq!(error.message, "No game could be read from that PGN.");
        assert!(games.status().await.unwrap().databases.is_empty());
    }
}
