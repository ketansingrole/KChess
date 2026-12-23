use std::future::Future;

use kchess_contracts::check::{
    DatabaseId, DatabaseName, Fen, GameDbGameId, GameDbGameIds, LibraryId, LichessId, LichessMonth,
    MasterMonths, Moves, PgnFilePath, PgnSavePath, PgnText, PlayerName, PlayerNames, StudyName,
    TournamentId,
};
use kchess_contracts::core_api::GameDbApi;
use kchess_contracts::error::{CoreError, Result};
use kchess_contracts::types::{
    BroadcastScope, DatabaseSource, GameDbImported, GameDbMerged, GameDbNameGroup, GameDbNovelty,
    GameDbOpeningReport, GameDbPage, GameDbPlayerReport, GameDbQuery, GameDbSaved, GameDbStatus,
    GameSite, InsightsFilters, InsightsReport, JobKind, LichessArchive, LichessGames, PlayerGames,
    TournamentSystem,
};

use crate::core::Core;
use crate::gamedb::edit::{self, Selection};
use crate::gamedb::novelty;
use crate::gamedb::player;

fn selection(games: Option<GameDbGameIds>, search: Option<GameDbQuery>) -> Result<Selection> {
    match (games, search) {
        (Some(games), None) => Ok(Selection::Games(games.into_inner())),
        (None, Some(search)) => Ok(Selection::Search(Box::new(search.into_inner()))),
        _ => Err(CoreError::new(
            kchess_contracts::said::CHOOSE_THE_GAMES_OR_A_SEARCH,
        )),
    }
}

impl Core {
    async fn importing<W>(&self, kind: JobKind, work: impl FnOnce() -> W) -> Result<GameDbImported>
    where
        W: Future<Output = Result<GameDbImported>>,
    {
        let run = crate::background::Run {
            kind,
            stop: || self.gamedb.cancel(),
            stopped: |_: &GameDbImported| false,
        };
        self.run_job(run, work).await
    }
}

impl GameDbApi for Core {
    async fn game_db_status(&self) -> Result<GameDbStatus> {
        self.gamedb.status().await
    }

    async fn game_db_import(
        &self,
        path: PgnFilePath,
        into: Option<DatabaseId>,
        name: Option<DatabaseName>,
    ) -> Result<GameDbImported> {
        let packing = path.packing();
        self.importing(JobKind::GameImport, || {
            self.gamedb.import(
                path.into_string(),
                packing,
                into.map(|id| id.into_string()),
                name.map(|name| name.into_string()),
                DatabaseSource::Imported,
            )
        })
        .await
    }

    async fn game_db_cancel(&self) -> Result<()> {
        self.jobs.cancel_kind(JobKind::GameImport);
        self.jobs.cancel_kind(JobKind::GameDownload);
        self.gamedb.cancel();
        Ok(())
    }

    async fn game_db_delete(&self, database: DatabaseId) -> Result<GameDbStatus> {
        self.gamedb.delete(database.as_str()).await
    }

    async fn game_db_rename(
        &self,
        database: DatabaseId,
        name: DatabaseName,
    ) -> Result<GameDbStatus> {
        self.gamedb
            .rename(database.as_str(), name.into_string())
            .await
    }

    async fn game_db_games(&self, query: GameDbQuery) -> Result<GameDbPage> {
        self.gamedb.games(query.into_inner()).await
    }

    async fn game_db_game(&self, database: DatabaseId, game: GameDbGameId) -> Result<String> {
        self.gamedb.game(database.as_str(), game.get()).await
    }

    async fn game_db_add_games(
        &self,
        pgn: PgnText,
        into: Option<DatabaseId>,
        name: Option<DatabaseName>,
    ) -> Result<GameDbSaved> {
        let into = match (into, name) {
            (Some(into), None) => edit::Into::Existing(into.into_string()),
            (None, Some(name)) => edit::Into::New(name.into_string()),
            _ => {
                return Err(CoreError::new(
                    kchess_contracts::said::CHOOSE_A_DATABASE_OR_NAME_A_NEW,
                ));
            }
        };
        self.gamedb.add_games(into, pgn.into_string()).await
    }

