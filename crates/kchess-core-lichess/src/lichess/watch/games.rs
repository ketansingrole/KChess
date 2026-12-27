use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use serde_json::Value;
use tokio::sync::Notify;
use tokio_util::sync::CancellationToken;

use super::feed::{live_game, streamed_game};
use crate::host::{Host, Level};
use crate::lichess::accounts::{Lichess, path_segment};
use crate::lichess::client::Lane;
use crate::lichess::stream::{Followed, Reopening};
use crate::tasks::lock;
use kchess_contracts::CoreEvent;
use kchess_contracts::error::{CoreError, Result as CoreResult};
use kchess_contracts::said::Said;
use kchess_contracts::types::{GamesUpdate, LiveGame, UsageKind};

pub(crate) const REFRESH: Duration = Duration::from_secs(10);
const MOST_BOARDS: usize = 100;

const PANICKED: kchess_contracts::said::Said =
    kchess_contracts::said::THE_GAMES_STOPPED_AFTER_AN_INTERNAL_ERROR;

struct Boards {
    stream_id: String,
    ids: Mutex<Vec<String>>,
    opened: tokio::sync::watch::Sender<bool>,
    changed: Notify,
}

struct Running {
    connection: u64,
    token: CancellationToken,
    boards: Option<Arc<Boards>>,
    games: Arc<Mutex<Vec<LiveGame>>>,
}

#[derive(Default)]
struct Registry {
    next: u64,
    running: HashMap<u64, Running>,
}

#[derive(Clone)]
pub struct GameStreams {
    lichess: Arc<Lichess>,
    host: Arc<dyn Host>,
    refresh: Duration,
    registry: Arc<Mutex<Registry>>,
}

impl GameStreams {
    pub fn new(lichess: Arc<Lichess>, host: Arc<dyn Host>) -> GameStreams {
        GameStreams::with_refresh(lichess, host, REFRESH)
    }

    #[doc(hidden)]
    pub fn with_refresh(lichess: Arc<Lichess>, host: Arc<dyn Host>, refresh: Duration) -> Self {
        GameStreams {
            lichess,
            host,
            refresh,
            registry: Arc::default(),
        }
    }

    pub fn follow_players(&self, names: Vec<String>) -> u64 {
        let (session, token, games) = self.begin(None);
        let this = self.clone();
        crate::tasks::spawn(async move {
            let followed = this.players_stream(session, &token, &games, &names);
            this.finish(session, &token, "Players' games failed", followed)
                .await;
        });
        session
    }

    pub fn follow_boards(&self, ids: Vec<String>) -> CoreResult<u64> {
        let stream_id = format!("kchess-{}", crate::ids::random_uuid()?);
        let (opened, _) = tokio::sync::watch::channel(false);
        let boards = Arc::new(Boards {
            stream_id,
            ids: Mutex::new(dedupe(ids)),
            opened,
            changed: Notify::new(),
        });
        let (session, token, games) = self.begin(Some(Arc::clone(&boards)));
        let this = self.clone();
        {
            let (this, token, games, boards) = (
                this.clone(),
                token.clone(),
                Arc::clone(&games),
                Arc::clone(&boards),
            );
            crate::tasks::spawn(async move {
                this.read_boards(session, &token, &games, &boards).await;
            });
        }
        crate::tasks::spawn(async move {
            let followed = this.boards_stream(session, &token, &games, &boards);
            this.finish(session, &token, "Boards failed", followed)
                .await;
        });
        Ok(session)
    }

    pub async fn add_boards(&self, session: u64, ids: Vec<String>) -> CoreResult<()> {
        let closed =
            || CoreError::new(kchess_contracts::said::THESE_BOARDS_ARE_NO_LONGER_BEING_WATCHED);
        let (boards, token) = {
            let registry = lock(&self.registry);
            let running = registry.running.get(&session).ok_or_else(closed)?;
            let boards = running.boards.clone().ok_or_else(closed)?;
            (boards, running.token.clone())
        };
        let new: Vec<String> = {
            let known = lock(&boards.ids);
            dedupe(ids)
                .into_iter()
                .filter(|id| !known.contains(id))
                .collect()
        };
        if new.is_empty() {
            return Ok(());
        }
        if lock(&boards.ids).len() + new.len() > MOST_BOARDS {
            return Err(CoreError::new(kchess_contracts::said::CHECK_TOO_MANY_GAMES));
        }
        let mut opened = boards.opened.subscribe();
        tokio::select! {
            answer = opened.wait_for(|open| *open) => { answer.map_err(|_| closed())?; }
            () = token.cancelled() => return Err(closed()),
        }
        let path = format!("/api/stream/games/{}/add", path_segment(&boards.stream_id));
        self.lichess
            .client()
            .post(&path, &self.lichess.anonymous(UsageKind::Watch))
            .text(new.join(","))
            .accept("application/json")
            .cancel(&token)
            .read_json::<Value>()
            .await?;
        lock(&boards.ids).extend(new);
        boards.changed.notify_one();
        Ok(())
    }

    pub fn stop(&self, session: u64) {
        let running = lock(&self.registry).running.remove(&session);
        if let Some(running) = running {
            running.token.cancel();
        }
    }

