use std::path::PathBuf;
use std::sync::Arc;

use kchess_contracts::Variant;
use kchess_contracts::check::{
    AnalysisClient, Fen, GameIds, LichessEngineId, LichessEngineName, Moves, Position, Rating,
    ReviewKey, Username,
};
use kchess_contracts::core_api::{Assist, EngineApi};
use kchess_contracts::types::{
    AnalysisRequest, BestLine, BestMoveOptions, EngineInstalled, EngineLevel, EngineStatus,
    HumanChance, HumanModelStatus, JobKind, Keyed, LichessEngine, Reply, ReviewRequest,
    ReviewStatus, ReviewSummary, StoredReview,
};

use crate::core::{Core, LocationOverride, Mutation};
use crate::engine::analysis::Configured;
use crate::engine::status::{engine_identity, engine_status, variant_engine_status};
use kchess_contracts::error::{CoreError, Result};

impl Core {
    async fn configured_engine(&self, gate: Assist) -> Result<String> {
        Ok(self.configured_engines(gate).await?.first)
    }

    async fn configured_engines(&self, gate: Assist) -> Result<Configured> {
        let settings = self.get_settings().await?;
        self.assistance_allowed(gate)?;
        let core = settings.into_inner().core;
        Ok(Configured {
            first: core.engine_path,
            second: core.second_engine_path,
        })
    }
}

impl EngineApi for Core {
    async fn engine_status(&self, variant: Option<Variant>) -> Result<EngineStatus> {
        let host = self.host.as_ref();
        let mut status = if variant.and_then(Variant::fairy_name).is_some() {
            variant_engine_status(host, &self.ctx.locations).await
        } else {
            let configured = self.get_settings().await?.into_inner().core.engine_path;
            engine_status(host, &self.ctx.locations, &configured).await
        };
        if status.ready {
            status.identity = Some(engine_identity(&status).await?);
        }
        Ok(status)
    }

    async fn install_engine(&self) -> Result<EngineInstalled> {
        let id = self.next_request();
        let installed = self
            .managed_request(id, Mutation::Install, &LocationOverride::default())
            .await?;
        serde_json::from_value(installed).map_err(|cause| {
            CoreError::caused_by(
                kchess_contracts::said::COULD_NOT_READ_THE_INSTALLED_ENGINE,
                cause,
            )
        })
    }

    async fn delete_engine(&self) -> Result<()> {
        let id = self.next_request();
        self.managed_request(id, Mutation::Delete, &LocationOverride::default())
            .await
            .map(drop)
    }

    async fn stop_engine(&self) -> Result<()> {
        self.search
            .stop_connection(crate::connection::current_or_app());
        Ok(())
    }

    async fn best_move(
        &self,
        moves: Moves,
        level: EngineLevel,
        options: Option<BestMoveOptions>,
    ) -> Result<String> {
        let configured = self.configured_engine(Assist::Engine);
        self.search
            .best_move_with_settings(
                moves.into_vec(),
                level,
                options.unwrap_or_default(),
                configured,
            )
            .await
    }

    async fn best_line(&self, moves: Moves, options: Option<BestMoveOptions>) -> Result<BestLine> {
        let configured = self.configured_engine(Assist::Engine);
        let found = self
            .search
            .best_line_with_settings(moves.into_vec(), options.unwrap_or_default(), configured)
            .await?;
        Ok(BestLine {
            uci: found.uci,
            score: found.score,
        })
    }

    async fn human_move(
        &self,
        moves: Moves,
        rating: Rating,
        options: Option<BestMoveOptions>,
    ) -> Result<String> {
        let configured = self.configured_engine(Assist::Engine);
        let rating = u32::try_from(rating.get())
            .map_err(|_| CoreError::new(kchess_contracts::said::INVALID_RATING))?;
        self.search
            .human_move_with_settings(
                moves.into_vec(),
                rating,
                options.unwrap_or_default(),
                configured,
            )
            .await
    }

    async fn human_model_status(&self) -> Result<HumanModelStatus> {
        Ok(self.human_model.status().await)
    }

    async fn human_model_install(&self) -> Result<HumanModelStatus> {
        let run = crate::background::Run {
            kind: JobKind::HumanModelDownload,
            stop: || self.human_model.cancel(),
            stopped: |status: &HumanModelStatus| !status.installed,
        };
        self.run_job(run, || self.human_model.install()).await
    }