    async fn game_db_replace_game(
        &self,
        database: DatabaseId,
        game: GameDbGameId,
        pgn: PgnText,
    ) -> Result<GameDbSaved> {
        self.gamedb
            .replace_game(database.as_str(), game.get(), pgn.into_string())
            .await
    }

    async fn game_db_delete_games(
        &self,
        database: DatabaseId,
        games: Option<GameDbGameIds>,
        search: Option<GameDbQuery>,
    ) -> Result<u64> {
        let selection = selection(games, search)?;
        self.gamedb.delete_games(database.as_str(), selection).await
    }

    async fn game_db_restore_deleted(&self, database: DatabaseId) -> Result<GameDbImported> {
        self.importing(JobKind::GameImport, || async move {
            self.gamedb.restore_deleted(database.as_str()).await
        })
        .await
    }

    async fn game_db_opening_report(&self, fen: Fen) -> Result<GameDbOpeningReport> {
        self.gamedb.opening_report(fen.into_string()).await
    }

    async fn game_db_opening_trends(
        &self,
        fen: Fen,
    ) -> Result<kchess_contracts::types::GameDbOpeningTrends> {
        self.gamedb.opening_trends(fen.into_string()).await
    }

    async fn game_db_similar(
        &self,
        fen: Fen,
    ) -> Result<Vec<kchess_contracts::types::GameDbSimilarGame>> {
        self.gamedb.similar(fen.into_string()).await
    }

    async fn game_db_style(
        &self,
        database: DatabaseId,
        name: PlayerName,
    ) -> Result<kchess_contracts::types::GameDbStyle> {
        self.gamedb
            .style(database.into_string(), name.into_string())
            .await
    }

    async fn game_db_event(
        &self,
        database: DatabaseId,
        game: GameDbGameId,
    ) -> Result<kchess_contracts::types::GameDbEventReport> {
        self.gamedb
            .event_report(database.as_str(), game.get())
            .await
    }

    async fn game_db_player(
        &self,
        database: DatabaseId,
        name: PlayerName,
    ) -> Result<GameDbPlayerReport> {
        self.gamedb
            .player_report(database.as_str(), name.into_string())
            .await
    }

    async fn game_db_insights(
        &self,
        database: DatabaseId,
        filters: InsightsFilters,
    ) -> Result<InsightsReport> {
        self.gamedb
            .insights(database.into_string(), filters, self.tablebases.clone())
            .await
    }

    async fn game_db_duplicates(&self, database: DatabaseId) -> Result<u64> {
        self.gamedb.duplicates(database.as_str()).await
    }

    async fn game_db_remove_duplicates(&self, database: DatabaseId) -> Result<u64> {
        self.gamedb
            .delete_games(database.as_str(), edit::Selection::Duplicates)
            .await
    }

    async fn game_db_name_groups(&self, database: DatabaseId) -> Result<Vec<GameDbNameGroup>> {
        self.gamedb.name_groups(database.as_str()).await
    }

    async fn game_db_merge_names(
        &self,
        database: DatabaseId,
        into: PlayerName,
        names: PlayerNames,
    ) -> Result<u64> {
        self.gamedb
            .merge_names(database.as_str(), into.into_string(), names.into_vec())
            .await
    }

    async fn game_db_copy_games(
        &self,
        database: DatabaseId,
        games: Option<GameDbGameIds>,
        search: Option<GameDbQuery>,
        into: Option<DatabaseId>,
        name: Option<DatabaseName>,
    ) -> Result<GameDbImported> {
        self.importing(JobKind::GameImport, || async move {
            let selection = selection(games, search)?;
            self.gamedb
                .copy_games(
                    database.as_str(),
                    selection,
                    into.map(|id| id.into_string()),
                    name.map(|name| name.into_string()),
                )
                .await
        })
        .await
    }

    async fn game_db_export(
        &self,
        database: DatabaseId,
        path: PgnSavePath,
        games: Option<GameDbGameIds>,
        search: Option<GameDbQuery>,
    ) -> Result<u64> {
        let selection = selection(games, search)?;
        self.gamedb
            .export(database.as_str(), selection, path.into_string())
            .await
    }