    pub(crate) fn stop_all(&self) {
        let running: Vec<Running> = lock(&self.registry)
            .running
            .drain()
            .map(|(_, running)| running)
            .collect();
        for running in running {
            running.token.cancel();
        }
    }

    pub(crate) fn forget(&self, connection: u64) {
        let ended: Vec<Running> = {
            let mut registry = lock(&self.registry);
            let sessions: Vec<u64> = registry
                .running
                .iter()
                .filter(|(_, running)| running.connection == connection)
                .map(|(session, _)| *session)
                .collect();
            sessions
                .iter()
                .filter_map(|session| registry.running.remove(session))
                .collect()
        };
        for running in ended {
            running.token.cancel();
        }
    }

    fn begin(
        &self,
        boards: Option<Arc<Boards>>,
    ) -> (u64, CancellationToken, Arc<Mutex<Vec<LiveGame>>>) {
        let connection = crate::connection::current_or_app();
        let token = CancellationToken::new();
        let games = Arc::new(Mutex::new(Vec::new()));
        let mut registry = lock(&self.registry);
        registry.next += 1;
        let session = registry.next;
        registry.running.insert(
            session,
            Running {
                connection,
                token: token.clone(),
                boards,
                games: Arc::clone(&games),
            },
        );
        (session, token, games)
    }

    fn emit(
        &self,
        session: u64,
        token: &CancellationToken,
        ended: Option<bool>,
        error: Option<Said>,
    ) {
        self.tell(session, token, |update| {
            update.ended = ended;
            update.error = error;
        });
    }

    fn tell(&self, session: u64, token: &CancellationToken, say: impl FnOnce(&mut GamesUpdate)) {
        if token.is_cancelled() {
            return;
        }
        let (connection, games) = {
            let registry = lock(&self.registry);
            let Some(running) = registry.running.get(&session) else {
                return;
            };
            (running.connection, lock(&running.games).clone())
        };
        let mut update = GamesUpdate {
            session,
            games,
            ended: None,
            error: None,
            reconnecting: None,
        };
        say(&mut update);
        self.host.emit_to(connection, CoreEvent::WatchGames(update));
    }

    async fn finish(
        &self,
        session: u64,
        token: &CancellationToken,
        what: &str,
        followed: impl std::future::Future<Output = CoreResult<()>>,
    ) {
        let outcome = crate::tasks::caught(followed)
            .await
            .unwrap_or_else(|_| Err(CoreError::new(PANICKED)));
        if token.is_cancelled() {
            return;
        }
        let error = match outcome {
            Ok(()) => None,
            Err(cause) => {
                self.host.log(
                    Level::Warn,
                    "spectate",
                    &format!("{what}: {}", cause.message),
                );
                Some(if cause.message.is_empty() {
                    kchess_contracts::said::THE_GAMES_STOPPED_TRY_AGAIN
                } else {
                    cause.said
                })
            }
        };
        self.emit(session, token, Some(true), error);
        token.cancel();
        lock(&self.registry).running.remove(&session);
    }

    async fn players_stream(
        &self,
        session: u64,
        token: &CancellationToken,
        games: &Mutex<Vec<LiveGame>>,
        names: &[String],
    ) -> CoreResult<()> {
        let mut reopening = Reopening::new(&self.host, token);
        loop {
            let followed = self
                .lichess
                .client()
                .post(
                    "/api/stream/games-by-users",
                    &self.lichess.anonymous(UsageKind::Watch),
                )
                .query(&[("withCurrentGames", "true")])
                .text(names.join(","))
                .lane(Lane::Live)
                .cancel(token)
                .follow(
                    || {
                        reopening.opened();
                        lock(games).clear();
                        self.emit(session, token, None, None);
                    },
                    |line| {
                        let raw: Value = serde_json::from_str(line).map_err(|cause| {
                            CoreError::caused_by(
                                kchess_contracts::said::LICHESS_SENT_AN_UNREADABLE_GAME_RECORD,
                                cause,
                            )
                        })?;
                        let Some(game) = streamed_game(&raw) else {
                            return Ok(());
                        };
                        {
                            let mut games = lock(games);
                            games.retain(|known| known.id != game.id);
                            if !game.finished {
                                games.push(game);
                            }
                        }
                        self.emit(session, token, None, None);
                        Ok(())
                    },
                )
                .await;
            match followed {
                Ok(Followed::Stalled) if !token.is_cancelled() => {}
                Err(cause) => {
                    let lost = |said: Option<&Said>| {
                        if said.is_some() {
                            self.tell(session, token, |update| update.reconnecting = said.cloned());
                        }
                    };
                    if !reopening.after(&cause, lost).await {
                        return Err(cause);
                    }
                }
                other => return other.and_then(Followed::ended),
            }
        }
    }