    async fn human_model_cancel(&self) -> Result<()> {
        self.jobs.cancel_kind(JobKind::HumanModelDownload);
        self.human_model.cancel();
        Ok(())
    }

    async fn human_model_delete(&self) -> Result<HumanModelStatus> {
        self.human_model.delete().await
    }

    async fn human_chances(
        &self,
        fen: Position,
        rating: Rating,
    ) -> Result<Option<Vec<HumanChance>>> {
        self.assistance_allowed(Assist::Analysis)?;
        let Some(pos) = kchess_domain::games::human_model::position(Some(fen.as_str()), &[]) else {
            return Ok(None);
        };
        let rating = u32::try_from(rating.get())
            .map_err(|_| CoreError::new(kchess_contracts::said::INVALID_RATING))?;
        Ok(self.human_model.chances(pos, rating).await)
    }

    async fn start_analysis(&self, request: AnalysisRequest) -> Result<u64> {
        let remote = match &request.lichess_engine {
            Some(choice) => {
                self.assistance_allowed(Assist::Analysis)?;
                Some(self.remote_engine(&choice.account, &choice.id).await?)
            }
            None => None,
        };
        let configured = self.configured_engines(Assist::Analysis);
        let online = self.services.online().clone();
        let connection = crate::connection::current_or_app();
        self.analysis
            .start_analysis_with_settings(
                request,
                configured,
                Arc::new(move |update| online.publish_analysis(connection, update)),
                remote,
            )
            .await
    }

    async fn stop_analysis(
        &self,
        kill: Option<bool>,
        client: Option<AnalysisClient>,
    ) -> Result<()> {
        self.analysis
            .stop_mine(kill == Some(true), client.map(|client| client.get()));
        Ok(())
    }

    async fn review_get(
        &self,
        fen: Fen,
        moves: Moves,
        variant: Option<Variant>,
    ) -> Result<Option<StoredReview>> {
        let variant = variant.filter(|variant| !variant.standard_rules());
        self.reviews.get_review(&fen, &moves, variant).await
    }

    async fn review_request(&self, request: ReviewRequest) -> Result<Option<StoredReview>> {
        self.reviews.request_review(request).await
    }

    async fn review_cancel(&self, key: ReviewKey) -> Result<()> {
        self.reviews.cancel_review(&key);
        Ok(())
    }

    async fn review_status(&self) -> Result<ReviewStatus> {
        Ok(self.reviews.review_status())
    }

    async fn review_summaries(&self, ids: GameIds) -> Result<Keyed<ReviewSummary>> {
        self.database
            .read_async(move |ctx| {
                crate::store::reviews::review_summaries(ctx.host, ctx.db, ids.as_slice())
            })
            .await
    }

    async fn trust_engine_path(&self, path: String) -> Result<()> {
        self.search.trust_engine_path(&PathBuf::from(path));
        Ok(())
    }

    async fn lichess_engines(&self, account: Username) -> Result<Reply<Vec<LichessEngine>>> {
        self.list_lichess_engines(account.as_str()).await
    }

    async fn lichess_engine(
        &self,
        account: Username,
        id: LichessEngineId,
    ) -> Result<Reply<LichessEngine>> {
        self.get_lichess_engine(account.as_str(), id.as_str()).await
    }

    async fn register_lichess_engine(&self, account: Username) -> Result<Reply<LichessEngine>> {
        self.register_this_engine(account.as_str()).await
    }

    async fn rename_lichess_engine(
        &self,
        account: Username,
        id: LichessEngineId,
        name: LichessEngineName,
    ) -> Result<Reply<LichessEngine>> {
        self.rename_engine(account.as_str(), id.as_str(), name.as_str())
            .await
    }

    async fn delete_lichess_engine(
        &self,
        account: Username,
        id: LichessEngineId,
    ) -> Result<Reply<bool>> {
        self.unregister_engine(account.as_str(), id.as_str()).await
    }

    async fn lichess_engine_serving(&self) -> Result<bool> {
        Ok(self.provider.serving())
    }

    async fn serve_lichess_engines(&self, on: bool) -> Result<bool> {
        self.set_serving(on).await
    }
}