    async fn game_db_merge_games(
        &self,
        database: DatabaseId,
        games: Option<GameDbGameIds>,
        search: Option<GameDbQuery>,
        study: Option<LibraryId>,
        name: Option<StudyName>,
    ) -> Result<GameDbMerged> {
        let selection = selection(games, search)?;
        let into = study.map(|study| study.into_string());
        if into.is_none() && name.is_none() {
            return Err(CoreError::new(
                kchess_contracts::said::CHOOSE_A_STUDY_OR_NAME_A_NEW,
            ));
        }
        let (merged, database_name) = self
            .gamedb
            .merge_games(database.as_str(), selection)
            .await?;
        let pgn = merged.tree.to_pgn();
        if !kchess_domain::tree::valid_pgn(&pgn) {
            return Err(CoreError::new(
                kchess_contracts::said::THESE_GAMES_ARE_TOO_MANY_FOR_ONE,
            ));
        }
        let name = name.map_or(database_name, |name| name.into_string());
        let now = crate::time::now_ms() as f64;
        let (saved, study, chapter) = self
            .database
            .write_async(move |ctx| {
                crate::store::studies::save_chapter(ctx.db, into.as_deref(), &name, &pgn, now)
            })
            .await?;
        Ok(GameDbMerged {
            study,
            chapter,
            merged: merged.merged as u64,
            left_out: merged.elsewhere as u64,
            no_room: merged.no_room as u64,
            saved,
        })
    }

    async fn game_db_repertoire(
        &self,
        steps: kchess_contracts::check::RepertoireSteps,
    ) -> Result<Vec<kchess_contracts::types::GameDbRepertoireCheck>> {
        self.gamedb.repertoire(steps.into_inner()).await
    }

    async fn game_db_repertoire_games(
        &self,
        steps: kchess_contracts::check::RepertoireSteps,
        color: kchess_contracts::check::Side,
    ) -> Result<kchess_contracts::types::GameDbRepertoireGames> {
        let names = self
            .database
            .read_async(|ctx| crate::store::own_games::your_names(ctx.db))
            .await?;
        self.gamedb
            .repertoire_games(steps.into_inner(), color.0, names)
            .await
    }

    async fn game_db_repertoire_player(
        &self,
        steps: kchess_contracts::check::RepertoireSteps,
        color: kchess_contracts::check::Side,
        database: DatabaseId,
    ) -> Result<kchess_contracts::types::GameDbRepertoireGames> {
        self.gamedb
            .repertoire_player(steps.into_inner(), color.0, database.into_string())
            .await
    }

    async fn game_db_your_endgames(&self) -> Result<kchess_contracts::types::YourEndgames> {
        let names = self
            .database
            .read_async(|ctx| crate::store::own_games::your_names(ctx.db))
            .await?;
        self.gamedb
            .your_endgames(names, self.tablebases.clone())
            .await
    }

    async fn game_db_repertoire_build(
        &self,
        color: kchess_contracts::check::Side,
        database: DatabaseId,
    ) -> Result<kchess_contracts::types::GameDbRepertoireBuilt> {
        let names = self
            .database
            .read_async(|ctx| crate::store::own_games::your_names(ctx.db))
            .await?;
        self.gamedb
            .repertoire_build(color.0, database.into_string(), names)
            .await
    }

    async fn game_db_novelty(
        &self,
        fen: Fen,
        moves: Moves,
        white: Option<PlayerName>,
        black: Option<PlayerName>,
        database: Option<DatabaseId>,
        game: Option<GameDbGameId>,
    ) -> Result<GameDbNovelty> {
        let line = novelty::Line {
            fen: fen.into_string(),
            moves: moves.into_vec(),
            white: white.map(|name| name.into_string()),
            black: black.map(|name| name.into_string()),
            from: database
                .zip(game)
                .map(|(database, game)| (database.into_string(), game.get())),
        };
        self.gamedb.novelty(line).await
    }

    async fn game_db_master_install(&self, months: Option<MasterMonths>) -> Result<GameDbImported> {
        self.importing(JobKind::GameDownload, || async move {
            self.gamedb
                .master_install(
                    &self.downloads.broadcast_games,
                    months.map(|months| months.get()),
                    &*self.usage,
                )
                .await
        })
        .await
    }