    async fn boards_stream(
        &self,
        session: u64,
        token: &CancellationToken,
        games: &Mutex<Vec<LiveGame>>,
        boards: &Boards,
    ) -> CoreResult<()> {
        let path = format!("/api/stream/games/{}", path_segment(&boards.stream_id));
        let mut reopening = Reopening::new(&self.host, token);
        let mut told = false;
        loop {
            let ids = lock(&boards.ids).join(",");
            let followed = self
                .lichess
                .client()
                .post(&path, &self.lichess.anonymous(UsageKind::Watch))
                .text(ids)
                .lane(Lane::Live)
                .cancel(token)
                .follow(
                    || {
                        reopening.opened();
                        boards.opened.send_replace(true);
                        if std::mem::take(&mut told) {
                            self.emit(session, token, None, None);
                        }
                    },
                    |line| {
                        let raw: Value = serde_json::from_str(line).map_err(|cause| {
                            CoreError::caused_by(
                                kchess_contracts::said::LICHESS_SENT_AN_UNREADABLE_GAME_RECORD,
                                cause,
                            )
                        })?;
                        let Some(game) = streamed_game(&raw) else {
                            return Ok(());
                        };
                        merge(&mut lock(games), game, false);
                        self.emit(session, token, None, None);
                        boards.changed.notify_one();
                        Ok(())
                    },
                )
                .await;
            boards.opened.send_replace(false);
            match followed {
                Ok(Followed::Stalled) if !token.is_cancelled() => {}
                Err(cause) => {
                    let lost = |said: Option<&Said>| {
                        if said.is_some() {
                            told = true;
                            self.tell(session, token, |update| update.reconnecting = said.cloned());
                        }
                    };
                    if !reopening.after(&cause, lost).await {
                        return Err(cause);
                    }
                }
                other => return other.and_then(Followed::ended),
            }
        }
    }

    async fn read_boards(
        &self,
        session: u64,
        token: &CancellationToken,
        games: &Mutex<Vec<LiveGame>>,
        boards: &Boards,
    ) {
        let mut opened = boards.opened.subscribe();
        loop {
            let ids = lock(&boards.ids).clone();
            let read = self
                .lichess
                .client()
                .post(
                    "/api/games/export/_ids",
                    &self.lichess.anonymous(UsageKind::Watch),
                )
                .query(&[
                    ("moves", "true"),
                    ("tags", "false"),
                    ("clocks", "false"),
                    ("evals", "false"),
                    ("opening", "false"),
                ])
                .text(ids.join(","))
                .lane(Lane::Export)
                .cancel(token)
                .records("game", MOST_BOARDS, |raw: Value| live_game(&raw))
                .await;
            if token.is_cancelled() {
                return;
            }
            match read {
                Ok(read) => {
                    {
                        let mut games = lock(games);
                        for game in read {
                            merge(&mut games, game, true);
                        }
                    }
                    self.emit(session, token, None, None);
                }
                Err(cause) => self.host.log(
                    Level::Debug,
                    "spectate",
                    &format!("Boards' positions failed: {}", cause.message),
                ),
            }
            let playing = lock(games).iter().any(|game| !game.finished)
                || lock(games).len() < lock(&boards.ids).len();
            tokio::select! {
                () = boards.changed.notified() => {}
                () = tokio::time::sleep(self.refresh), if playing => {}
                () = token.cancelled() => return,
            }
            tokio::select! {
                _ = opened.wait_for(|open| *open) => {}
                () = token.cancelled() => return,
            }
        }
    }
}

fn dedupe(ids: Vec<String>) -> Vec<String> {
    let mut kept: Vec<String> = Vec::with_capacity(ids.len());
    for id in ids {
        if !kept.contains(&id) {
            kept.push(id);
        }
    }
    kept
}

fn merge(games: &mut Vec<LiveGame>, game: LiveGame, exported: bool) {
    match games.iter_mut().find(|known| known.id == game.id) {
        None => games.push(game),
        Some(known) if exported => {
            let finished = known.finished;
            let (status, winner) = (known.status.clone(), known.winner);
            *known = game;
            if finished && !known.finished {
                known.finished = true;
                known.status = status;
                known.winner = winner;
            }
        }
        Some(known) => {
            known.finished = game.finished;
            known.status = game.status;
            known.winner = game.winner;
            known.white.rating = game.white.rating.or(known.white.rating);
            known.black.rating = game.black.rating.or(known.black.rating);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn game(id: &str, finished: bool) -> LiveGame {
        LiveGame {
            id: id.into(),
            white: Default::default(),
            black: Default::default(),
            variant: kchess_domain::variant::Variant::Standard.into(),
            speed: None,
            finished,
            status: Some(if finished { "mate" } else { "started" }.into()),
            winner: None,
            fen: None,
            last_move: None,
        }
    }

    #[test]
    fn an_older_export_does_not_restart_a_game_the_stream_saw_end() {
        let mut games = vec![game("a", false)];
        merge(&mut games, game("a", true), false);
        let mut exported = game("a", false);
        exported.fen = Some("8/8/8/8/8/8/8/K6k w - - 0 1".into());
        merge(&mut games, exported, true);
        assert!(games[0].finished);
        assert_eq!(
            games[0].status.as_ref().map(|status| status.as_str()),
            Some("mate")
        );
        assert!(games[0].fen.is_some(), "the position is still taken");
    }
}
