use kchess_ui::space;
use kchess_ui::text;
use kchess_ui::theme::font;
use std::path::PathBuf;

use futures::FutureExt as _;

use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::select::SelectState;
use gpui_kit::component::{Sizable as _, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use kchess_contracts::calls;
use kchess_contracts::check::{
    DatabaseId, DatabaseName, GameDbGameId, GameDbGameIds, LichessId, PgnFilePath, PgnText,
    TournamentId,
};
use kchess_contracts::types::{
    BroadcastScope, DatabaseInfo, GameDbImported, GameDbPhase, GameDbProgress, GameDbQuery,
    GameDbQueryFields, GameDbSaved, Job, JobDetail, JobKind, JobPhase, LichessGames, PlayerGames,
    TournamentSystem,
};
use kchess_ui::direction::h_flex;
use kchess_ui_app::log::ResultExt as _;

use crate::core::AppCore;
use crate::theme::Palette;
use crate::widgets::{self, Choice};
use kchess_ui::icon;
use kchess_ui_app::live::Live;

pub struct GameDb {
    status: Entity<Live<calls::GameDbStatus>>,
    progress: Option<GameDbProgress>,
    running: bool,
    error: Option<kchess_contracts::said::Said>,
    cancelling: bool,
    _subscriptions: Vec<Subscription>,
}

const MASTER: &str = "master";
const TCEC: &str = "tcec";

pub enum GameDbEvent {
    PlayerInstalled { database: String, username: String },
    LichessInstalled { database: String },
    Copied { database: DatabaseInfo, added: u64 },
    DuplicatesRemoved { removed: u64 },
    GamesDeleted { database: String, removed: u64 },
    GamesRestored { added: u64 },
    TournamentDownloaded { database: DatabaseInfo, added: u64 },
    BroadcastDownloaded { database: DatabaseInfo, added: u64 },
}

pub fn save_game(
    into: Option<String>,
    name: Option<String>,
    replacing: Option<u64>,
    pgn: String,
    cx: &App,
) -> futures::future::LocalBoxFuture<'static, Result<GameDbSaved, kchess_contracts::CoreError>> {
    let core = cx.global::<AppCore>();
    match (into, replacing) {
        (Some(database), Some(game)) => core
            .request(calls::build(|| {
                Ok(calls::GameDbReplaceGame {
                    database: DatabaseId::new(database)?,
                    game: GameDbGameId::new(game)?,
                    pgn: PgnText::new(pgn)?,
                })
            }))
            .boxed_local(),
        (into, _) => core
            .request(calls::build(|| {
                Ok(calls::GameDbAddGames {
                    pgn: PgnText::new(pgn)?,
                    into: into.map(DatabaseId::new).transpose()?,
                    name: name.map(DatabaseName::new).transpose()?,
                })
            }))
            .boxed_local(),
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum Chosen {
    Game(u64),
    Search(Box<GameDbQueryFields>),
}

impl Chosen {
    pub fn parts(
        &self,
    ) -> Result<(Option<GameDbGameIds>, Option<GameDbQuery>), kchess_contracts::CoreError> {
        Ok(match self {
            Chosen::Game(id) => (Some(GameDbGameIds::new(vec![*id])?), None),
            Chosen::Search(query) => (
                None,
                Some(GameDbQuery::new(GameDbQueryFields::clone(query))?),
            ),
        })
    }
}

const LICHESS_DB_PREFIX: &str = "lichess-";

impl EventEmitter<GameDbEvent> for GameDb {}

#[derive(Clone)]
pub struct GameDbHandle(pub Entity<GameDb>);

impl Global for GameDbHandle {}

pub fn init(cx: &mut App) {
    let status = Live::new(calls::GameDbStatus {}, "game-db", cx);
    let db = cx.new(|cx: &mut Context<GameDb>| GameDb {
        status: status.clone(),
        progress: None,
        running: false,
        error: None,
        cancelling: false,
        _subscriptions: vec![cx.observe(&status, |_, _, cx| cx.notify())]
            .into_iter()
            .chain(follow_jobs(cx))
            .collect(),
    });
    cx.set_global(GameDbHandle(db));
}

fn follow_jobs(cx: &mut Context<GameDb>) -> Option<Subscription> {
    let jobs = kchess_ui_app::jobs::jobs(cx)?;
    Some(cx.observe(&jobs, |db, jobs, cx| {
        let running = jobs
            .read(cx)
            .running()
            .filter(|job| matches!(job.kind, JobKind::GameImport | JobKind::GameDownload))
            .find(|job| job.phase != JobPhase::Queued)
            .cloned();
        db.job_running(running.as_ref(), cx);
    }))
}

impl GameDb {
    pub fn databases<'a>(&self, cx: &'a App) -> &'a [DatabaseInfo] {
        self.status
            .read(cx)
            .value()
            .map_or(&[], |status| &status.databases)
    }

    #[doc(hidden)]
    pub fn error(&self, cx: &App) -> Option<SharedString> {
        self.error
            .as_ref()
            .map(|error| kchess_ui::text::said(error).into())
            .or_else(|| self.status.read(cx).error())
    }

    fn job_running(&mut self, running: Option<&Job>, cx: &mut Context<Self>) {
        match running {
            Some(job) => {
                self.running = true;
                if let Some(JobDetail::GameDb(progress)) = &job.detail
                    && !progress.phase.is_terminal()
                {
                    self.progress = Some(progress.clone());
                }
                cx.notify();
            }
            None if std::mem::take(&mut self.running) => {
                self.progress = None;
                self.status.update(cx, |status, cx| {
                    status.edit(|status| status.busy = false, cx);
                    status.refresh(cx);
                });
                cx.notify();
            }
            None => {}
        }
    }

    pub fn refresh(&mut self, cx: &mut Context<Self>) {
        self.error = None;
        self.status.update(cx, |status, cx| status.refresh(cx));
        cx.notify();
    }

    fn failed(&mut self, cause: &kchess_contracts::CoreError) {
        self.error = Some(crate::loading::failed("game-db", cause));
    }

    pub(crate) fn import(&mut self, path: PathBuf, cx: &mut Context<Self>) {
        let import = cx.global::<AppCore>().request(calls::build(|| {
            Ok(calls::GameDbImport {
                path: PgnFilePath::new(path.to_string_lossy().into_owned())?,
                into: None,
                name: None,
            })
        }));
        self.run(GameDbPhase::Reading, "", import, |_, _| {}, cx);
    }

    pub fn install_masters(&mut self, cx: &mut Context<Self>) {
        let install = cx
            .global::<AppCore>()
            .request(calls::GameDbMasterInstall { months: None });
        self.run(GameDbPhase::Downloading, MASTER, install, |_, _| {}, cx);
    }

    pub fn install_tcec(&mut self, cx: &mut Context<Self>) {
        let install = cx.global::<AppCore>().request(calls::GameDbTcecInstall {});
        self.run(GameDbPhase::Downloading, TCEC, install, |_, _| {}, cx);
    }

    pub fn install_player(&mut self, request: PlayerGames, cx: &mut Context<Self>) {
        let username = request.username.clone();
        let site = request.site;
        let install = cx
            .global::<AppCore>()
            .request(calls::GameDbPlayerInstall { request });
        self.run(
            GameDbPhase::Downloading,
            "",
            install,
            move |imported: GameDbImported, cx| {
                crate::player_search::remember(site, &username, cx);
                cx.emit(GameDbEvent::PlayerInstalled {
                    database: imported.database.id,
                    username,
                });
            },
            cx,
        );
    }

    pub fn install_tournament(
        &mut self,
        system: TournamentSystem,
        id: String,
        into: Option<String>,
        name: Option<String>,
        cx: &mut Context<Self>,
    ) {
        let target = into.clone().unwrap_or_default();
        let install = cx.global::<AppCore>().request(calls::build(|| {
            Ok(calls::GameDbTournamentInstall {
                system,
                id: TournamentId::new(id)?,
                into: into.map(DatabaseId::new).transpose()?,
                name: name.map(DatabaseName::new).transpose()?,
            })
        }));
        self.run(
            GameDbPhase::Downloading,
            &target,
            install,
            |imported: GameDbImported, cx| {
                cx.emit(GameDbEvent::TournamentDownloaded {
                    database: imported.database,
                    added: imported.added,
                })
            },
            cx,
        );
    }

    pub fn install_broadcast(
        &mut self,
        scope: BroadcastScope,
        id: String,
        into: Option<String>,
        name: Option<String>,
        cx: &mut Context<Self>,
    ) {
        let target = into.clone().unwrap_or_default();
        let install = cx.global::<AppCore>().request(calls::build(|| {
            Ok(calls::GameDbBroadcastInstall {
                scope,
                id: LichessId::new(id)?,
                into: into.map(DatabaseId::new).transpose()?,
                name: name.map(DatabaseName::new).transpose()?,
            })
        }));
        self.run(
            GameDbPhase::Downloading,
            &target,
            install,
            |imported: GameDbImported, cx| {
                cx.emit(GameDbEvent::BroadcastDownloaded {
                    database: imported.database,
                    added: imported.added,
                })
            },
            cx,
        );
    }

    pub fn install_lichess(&mut self, request: LichessGames, cx: &mut Context<Self>) {
        let database = format!("{LICHESS_DB_PREFIX}{}", request.min_rating);
        let install = cx
            .global::<AppCore>()
            .request(calls::GameDbLichessInstall { request });
        self.run(
            GameDbPhase::Downloading,
            &database,
            install,
            move |imported: GameDbImported, cx| {
                cx.emit(GameDbEvent::LichessInstalled {
                    database: imported.database.id,
                });
            },
            cx,
        );
    }

    pub fn delete_games(&mut self, database: String, chosen: Chosen, cx: &mut Context<Self>) {
        let delete = cx.global::<AppCore>().request(calls::build(|| {
            let (games, search) = chosen.parts()?;
            Ok(calls::GameDbDeleteGames {
                database: DatabaseId::new(database.clone())?,
                games,
                search,
            })
        }));
        let deleted = database.clone();
        self.run(
            GameDbPhase::Indexing,
            &database,
            delete,
            move |removed, cx| {
                cx.emit(GameDbEvent::GamesDeleted {
                    database: deleted,
                    removed,
                })
            },
            cx,
        );
    }

    pub fn restore_deleted(&mut self, database: String, cx: &mut Context<Self>) {
        let restore = cx.global::<AppCore>().request(calls::build(|| {
            Ok(calls::GameDbRestoreDeleted {
                database: DatabaseId::new(database.clone())?,
            })
        }));
        self.run(
            GameDbPhase::Reading,
            &database,
            restore,
            |imported, cx| {
                cx.emit(GameDbEvent::GamesRestored {
                    added: imported.added,
                })
            },
            cx,
        );
    }

    pub fn remove_duplicates(&mut self, database: String, cx: &mut Context<Self>) {
        let remove = cx.global::<AppCore>().request(calls::build(|| {
            Ok(calls::GameDbRemoveDuplicates {
                database: DatabaseId::new(database.clone())?,
            })
        }));
        self.run(
            GameDbPhase::Indexing,
            &database,
            remove,
            |removed, cx| cx.emit(GameDbEvent::DuplicatesRemoved { removed }),
            cx,
        );
    }

    pub(crate) fn copy_games(
        &mut self,
        from: String,
        chosen: Chosen,
        into: Option<String>,
        name: Option<String>,
        cx: &mut Context<Self>,
    ) {
        let target = into.clone().unwrap_or_default();
        let copy = cx.global::<AppCore>().request(calls::build(|| {
            let (games, search) = chosen.parts()?;
            Ok(calls::GameDbCopyGames {
                database: DatabaseId::new(from)?,
                games,
                search,
                into: into.map(DatabaseId::new).transpose()?,
                name: name.map(DatabaseName::new).transpose()?,
            })
        }));
        self.run(
            GameDbPhase::Reading,
            &target,
            copy,
            |copied: GameDbImported, cx| {
                cx.emit(GameDbEvent::Copied {
                    database: copied.database,
                    added: copied.added,
                })
            },
            cx,
        );
    }

    fn run<T: 'static>(
        &mut self,
        phase: GameDbPhase,
        database: &str,
        work: impl std::future::Future<Output = Result<T, kchess_contracts::CoreError>> + 'static,
        then: impl FnOnce(T, &mut Context<Self>) + 'static,
        cx: &mut Context<Self>,
    ) {
        self.error = None;
        self.cancelling = false;
        self.progress = Some(GameDbProgress {
            phase,
            database: database.to_string(),
            games: 0,
            skipped: 0,
            bytes: 0,
            total_bytes: None,
            month: None,
            message: None,
        });
        cx.notify();
        cx.spawn(async move |this, cx| {
            let result = work.await;
            this.update(cx, |this, cx| {
                this.progress = None;
                match result {
                    Ok(answer) => {
                        this.refresh(cx);
                        then(answer, cx);
                    }
                    Err(_) if this.cancelling => this.refresh(cx),
                    Err(cause) => {
                        this.failed(&cause);
                        this.status.update(cx, |status, cx| status.refresh(cx));
                    }
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    pub fn delete(&mut self, id: String, cx: &mut Context<Self>) {
        self.error = None;
        let delete = self.status.update(cx, |live, cx| {
            live.write(
                calls::build(|| {
                    Ok(calls::GameDbDelete {
                        database: DatabaseId::new(id)?,
                    })
                }),
                cx,
            )
        });
        cx.spawn(async move |this, cx| {
            let deleted = delete.await;
            this.update(cx, |this, cx| {
                if let Err(cause) = deleted {
                    this.failed(&cause);
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    pub fn rename(
        &mut self,
        id: String,
        name: String,
        cx: &mut Context<Self>,
    ) -> Task<Result<(), kchess_contracts::CoreError>> {
        self.status.update(cx, |live, cx| {
            live.write(
                calls::build(|| {
                    Ok(calls::GameDbRename {
                        database: DatabaseId::new(id)?,
                        name: DatabaseName::new(name)?,
                    })
                }),
                cx,
            )
        })
    }

    pub(crate) fn cancel(&mut self, cx: &mut Context<Self>) {
        self.cancelling = true;
        let cancel = cx.global::<AppCore>().request(calls::GameDbCancel {});
        cx.background_executor()
            .spawn(async move {
                cancel.await.warn_on_err();
            })
            .detach();
    }

    pub fn progress_line(&self) -> (Option<f32>, String) {
        match &self.progress {
            Some(progress) if progress.phase == GameDbPhase::Downloading => (
                progress
                    .total_bytes
                    .filter(|total| *total > 0)
                    .map(|total| (progress.bytes as f64 / total as f64).min(1.) as f32),
                match &progress.month {
                    Some(month) if progress.database.starts_with(LICHESS_DB_PREFIX) => {
                        text::data::downloading_lichess_games(
                            month,
                            text::games_count(text::Count::of(progress.games as f64)),
                        )
                    }
                    Some(month) => text::data::downloading_broadcast_games(month),
                    None if progress.database == MASTER => {
                        text::data::DOWNLOADING_BROADCAST_GAMES_2.to_string()
                    }
                    None if progress.database == TCEC => {
                        text::data::DOWNLOADING_ENGINE_GAMES.to_string()
                    }
                    None if progress.games > 0 => text::data::downloading(text::games_count(
                        text::Count::of(progress.games as f64),
                    )),
                    None => text::data::DOWNLOADING_GAMES.to_string(),
                },
            ),
            Some(progress) if progress.phase == GameDbPhase::Indexing => (
                None,
                text::data::building_the_opening_tree(text::games_count(text::Count::of(
                    progress.games as f64,
                ))),
            ),
            Some(progress) => (
                progress
                    .total_bytes
                    .filter(|total| *total > 0)
                    .map(|total| (progress.bytes as f64 / total as f64).min(1.) as f32),
                text::data::importing(text::games_count(text::Count::of(progress.games as f64))),
            ),
            None => (None, text::data::IMPORTING_2.to_string()),
        }
    }

    pub fn busy(&self, cx: &App) -> bool {
        self.running
            || self
                .status
                .read(cx)
                .value()
                .is_some_and(|status| status.busy)
            || self
                .progress
                .as_ref()
                .is_some_and(|progress| !progress.phase.is_terminal())
    }
}

const GROWTH: u64 = 3;

pub(crate) fn grown(size: Option<u64>) -> Option<u64> {
    size.map(|size| size.saturating_mul(GROWTH))
}

pub fn total_bytes(databases: &[DatabaseInfo]) -> u64 {
    databases.iter().map(|info| info.bytes).sum()
}

pub fn with_room(
    size: Option<u64>,
    go: &'static str,
    window: &mut Window,
    cx: &mut App,
    start: impl Fn(&mut Window, &mut App) + 'static,
) {
    crate::room::with_room(grown(size), go, window, cx, start);
}

pub fn import_with_room(path: PathBuf, window: &mut Window, cx: &mut App) {
    let size = cx.background_spawn({
        let path = path.clone();
        async move { std::fs::metadata(&path).map(|meta| meta.len()).ok() }
    });
    window
        .spawn(cx, async move |cx| {
            let size = size.await;
            cx.update(|window, cx| {
                with_room(
                    size,
                    text::data::IMPORT_ANYWAY.as_str(),
                    window,
                    cx,
                    move |_, cx| {
                        let db = cx.global::<GameDbHandle>().0.clone();
                        db.update(cx, |db, cx| db.import(path.clone(), cx));
                    },
                )
            })
            .ok();
        })
        .detach();
}

pub fn follow_databases(
    select: &Entity<SelectState<Vec<Choice>>>,
    listed: &mut Vec<(String, String)>,
    chosen: &mut Option<String>,
    window: &mut Window,
    cx: &mut App,
) -> bool {
    let now: Vec<(String, String)> = cx
        .global::<GameDbHandle>()
        .0
        .read(cx)
        .databases(cx)
        .iter()
        .map(|info| (info.id.clone(), info.name.clone()))
        .collect();
    if now == *listed {
        return false;
    }
    *listed = now;
    *chosen = chosen
        .take()
        .filter(|id| listed.iter().any(|(listed, _)| listed == id))
        .or_else(|| listed.first().map(|(id, _)| id.clone()));
    let items = listed
        .iter()
        .map(|(id, name)| Choice::new(id.clone(), name.clone()))
        .collect();
    select.update(cx, |state, cx| {
        state.set_items(items, window, cx);
        if let Some(id) = chosen {
            state.set_selected_value(&SharedString::from(id.clone()), window, cx);
        }
    });
    true
}

pub fn choose_and_import(window: &mut Window, cx: &mut App) {
    let chosen = kchess_ui_app::file_prompt::choose_file(text::data::IMPORT, window, cx);
    window
        .spawn(cx, async move |cx| {
            let Some(path) = chosen.await else {
                return;
            };
            cx.update(|window, cx| import_with_room(path, window, cx))
                .ok();
        })
        .detach();
}

pub fn import_card(cx: &App, primary: bool, palette: &Palette) -> impl IntoElement + use<> {
    let handle = cx.global::<GameDbHandle>().0.clone();
    let this = handle.read(cx);
    let hint = |text: String| widgets::caption(text, palette);
    let body: AnyElement = if this.busy(cx) {
        let (share, text) = this.progress_line();
        let cancel = handle.downgrade();
        v_flex()
            .gap(space::S)
            .child(widgets::progress_bar("game-db-progress", share, palette))
            .child(
                div()
                    .id("gamedb-status")
                    .test_support()
                    .role(Role::Status)
                    .aria_label(text.clone())
                    .child(hint(text)),
            )
            .child(
                h_flex().child(
                    Button::new("gamedb-cancel")
                        .outline()
                        .small()
                        .icon(icon("x"))
                        .label(text::CANCEL)
                        .on_click(move |_, _, cx| {
                            cancel.update(cx, |db, cx| db.cancel(cx)).ok();
                        }),
                ),
            )
            .into_any_element()
    } else {
        h_flex()
            .child(
                Button::new("gamedb-import")
                    .when(primary, |button| button.primary())
                    .when(!primary, |button| button.outline())
                    .small()
                    .icon(icon("import"))
                    .label(text::data::IMPORT_PGN)
                    .on_click(|_, window, cx| choose_and_import(window, cx)),
            )
            .into_any_element()
    };
    v_flex()
        .gap(space::XS)
        .child(body)
        .children(this.error(cx).map(|error| {
            div()
                .text_size(font::SMALL)
                .text_color(palette.error)
                .child(error)
        }))
}

#[cfg(test)]
mod tests {
    use gpui_kit::{Context, Entity, TestAppContext};
    use kchess_contracts::calls;
    use kchess_contracts::types::{
        DatabaseInfo, DatabaseSource, GameDbImported, GameDbPhase, GameDbProgress, GameDbStatus,
    };
    use kchess_ui_app::scripted::Script;

    use super::{Chosen, GameDb, GameDbEvent, GameDbHandle, init};

    fn tata() -> DatabaseInfo {
        DatabaseInfo {
            id: "tata".into(),
            name: "Tata Steel".into(),
            source: DatabaseSource::Imported,
            games: 3,
            bytes: 3072,
            updated_at: 0,
            index_depth: 0,
            attribution: None,
            player: None,
            lichess_rating: None,
        }
    }

    fn started(cx: &mut TestAppContext) -> (Script, Entity<GameDb>) {
        let script = cx.update(|cx| {
            gpui_kit::init(cx);
            kchess_ui_app::scripted::start(cx)
        });
        script.answer::<calls::GameDbStatus>(GameDbStatus {
            databases: vec![tata()],
            busy: false,
        });
        cx.update(|cx| {
            kchess_ui_app::jobs::init(cx);
            init(cx);
        });
        cx.run_until_parked();
        let db = cx.update(|cx| cx.global::<GameDbHandle>().0.clone());
        (script, db)
    }

    fn act(
        cx: &mut TestAppContext,
        db: &Entity<GameDb>,
        work: impl FnOnce(&mut GameDb, &mut Context<GameDb>),
    ) -> Vec<String> {
        let heard = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
        let hears = heard.clone();
        let subscription = cx.update(|cx| {
            cx.subscribe(db, move |_, event, _| {
                hears.borrow_mut().push(match event {
                    GameDbEvent::GamesDeleted { removed, .. } => format!("deleted {removed}"),
                    GameDbEvent::GamesRestored { added } => format!("restored {added}"),
                    GameDbEvent::DuplicatesRemoved { removed } => format!("duplicates {removed}"),
                    GameDbEvent::Copied { added, .. } => format!("copied {added}"),
                    _ => "something else".into(),
                });
            })
        });
        db.update(cx, work);
        cx.run_until_parked();
        drop(subscription);
        heard.take()
    }

    fn failure(cx: &mut TestAppContext, db: &Entity<GameDb>) -> (bool, Option<String>) {
        cx.update(|cx| {
            let db = db.read(cx);
            (db.busy(cx), db.error(cx).map(|error| error.to_string()))
        })
    }

    #[gpui_kit::test]
    fn games_are_deleted_brought_back_and_copied(cx: &mut TestAppContext) {
        let (script, db) = started(cx);
        let imported = GameDbImported {
            database: tata(),
            added: 2,
            skipped: 0,
        };
        script
            .answer::<calls::GameDbDeleteGames>(1)
            .answer::<calls::GameDbRestoreDeleted>(imported.clone())
            .answer::<calls::GameDbRemoveDuplicates>(4)
            .answer::<calls::GameDbCopyGames>(imported);
        let id = || "tata".to_string();
        assert_eq!(
            act(cx, &db, |db, cx| db.delete_games(id(), Chosen::Game(7), cx)),
            ["deleted 1"]
        );
        let sent = script.calls::<calls::GameDbDeleteGames>();
        assert_eq!(sent[0][1].to_string(), "[7]");
        assert_eq!(
            act(cx, &db, |db, cx| db.restore_deleted(id(), cx)),
            ["restored 2"]
        );
        assert_eq!(
            act(cx, &db, |db, cx| db.remove_duplicates(id(), cx)),
            ["duplicates 4"]
        );
        let copied = act(cx, &db, |db, cx| {
            db.copy_games(id(), Chosen::Game(7), None, Some("Best".into()), cx)
        });
        assert_eq!(copied, ["copied 2"]);
        assert_eq!(failure(cx, &db), (false, None));
    }

    #[gpui_kit::test]
    fn a_failed_download_says_why_unless_it_was_cancelled(cx: &mut TestAppContext) {
        let (script, db) = started(cx);
        script
            .fail::<calls::GameDbTcecInstall>("The disk is full")
            .answer::<calls::GameDbCancel>(());
        act(cx, &db, |db, cx| db.install_tcec(cx));
        assert_eq!(failure(cx, &db), (false, Some("The disk is full".into())));
        act(cx, &db, |db, cx| {
            db.install_tcec(cx);
            db.cancel(cx);
        });
        assert_eq!(failure(cx, &db), (false, None), "the player stopped it");
        assert_eq!(script.count::<calls::GameDbCancel>(), 1);
    }

    #[gpui_kit::test]
    fn a_database_that_cannot_be_deleted_says_why(cx: &mut TestAppContext) {
        let (script, db) = started(cx);
        script.fail::<calls::GameDbDelete>("The file is in use");
        act(cx, &db, |db, cx| db.delete("tata".into(), cx));
        assert_eq!(failure(cx, &db).1.as_deref(), Some("The file is in use"));
        assert_eq!(
            cx.update(|cx| db.read(cx).databases(cx).len()),
            1,
            "still listed"
        );
    }

    #[gpui_kit::test]
    fn a_download_says_how_far_it_is(cx: &mut TestAppContext) {
        let (_script, db) = started(cx);
        let mut line = |phase, database: &str, games, total_bytes| {
            db.update(cx, |db, _| {
                db.progress = Some(GameDbProgress {
                    phase,
                    database: database.into(),
                    games,
                    skipped: 0,
                    bytes: 50,
                    total_bytes,
                    month: None,
                    message: None,
                });
                db.progress_line()
            })
        };
        assert_eq!(
            line(GameDbPhase::Downloading, "", 0, Some(100)).0,
            Some(0.5)
        );
        assert_eq!(line(GameDbPhase::Downloading, "", 0, Some(0)).0, None);
        assert_eq!(line(GameDbPhase::Reading, "", 0, Some(25)).0, Some(1.));
        let (share, text) = line(GameDbPhase::Indexing, "", 12, None);
        assert_eq!(share, None);
        assert!(text.contains("12 games"), "{text}");
    }
}
