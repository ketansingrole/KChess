use kchess_contracts::check::{
    ArchivedGame, LibraryId, MissCounts, NotificationId, Position, RepertoireKey, RepertoireLine,
    ReviewKey, SessionBase, Side,
};
use kchess_contracts::core_api::LibraryApi;
use kchess_contracts::done_or_reconnect;
use kchess_contracts::types::{
    ClearedMisses, Drill, InsightsQuery, JoinedTournament, Library, MissedTactic, MistakeGame,
    MistakesAdded, NotificationEntry, NotificationInput, PlayedGame, RepertoireMisses,
    RepertoireSchedule, Reply, SessionDocument, SessionKind, Study, StudyCloud, StudyCommand,
    StudyCommandFields, StudyCommandResult, ViewPreference, ViewPreferences,
};

use crate::core::Core;
use crate::store::{library, library_import, notifications, studies, view_preferences};
use crate::time::now_ms;
use kchess_contracts::error::{CoreError, Result};

fn stored_study(db: &rusqlite::Connection, id: &str) -> Result<Option<Study>> {
    Ok(
        library_import::read_study_rows(db, library_import::StudyBodies::Only(Some(id)))?
            .into_iter()
            .filter_map(studies::Stored::into_study)
            .find(|study| study.id == id),
    )
}

fn on_lichess(study: &Study, index: usize) -> Result<(StudyCloud, String, String)> {
    let stale =
        || CoreError::new(kchess_contracts::said::DOWNLOAD_THE_STUDY_AGAIN_BEFORE_DELETING_ITS);
    let cloud = study
        .cloud
        .clone()
        .filter(|cloud| !cloud.structure_changed)
        .ok_or_else(stale)?;
    let (remote_chapter, baseline) = crate::lichess::studies::baseline_chapter(
        &cloud.downloaded_pgn,
        &cloud.id,
        index,
        study.chapters.len(),
    )
    .ok_or_else(stale)?;
    Ok((cloud, remote_chapter, baseline))
}

impl LibraryApi for Core {
    async fn library(&self) -> Result<Library> {
        let now = now_ms() as f64;
        self.database
            .read_async(move |ctx| library_import::cached_library(ctx, now))
            .await
    }

    async fn study_command(
        &self,
        command: StudyCommand,
        incremental: Option<bool>,
        based_on: Option<kchess_contracts::check::ChapterPgn>,
    ) -> Result<StudyCommandResult> {
        let (incremental, now) = (incremental == Some(true), now_ms() as f64);
        self.database
            .write_async(move |ctx| {
                let based_on = based_on.as_ref().map(|pgn| pgn.as_str());
                library::run_study_command(ctx.db, command.into_inner(), now, incremental, based_on)
            })
            .await
    }