    async fn game_db_tcec_install(&self) -> Result<GameDbImported> {
        self.importing(JobKind::GameDownload, || async move {
            let downloads = &self.downloads;
            self.gamedb
                .tcec_install(&downloads.tcec_latest, &downloads.tcec_files, &*self.usage)
                .await
        })
        .await
    }

    async fn game_db_lichess_months(&self) -> Result<LichessArchive> {
        self.gamedb
            .lichess_months(&self.downloads.lichess_games, &*self.usage)
            .await
    }

    async fn game_db_lichess_size(&self, month: LichessMonth) -> Result<Option<u64>> {
        self.gamedb
            .lichess_size(&self.downloads.lichess_games, month.as_str(), &*self.usage)
            .await
    }

    async fn game_db_lichess_install(&self, request: LichessGames) -> Result<GameDbImported> {
        self.importing(JobKind::GameDownload, || async move {
            self.gamedb
                .lichess_install(&self.downloads.lichess_games, request, &*self.usage)
                .await
        })
        .await
    }

    async fn game_db_broadcast_install(
        &self,
        scope: BroadcastScope,
        id: LichessId,
        into: Option<DatabaseId>,
        name: Option<DatabaseName>,
    ) -> Result<GameDbImported> {
        self.importing(JobKind::GameDownload, || async move {
            let lichess = self.services.lichess();
            let label = format!("lichess:broadcast:{}:{}", scope.as_str(), id.as_str());
            self.gamedb
                .tournament_install(
                    &label,
                    into.map(|id| id.into_string()),
                    name.map(|name| name.into_string()),
                    |mut sink| async move {
                        let cancel = sink.cancel();
                        crate::lichess::watch::broadcast_games(
                            lichess,
                            scope,
                            id.as_str(),
                            &cancel,
                            &mut |text| sink.pgn(text),
                        )
                        .await?;
                        Ok(sink)
                    },
                )
                .await
        })
        .await
    }

    async fn game_db_tournament_install(
        &self,
        system: TournamentSystem,
        id: TournamentId,
        into: Option<DatabaseId>,
        name: Option<DatabaseName>,
    ) -> Result<GameDbImported> {
        self.importing(JobKind::GameDownload, || async move {
            let lichess = self.services.lichess();
            let label = format!("lichess:{}:{}", system.as_str(), id.as_str());
            self.gamedb
                .tournament_install(
                    &label,
                    into.map(|id| id.into_string()),
                    name.map(|name| name.into_string()),
                    |mut sink| async move {
                        let cancel = sink.cancel();
                        crate::lichess::tournaments::tournament_games(
                            lichess,
                            system,
                            id.as_str(),
                            &cancel,
                            &mut |text| sink.pgn(text),
                        )
                        .await?;
                        Ok(sink)
                    },
                )
                .await
        })
        .await
    }

    async fn game_db_player_install(&self, request: PlayerGames) -> Result<GameDbImported> {
        self.importing(JobKind::GameDownload, || async move {
            let now = crate::time::now_ms();
            let username = request.username.clone();
            match request.site {
                GameSite::Lichess => {
                    let query = player::lichess_query(&request, now);
                    let lichess = self.services.lichess();
                    self.gamedb
                        .player_install(request, |mut sink| async move {
                            let cancel = sink.cancel();
                            lichess
                                .export_pgn(&username, &query, &cancel, &mut |text| sink.pgn(text))
                                .await?;
                            Ok(sink)
                        })
                        .await
                }
                GameSite::Chesscom => {
                    let from = player::chesscom_from(&request, now);
                    let wanted = request.clone();
                    self.gamedb
                        .player_install(request, |mut sink| async move {
                            let cancel = sink.cancel();
                            let mut on_game = |game: &kchess_domain::chesscom::ArchivedGame| {
                                if !player::chesscom_keeps(&wanted, game) {
                                    return Ok(());
                                }
                                sink.game(&game.pgn)
                            };
                            self.chesscom
                                .player_games(&username, from.as_deref(), &cancel, &mut on_game)
                                .await?;
                            Ok(sink)
                        })
                        .await
                }
            }
        })
        .await
    }
}
