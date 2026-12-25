use std::fs::File;
use std::future::Future;

use super::master::Partial;
use super::player::Sink;
use super::{GameDbService, Reporter, import, new_id};
use kchess_contracts::check::PgnPacking;
use kchess_contracts::error::{CoreError, Result};
use kchess_contracts::types::{DatabaseSource, GameDbImported, GameDbPhase as Phase};

impl GameDbService {
    pub async fn tournament_install<F, Fut>(
        &self,
        label: &str,
        into: Option<String>,
        name: Option<String>,
        fetch: F,
    ) -> Result<GameDbImported>
    where
        F: FnOnce(Sink) -> Fut,
        Fut: Future<Output = Result<Sink>>,
    {
        let id = match (&into, &name) {
            (Some(id), None) => self.inner.accepts_games(id).map(|_| id.clone()),
            (None, Some(name)) => Ok(new_id(name)),
            _ => Err(CoreError::new(
                kchess_contracts::said::CHOOSE_A_DATABASE_OR_NAME_A_NEW,
            )),
        };
        let id = self.inner.logged("tournament download", id)?;
        let target_id = id.clone();
        self.download_run("tournament download", &id, |running| async move {
            let id = target_id;
            let inner = &self.inner;
            inner.make_dir()?;
            let partial = Partial(inner.dir.join(format!("{id}.pgn.partial")));
            let file = File::create(&partial.0).map_err(Sink::saved)?;
            let mut reporter = Reporter::new(&inner.host, &id, &running.cancel);
            reporter.send(Phase::Downloading, import::Count::default(), true);
            let fetched = fetch(Sink::new(file, reporter)).await;
            if running.cancel.is_cancelled() {
                return Err(super::cancelled());
            }
            let (games, mut reporter) = fetched?.finish()?;
            if games == 0 {
                return Err(CoreError::new(
                    kchess_contracts::said::THIS_TOURNAMENT_HAS_NO_GAMES_YET,
                ));
            }
            let target = match (into, name) {
                (Some(_), _) => import::Target::Existing {
                    file: inner.file(&id),
                },
                (None, name) => inner.new_target(
                    &id,
                    name.unwrap_or_default(),
                    DatabaseSource::Imported,
                    None,
                ),
            };
            reporter.send(Phase::Reading, import::Count::default(), true);
            let (path, label) = (partial.0.clone(), label.to_string());
            let count = inner
                .run_import(target, PgnPacking::Plain, reporter, move || {
                    import::Source::downloaded(&path, &label)
                })
                .await?;
            drop(partial);
            inner.listed.forget();
            Ok(count)
        })
        .await
    }
}