    async fn delete_cloud_chapter(
        &self,
        id: LibraryId,
        chapter: LibraryId,
    ) -> Result<Reply<StudyCommandResult>> {
        let wanted = id.as_str().to_owned();
        let study = self
            .database
            .write_async(move |ctx| {
                library_import::migrate_studies(ctx.db)?;
                stored_study(ctx.db, &wanted)
            })
            .await?
            .ok_or_else(|| CoreError::new(kchess_contracts::said::THAT_STUDY_NO_LONGER_EXISTS))?;
        let index = study
            .chapters
            .iter()
            .position(|entry| entry.id == chapter.as_str())
            .ok_or_else(|| CoreError::new(kchess_contracts::said::THAT_CHAPTER_NO_LONGER_EXISTS))?;
        if study.chapters.len() == 1 {
            return Err(CoreError::new(
                kchess_contracts::said::A_STUDY_MUST_KEEP_AT_LEAST_ONE,
            ));
        }
        let (cloud, remote_chapter, baseline) = on_lichess(&study, index)?;
        let deleted = crate::lichess::studies::delete_chapter(
            self.services.lichess(),
            &cloud.account,
            &cloud.id,
            &remote_chapter,
        )
        .await?;
        done_or_reconnect!(deleted);
        let remaining: Vec<String> = study
            .chapters
            .iter()
            .filter(|entry| entry.id != chapter.as_str())
            .map(|entry| entry.id.clone())
            .collect();
        let asked: Vec<String> = study
            .chapters
            .iter()
            .map(|entry| entry.id.clone())
            .collect();
        let asked_baseline = cloud.downloaded_pgn.clone();
        let now = now_ms() as f64;
        let result = self
            .database
            .write_async(move |ctx| {
                let now_held = stored_study(ctx.db, id.as_str())?;
                let unchanged = now_held.is_some_and(|study| {
                    study
                        .chapters
                        .iter()
                        .map(|entry| &entry.id)
                        .eq(asked.iter())
                        && study
                            .cloud
                            .is_some_and(|cloud| cloud.downloaded_pgn == asked_baseline)
                });
                if !unchanged {
                    return Err(CoreError::new(
                        kchess_contracts::said::THE_CHAPTER_WAS_DELETED_ON_LICHESS_BUT,
                    ));
                }
                let removed = library::run_study_command(
                    ctx.db,
                    StudyCommandFields::RemoveChapter {
                        id: id.as_str().to_owned(),
                        chapter_id: chapter.into_string(),
                    },
                    now,
                    false,
                    None,
                )?;
                let mut linked = library::run_study_command(
                    ctx.db,
                    StudyCommandFields::MarkCloud {
                        id: id.into_string(),
                        account: cloud.account,
                        remote_id: cloud.id,
                        baseline,
                        chapters: remaining,
                    },
                    now,
                    false,
                    None,
                )?;
                linked.id = removed.id;
                Ok(linked)
            })
            .await?;
        Ok(Reply::Done(result))
    }

    async fn save_archived_game(&self, game: ArchivedGame) -> Result<()> {
        let game = kchess_domain::library::decode_archived_game(game.get()).ok_or_else(|| {
            CoreError::new(kchess_contracts::said::CHECK_THIS_GAME_CANNOT_BE_SAVED)
        })?;
        self.database
            .write_async(move |ctx| library::write_game(ctx.db, &game))
            .await
    }

    async fn remove_archived_game(&self, id: LibraryId) -> Result<()> {
        self.database
            .write_async(move |ctx| library::remove_archived_game(ctx.db, id.as_str()))
            .await
    }

    async fn add_mistakes(
        &self,
        review_key: ReviewKey,
        color: Option<Side>,
    ) -> Result<MistakesAdded> {
        let (color, now) = (color.map(|side| side.0), now_ms() as f64);
        self.database
            .write_async(move |ctx| {
                library::add_mistakes(ctx.host, ctx.db, review_key.as_str(), color, now)
            })
            .await
    }

    async fn practise_tactic(
        &self,
        query: InsightsQuery,
        tactic: MissedTactic,
    ) -> Result<MistakesAdded> {
        let now = now_ms() as f64;
        self.database
            .write_async(move |ctx| library::practise_tactic(ctx.host, ctx.db, &query, tactic, now))
            .await
    }

    async fn answer_mistake(&self, id: LibraryId, solved: bool) -> Result<Vec<Drill>> {
        let now = now_ms() as f64;
        self.database
            .write_async(move |ctx| library::answer_mistake(ctx.db, id.as_str(), solved, now))
            .await
    }

    async fn mistake_games(&self) -> Result<Vec<MistakeGame>> {
        self.database
            .read_async(|ctx| library::mistake_games(ctx.host, ctx.db))
            .await
    }

    async fn save_session(
        &self,
        kind: SessionKind,
        session: SessionDocument,
        based_on: Option<SessionBase>,
    ) -> Result<()> {
        let session = session.checked(kind).map_err(CoreError::new)?;
        let based_on = based_on.map(|base| base.session);
        self.database
            .write_async(move |ctx| {
                library::save_session_over(ctx.host, ctx.db, kind, &session, based_on)
            })
            .await
    }

    async fn joined_tournaments(&self) -> Result<Vec<JoinedTournament>> {
        let now = now_ms() as f64;
        self.database
            .read_async(move |ctx| library::joined_tournaments(ctx.host, ctx.db, now))
            .await
    }

