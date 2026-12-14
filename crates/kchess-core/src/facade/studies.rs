use kchess_contracts::check::{
    Bounded, ChapterName, Fen, GameId, LichessId, Moves, PgnText, Position, StudyId, Username,
};
use kchess_contracts::core_api::{Assist, StudiesApi};
use kchess_contracts::events::CoreEvent;
use kchess_contracts::types::{
    ChapterInput, CloudEval, Job, JobId, JobKind, LichessStudy, LichessStudyCopy,
    LichessStudyDownload, LookupOptions, OpeningDescription, PopularityMonth, PositionLookup,
    PositionLookupKind, Reply, Revised, StudyExport, StudySyncRequest, TablebaseStatus,
};

use crate::core::Core;
use crate::lichess::{lookups, studies};
use kchess_contracts::error::{CoreError, Result};
use kchess_domain::variant::Variant;

impl StudiesApi for Core {
    async fn position_lookup(
        &self,
        kind: PositionLookupKind,
        fen: Fen,
        options: Option<LookupOptions>,
    ) -> Result<PositionLookup> {
        if kind == PositionLookupKind::Database {
            return self
                .gamedb
                .lookup(fen.into_string(), options.unwrap_or_default().into_inner())
                .await;
        }
        let variant = options
            .as_ref()
            .and_then(|options| options.variant)
            .unwrap_or_default();
        if kind == PositionLookupKind::Tablebase
            && matches!(variant, Variant::Standard | Variant::Chess960)
            && let Some(found) = self
                .tablebases
                .lookup(fen.as_str(), crate::time::now_ms())
                .await
        {
            return Ok(found);
        }
        let lookups = self.services.lookups();
        lookups.lookup(kind, fen.as_str(), options.as_deref()).await
    }

    async fn tablebase_status(&self) -> Result<TablebaseStatus> {
        Ok(self.tablebases.status().await)
    }

    async fn tablebase_install(&self) -> Result<TablebaseStatus> {
        let host = std::sync::Arc::clone(&self.host);
        let run = crate::background::Run {
            kind: JobKind::TablebaseDownload,
            stop: || self.tablebases.cancel(),
            stopped: |status: &TablebaseStatus| !status.installed,
        };
        self.run_job(run, |reporter| {
            self.tablebases.install(move |progress| {
                reporter.progress(progress.received, Some(progress.total));
                host.emit(CoreEvent::TablebaseProgress(progress));
            })
        })
        .await
    }

    async fn tablebase_cancel(&self) -> Result<()> {
        self.jobs.cancel_kind(JobKind::TablebaseDownload);
        self.tablebases.cancel();
        Ok(())
    }

    async fn watch_jobs(&self) -> Result<Revised<Vec<Job>>> {
        Ok(self.jobs.snapshot())
    }

    async fn cancel_job(&self, id: JobId) -> Result<bool> {
        Ok(self.jobs.cancel(id))
    }

    async fn tablebase_delete(&self) -> Result<TablebaseStatus> {
        self.tablebases.delete().await
    }

    async fn lichess_studies(&self, account: Username) -> Result<Reply<Vec<LichessStudy>>> {
        studies::lichess_studies(self.services.lichess(), account.as_str()).await
    }

    async fn lichess_study_chapters(
        &self,
        account: Username,
        id: LichessId,
    ) -> Result<Reply<LichessStudyDownload>> {
        studies::lichess_study_chapters(self.services.lichess(), account.as_str(), id.as_str())
            .await
    }

    async fn lichess_studies_export(
        &self,
        account: Username,
    ) -> Result<Reply<Vec<LichessStudyCopy>>> {
        studies::export_all_studies(self.services.lichess(), account.as_str(), account.as_str())
            .await
    }

    async fn lichess_study_modified(
        &self,
        account: Username,
        id: LichessId,
    ) -> Result<Reply<Option<f64>>> {
        studies::study_modified(self.services.lichess(), account.as_str(), id.as_str()).await
    }

    async fn lichess_study_chapter(&self, id: LichessId, chapter: StudyId) -> Result<ChapterInput> {
        studies::public_study_chapter(self.services.lichess(), id.as_str(), chapter.as_str()).await
    }

    async fn sync_lichess_study(
        &self,
        request: StudySyncRequest,
    ) -> Result<Reply<Vec<ChapterInput>>> {
        studies::sync_lichess_study(self.services.lichess(), &request).await
    }

    async fn export_to_lichess_study(
        &self,
        account: Username,
        study_id: StudyId,
        name: ChapterName,
        pgn: PgnText,
    ) -> Result<Reply<StudyExport>> {
        let exported = studies::export_to_lichess_study(
            self.services.lichess(),
            account.as_str(),
            study_id.as_str(),
            name.as_str(),
            pgn.as_str(),
        )
        .await?;
        Ok(exported.map(|id| StudyExport { id }))
    }

    async fn export_game(&self, id: GameId) -> Result<String> {
        self.services.lichess().export_game(id.as_str()).await
    }

    async fn masters_game(&self, id: GameId) -> Result<String> {
        self.services.lookups().masters_game(id.as_str()).await
    }

    async fn opening_description(&self, moves: Moves) -> Result<Option<OpeningDescription>> {
        self.services
            .lookups()
            .opening_description(moves.as_slice())
            .await
    }

    async fn opening_popularity(&self, moves: Moves) -> Result<Vec<PopularityMonth>> {
        self.services
            .lookups()
            .opening_popularity(moves.as_slice())
            .await
    }

    async fn cloud_eval(&self, fen: Position, lines: Bounded<1, 5>) -> Result<Option<CloudEval>> {
        if !self.get_settings().await?.core.cloud_eval {
            return Err(CoreError::new(
                kchess_contracts::said::CLOUD_EVALUATION_IS_OFF_TURN_IT_ON,
            ));
        }
        self.assistance_allowed(Assist::Analysis)?;
        let lichess = self.services.lichess();
        lookups::cloud_eval(
            lichess,
            self.services.cloud(),
            fen.as_str(),
            lines.get() as usize,
        )
        .await
    }
}
