use std::path::PathBuf;
use std::sync::Arc;
#[cfg(test)]
use std::sync::atomic::Ordering;

use tokio_util::sync::CancellationToken;

use super::{
    GameDbService, Importing, Reporter, Running, cancelled, failed, file_stem, import, new_id, own,
    progress, schema,
};
use crate::store::sql::Sql as _;
use crate::tasks::lock;
use kchess_contracts::check::PgnPacking;
use kchess_contracts::error::{CoreError, Result};
use kchess_contracts::types::{DatabaseSource, GameDbImported, GameDbPhase as Phase, GameDbStatus};

impl GameDbService {
    pub async fn status(&self) -> Result<GameDbStatus> {
        let busy = self.inner.running().is_some();
        self.inner.sweep();
        let mut databases = Vec::new();
        for id in self.inner.ids() {
            match self.inner.info(&id).await {
                Ok(Some(info)) => databases.push(info),
                Ok(None) => {}
                Err(error) => {
                    self.inner.logged("status", Err::<(), _>(error)).ok();
                }
            }
        }
        databases.sort_by_key(|database| database.name.to_lowercase());
        Ok(GameDbStatus { databases, busy })
    }

    pub(super) fn claim(&self, id: &str) -> Result<Importing<'_>> {
        let running = Arc::new(Running {
            cancel: CancellationToken::new(),
            database: id.to_string(),
        });
        let mut slot = lock(&self.inner.running);
        if slot.is_some() {
            return Err(CoreError::new(
                kchess_contracts::said::ANOTHER_IMPORT_IS_RUNNING_WAIT_FOR_IT,
            ));
        }
        *slot = Some(Arc::clone(&running));
        if let Some(build) = lock(&self.inner.own.build).as_ref() {
            build.cancel();
        }
        Ok(Importing {
            inner: &self.inner,
            running,
            end: None,
        })
    }

    async fn write_run<Fut>(
        &self,
        what: &str,
        id: &str,
        work: impl FnOnce(Arc<Running>) -> Fut,
    ) -> Result<GameDbImported>
    where
        Fut: Future<Output = Result<import::Count>>,
    {
        let result = async {
            let mut guard = self.claim(id)?;
            let running = Arc::clone(&guard.running);
            let count = match work(Arc::clone(&running)).await {
                Ok(count) => count,
                Err(error) => {
                    guard.end = Some(failed(&running, id, &error));
                    return Err(error);
                }
            };
            let database = self.inner.info(id).await?.ok_or_else(|| {
                CoreError::new(kchess_contracts::said::THE_DATABASE_COULD_NOT_BE_READ_AFTER)
            })?;
            guard.end = Some(progress(Phase::Done, id, count, None));
            drop(guard);
            Ok(GameDbImported {
                database,
                added: count.games,
                skipped: count.skipped,
            })
        }
        .await;
        self.inner.logged(what, result)
    }

    pub(super) async fn download_run<Fut>(
        &self,
        what: &str,
        id: &str,
        work: impl FnOnce(Arc<Running>) -> Fut,
    ) -> Result<GameDbImported>
    where
        Fut: Future<Output = Result<import::Count>>,
    {
        self.write_run(what, id, |running| async move {
            let cancel = running.cancel.clone();
            match work(running).await {
                Err(_) if cancel.is_cancelled() => Err(cancelled()),
                other => other,
            }
        })
        .await
    }

    pub async fn import(
        &self,
        path: String,
        packing: PgnPacking,
        into: Option<String>,
        name: Option<String>,
        source: DatabaseSource,
    ) -> Result<GameDbImported> {
        let path = PathBuf::from(path);
        let id = match &into {
            Some(id) => own::refuse(
                id,
                kchess_contracts::said::YOUR_GAMES_HOLDS_ONLY_YOUR_OWN_GAMES,
            )
            .and_then(|()| {
                if self.inner.file(id).is_file() {
                    Ok(id.clone())
                } else {
                    Err(CoreError::new(
                        kchess_contracts::said::THAT_DATABASE_IS_NOT_ON_THIS_COMPUTER,
                    ))
                }
            }),
            None => Ok(new_id(name.as_deref().unwrap_or(&file_stem(&path)))),
        };
        let id = self.inner.logged("import", id)?;
        let target_id = id.clone();
        self.write_run("import", &id, |running| async move {
            let id = target_id;
            std::fs::create_dir_all(&self.inner.dir).map_err(|e| {
                CoreError::caused_by(
                    kchess_contracts::said::COULD_NOT_CREATE_THE_DATABASES_FOLDER,
                    e,
                )
            })?;
            let target = match into {
                Some(_) => import::Target::Existing {
                    file: self.inner.file(&id),
                },
                None => self.inner.new_target(
                    &id,
                    name.unwrap_or_else(|| file_stem(&path)),
                    source,
                    None,
                ),
            };
            let mut reporter = Reporter::new(&self.inner.host, &id, &running.cancel);
            #[cfg(test)]
            {
                reporter.hold = self.inner.hold_imports.load(Ordering::SeqCst);
            }
            reporter.send(Phase::Reading, import::Count::default(), true);
            let profile = self.inner.profile.clone();
            self.inner
                .run_import(target, packing, reporter, move || {
                    import::Source::chosen(&path, &profile)
                })
                .await
        })
        .await
    }

    pub fn cancel(&self) {
        if let Some(running) = self.inner.running() {
            running.cancel.cancel();
        }
    }

    fn refuse_while_importing(&self, id: &str) -> Result<()> {
        match self.inner.running() {
            Some(running) if running.database == id => Err(CoreError::new(
                kchess_contracts::said::CANCEL_THE_IMPORT_INTO_THIS_DATABASE_FIRST,
            )),
            _ => Ok(()),
        }
    }

    pub async fn delete(&self, id: &str) -> Result<GameDbStatus> {
        own::refuse(
            id,
            kchess_contracts::said::YOUR_GAMES_FOLLOWS_THE_GAMES_YOU_SYNC,
        )?;
        self.refuse_while_importing(id)?;
        if !self.inner.file(id).is_file() {
            return Err(CoreError::new(
                kchess_contracts::said::THAT_DATABASE_IS_NOT_ON_THIS_COMPUTER,
            ));
        }
        self.inner.release(id).await;
        import::remove_files(&self.inner.file(id));
        self.inner.listed.forget();
        self.status().await
    }

    pub async fn rename(&self, id: &str, name: String) -> Result<GameDbStatus> {
        own::refuse(id, kchess_contracts::said::YOUR_GAMES_CANT_BE_RENAMED)?;
        self.refuse_while_importing(id)?;
        let file = self.inner.file(id);
        if !file.is_file() {
            return Err(CoreError::new(
                kchess_contracts::said::THAT_DATABASE_IS_NOT_ON_THIS_COMPUTER,
            ));
        }
        let taken = self.status().await?.databases.into_iter().any(|other| {
            other.id != id && other.name.trim().to_lowercase() == name.trim().to_lowercase()
        });
        if taken {
            return Err(CoreError::new(
                kchess_contracts::said::another_database_is_named(name.trim().to_string()),
            ));
        }
        let result = tokio::task::spawn_blocking(move || {
            let db = schema::open_write(&file)?;
            db.execute("UPDATE meta SET name = ?1 WHERE id = 1", [name])
                .sql()?;
            Ok(())
        })
        .await
        .map_err(|_| {
            CoreError::new(kchess_contracts::said::GAME_DATABASE_STOPPED_RETRY_THE_OPERATION)
        })
        .and_then(|result| result);
        self.inner.logged("rename", result)?;
        self.status().await
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::{GAMES, imported, service, source};
    use super::*;

    async fn listed(games: &GameDbService) -> Vec<(String, u64)> {
        let status = games.status().await.unwrap();
        status
            .databases
            .iter()
            .map(|database| (database.id.clone(), database.games))
            .collect()
    }

    #[tokio::test]
    async fn an_unreadable_database_does_not_hide_the_others() {
        let (profile, files) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
        let (games, host) = service(profile.path());
        let good = imported(&games, source(files.path(), "good.pgn", GAMES.as_bytes()))
            .await
            .database;
        let broken = profile.path().join("databases").join("broken-000000.kdb");
        std::fs::write(&broken, b"not a database at all").unwrap();

        assert_eq!(listed(&games).await, vec![(good.id.clone(), 3)]);
        assert!(
            host.logs().iter().any(|line| line.contains("status")),
            "{:?}",
            host.logs()
        );
        assert!(games.game("broken-000000", 1).await.is_err());
        assert!(broken.is_file());
    }

    #[tokio::test]
    async fn a_database_being_written_is_neither_renamed_nor_deleted() {
        let (profile, files) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
        let (games, host) = service(profile.path());
        let kept = imported(&games, source(files.path(), "kept.pgn", GAMES.as_bytes()))
            .await
            .database;
        let other = imported(&games, source(files.path(), "other.pgn", GAMES.as_bytes()))
            .await
            .database;
        games.hold_imports();
        let games = Arc::new(games);
        let reported = host.named("gamedb:progress").len();
        let path = source(files.path(), "more.pgn", GAMES.as_bytes());
        let adding = {
            let (games, id) = (Arc::clone(&games), kept.id.clone());
            tokio::spawn(async move {
                games
                    .import(
                        path,
                        PgnPacking::Plain,
                        Some(id),
                        None,
                        DatabaseSource::Imported,
                    )
                    .await
            })
        };
        while host.named("gamedb:progress").len() == reported {
            tokio::task::yield_now().await;
        }

        let first = "Cancel the import into this database first.";
        let renamed = games.rename(&kept.id, "Renamed".into()).await.unwrap_err();
        assert_eq!(renamed.message, first);
        assert_eq!(games.delete(&kept.id).await.unwrap_err().message, first);
        assert!(games.status().await.unwrap().busy);
        let path = source(files.path(), "another.pgn", GAMES.as_bytes());
        let another = games
            .import(
                path,
                PgnPacking::Plain,
                None,
                None,
                DatabaseSource::Imported,
            )
            .await
            .unwrap_err();
        assert_eq!(
            another.message,
            "Another import is running. Wait for it or cancel it first."
        );
        let left = games.delete(&other.id).await.unwrap();
        assert_eq!(left.databases.len(), 1);
        assert!(left.busy);

        games.cancel();
        assert!(adding.await.unwrap().is_err());
        assert_eq!(listed(&games).await, vec![(kept.id.clone(), 3)]);
        assert!(!games.status().await.unwrap().busy);
        let renamed = games.rename(&kept.id, "Renamed".into()).await.unwrap();
        assert_eq!(renamed.databases[0].name, "Renamed");
    }
}