    async fn session(&self, kind: SessionKind) -> Result<Option<SessionDocument>> {
        self.database
            .read_async(move |ctx| library_import::read_session(ctx.host, ctx.db, kind))
            .await
    }

    async fn mistakes(&self) -> Result<Vec<Drill>> {
        self.database
            .read_async(|ctx| library_import::read_mistakes(ctx.db))
            .await
    }

    async fn played_games(&self) -> Result<Vec<PlayedGame>> {
        self.database
            .read_async(|ctx| library::with_library(ctx, |library| library.games.clone()))
            .await
    }

    async fn studies(&self) -> Result<Vec<Study>> {
        self.database
            .read_async(|ctx| library::with_library(ctx, |library| library.studies.clone()))
            .await
    }

    async fn practice_library(&self) -> Result<Library> {
        self.database
            .read_async(|ctx| {
                library::with_library(ctx, |library| Library {
                    studies: library.studies.clone(),
                    mistakes: library.mistakes.clone(),
                    repertoire_misses: library.repertoire_misses.clone(),
                    repertoire_schedule: library.repertoire_schedule.clone(),
                    study_error: library.study_error.clone(),
                    ..Library::default()
                })
            })
            .await
    }

    async fn record_repertoire_miss(
        &self,
        key: RepertoireKey,
        fen: Position,
    ) -> Result<RepertoireMisses> {
        self.database
            .write_async(move |ctx| {
                library::record_repertoire_miss(ctx.host, ctx.db, key.as_str(), fen.as_str())
            })
            .await
    }

    async fn clear_repertoire_misses(&self, key: RepertoireKey) -> Result<ClearedMisses> {
        self.database
            .write_async(move |ctx| {
                library::clear_repertoire_misses(ctx.host, ctx.db, key.as_str())
            })
            .await
    }

    async fn restore_repertoire_misses(
        &self,
        key: RepertoireKey,
        misses: MissCounts,
    ) -> Result<RepertoireMisses> {
        self.database
            .write_async(move |ctx| {
                library::restore_repertoire_misses(ctx.host, ctx.db, key.as_str(), misses.get())
            })
            .await
    }

    async fn review_repertoire_line(
        &self,
        key: RepertoireKey,
        line: RepertoireLine,
        correct: bool,
    ) -> Result<RepertoireSchedule> {
        let now = now_ms() as f64;
        self.database
            .write_async(move |ctx| {
                library::review_repertoire_line(
                    ctx.host,
                    ctx.db,
                    key.as_str(),
                    line.as_str(),
                    correct,
                    now,
                )
            })
            .await
    }

    async fn view_preferences(&self) -> Result<ViewPreferences> {
        self.database.read_async(view_preferences::all).await
    }

    async fn set_view_preference(&self, preference: ViewPreference) -> Result<()> {
        self.database
            .write_async(move |ctx| view_preferences::set(ctx, &preference))
            .await
    }

    async fn notifications(&self) -> Result<Vec<NotificationEntry>> {
        let now = now_ms() as f64;
        self.database
            .read_async(move |ctx| notifications::list(ctx.host, ctx.db, now))
            .await
    }

    async fn record_notification(
        &self,
        entry: NotificationInput,
    ) -> Result<Vec<NotificationEntry>> {
        let (id, now) = (crate::ids::random_uuid()?, now_ms() as f64);
        self.database
            .write_async(move |ctx| notifications::record(ctx.host, ctx.db, entry, id, now))
            .await
    }

    async fn mark_notifications_read(
        &self,
        id: Option<NotificationId>,
    ) -> Result<Vec<NotificationEntry>> {
        let now = now_ms() as f64;
        self.database
            .write_async(move |ctx| {
                notifications::mark_read(ctx.host, ctx.db, id.as_ref().map(|id| id.as_str()), now)
            })
            .await
    }

    async fn clear_notifications(
        &self,
        id: Option<NotificationId>,
    ) -> Result<Vec<NotificationEntry>> {
        let now = now_ms() as f64;
        self.database
            .write_async(move |ctx| {
                notifications::clear(ctx.host, ctx.db, id.as_ref().map(|id| id.as_str()), now)
            })
            .await
    }
}
