mod records;
mod rounds;

use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use serde::Deserialize;
use serde_json::Value;
use tokio::sync::Notify;
use tokio::time::Instant;
use tokio_util::sync::CancellationToken;

use super::feed::{Players, RawPlayer, fen_ply, player_of, playing, position_key, uci_or_none};
use super::{
    BroadcastUpdate, LineUpTiming, PAST_GAMES, TvGame, TvMoves, TvPastGame, WatchFrame, WatchSink,
    WatchState, WatchTarget, WatchTargetFields, display_fen, parse_game_details, parse_tv_game,
    tv_moves, tv_moves_since,
};
use crate::host::Level;
use crate::lichess::accounts::{Lichess, path_segment};
use crate::lichess::client::{Auth, Lane};
use crate::lichess::decode::{Loose, Object, object, read};
use crate::lichess::stream::{Followed, Reopening, connection_dropped};
use kchess_contracts::error::{CoreError, Result as CoreResult};
use kchess_contracts::said::Said;
use kchess_contracts::types::{Named, UsageKind, WatchPhase, WatchSource};
use kchess_domain::color::Color;
use records::{Control, Featured, FeedMove, GameRecord, TvRecord};

const REPLAY_OVER_AFTER: Duration = Duration::from_secs(2);
const FEED_PANICKED: kchess_contracts::said::Said =
    kchess_contracts::said::THE_FEED_STOPPED_AFTER_AN_INTERNAL_ERROR;

const UNPLAYABLE: kchess_contracts::said::Said =
    kchess_contracts::said::KCHESS_DOES_NOT_PLAY_THIS_VARIANT;

#[derive(Default)]
struct TvLive {
    current: Option<WatchFrame>,
    follow: Option<Arc<TvFollow>>,
    away: bool,
}

#[derive(Default)]
struct TvFollow {
    track: Mutex<TvTrack>,
    moved: Notify,
}

#[derive(Default)]
struct TvTrack {
    feed: Vec<String>,
    raw: Vec<String>,
    live: Vec<Option<String>>,
    lining_up: bool,
    unplayable: bool,
}

struct Lined {
    seen: usize,
    moves: TvMoves,
}

impl Lined {
    fn caught_up(self, track: &TvTrack) -> TvMoves {
        tv_moves_since(self.moves, self.seen, &track.raw, &track.live)
    }
}

struct Reached {
    ply: u32,
    at: Instant,
    replaying: bool,
    replayed_at: Option<Instant>,
}

impl Reached {
    fn now(ply: u32) -> Reached {
        Reached {
            ply,
            at: Instant::now(),
            replaying: false,
            replayed_at: None,
        }
    }

    fn replayed(
        reached: &mut Option<Reached>,
        ply: Option<u32>,
        frame: &mut WatchFrame,
        shown: &str,
    ) -> bool {
        if let Some(known) = reached.as_mut() {
            let live = known
                .replayed_at
                .is_some_and(|at| at.elapsed() >= REPLAY_OVER_AFTER);
            if known.replaying && !live && ply.is_some_and(|ply| ply < known.ply) {
                known.replayed_at = Some(Instant::now());
                return true;
            }
            known.replaying = false;
            if ply == Some(known.ply) && frame.fen == shown {
                known.run_down(frame);
                return false;
            }
        }
        *reached = ply.map(Reached::now);
        false
    }

    fn run_down(&self, frame: &mut WatchFrame) {
        let clock = match kchess_domain::rules::fen_turn(&frame.fen) {
            Color::White => &mut frame.white_clock,
            Color::Black => &mut frame.black_clock,
        };
        if let Some(left) = clock.as_mut().filter(|_| frame.last_move.is_some()) {
            *left = (*left - self.at.elapsed().as_secs_f64()).max(0.);
        }
    }
}

struct Inner {
    lichess: Arc<Lichess>,
    sink: Arc<dyn WatchSink>,
    timing: LineUpTiming,
    control: Mutex<Control>,
}

use crate::tasks::lock;

#[derive(Clone)]
pub struct Spectator {
    inner: Arc<Inner>,
}

impl Spectator {
    pub fn new(lichess: Arc<Lichess>, sink: Arc<dyn WatchSink>) -> Spectator {
        Spectator::with_timing(lichess, sink, LineUpTiming::default())
    }

    #[doc(hidden)]
    pub fn with_timing(
        lichess: Arc<Lichess>,
        sink: Arc<dyn WatchSink>,
        timing: LineUpTiming,
    ) -> Spectator {
        Spectator {
            inner: Arc::new(Inner {
                lichess,
                sink,
                timing,
                control: Mutex::new(Control::default()),
            }),
        }
    }

    #[doc(hidden)]
    pub fn stop(&self) {
        self.inner.stop();
    }

    #[doc(hidden)]
    pub fn stop_session(&self, session: u64) {
        let mut control = lock(&self.inner.control);
        if control.session != session {
            return;
        }
        control.session += 1;
        if let Some(running) = control.cancel.take() {
            running.cancel();
        }
    }

    pub fn watch(&self, target: WatchTarget) -> u64 {
        let (session, token) = self.inner.begin();
        let inner = Arc::clone(&self.inner);
        crate::tasks::spawn(async move {
            inner.report(session, &token, WatchPhase::Connecting, None);
            let followed = async {
                match &*target {
                    WatchTargetFields::Channel(channel) => inner
                        .follow_tv(channel, session, &token)
                        .await
                        .map(|()| false),
                    WatchTargetFields::Game(id) => inner.follow_game(id, session, &token).await,
                }
            };
            let label = match &*target {
                WatchTargetFields::Channel(channel) | WatchTargetFields::Game(channel) => channel,
            };
            let what = format!("Watch failed: {label}");
            match inner.outcome(&token, &what, followed).await {
                None => {}
                Some(Ok(true)) => inner.report(session, &token, WatchPhase::Ended, None),
                Some(Ok(false)) => inner.report(
                    session,
                    &token,
                    WatchPhase::Ended,
                    Some(&kchess_contracts::said::THE_FEED_ENDED_TRY_AGAIN),
                ),
                Some(Err(cause)) => {
                    let kind = cause
                        .kind
                        .unwrap_or(kchess_contracts::error::ErrorKind::Unavailable);
                    let message = said_or(cause, kchess_contracts::said::THE_FEED_DISCONNECTED);
                    inner.report_failure(session, &token, &message, kind);
                }
            }
        });
        session
    }

    pub fn watch_round(&self, round_id: &str) -> u64 {
        let path = format!("/api/stream/broadcast/round/{}.pgn", path_segment(round_id));
        self.watch_pgn(path, round_id, true)
    }

    pub fn watch_tour(&self, tour_id: &str, group_id: Option<&str>) -> u64 {
        let (path, id) = match group_id {
            Some(group) => (
                format!("/api/stream/broadcast/group/{}.pgn", path_segment(group)),
                group,
            ),
            None => (
                format!("/api/stream/broadcast/tour/{}.pgn", path_segment(tour_id)),
                tour_id,
            ),
        };
        self.watch_pgn(path, id, false)
    }

    fn watch_pgn(&self, path: String, id: &str, one_round: bool) -> u64 {
        let (session, token) = self.inner.begin();
        let inner = Arc::clone(&self.inner);
        let id = id.to_string();
        crate::tasks::spawn(async move {
            let followed = inner.follow_pgn(&path, &id, one_round, session, &token);
            let what = format!("Broadcast feed failed: {id}");
            let Some(outcome) = inner.outcome(&token, &what, followed).await else {
                return;
            };
            if !token.is_cancelled() {
                inner.sink.broadcast(BroadcastUpdate {
                    session,
                    round_id: id.clone(),
                    games: Vec::new(),
                    ended: Some(true),
                    error: outcome.err().map(|cause| {
                        said_or(cause, kchess_contracts::said::THE_BROADCAST_FEED_STOPPED)
                    }),
                    reconnecting: None,
                });
            }
        });
        session
    }
}

fn said_or(
    cause: CoreError,
    fallback: kchess_contracts::said::Said,
) -> kchess_contracts::said::Said {
    if cause.message.is_empty() {
        fallback
    } else {
        cause.said
    }
}

impl Inner {
    async fn outcome<T>(
        &self,
        token: &CancellationToken,
        what: &str,
        followed: impl std::future::Future<Output = CoreResult<T>>,
    ) -> Option<CoreResult<T>> {
        let result = crate::tasks::caught(followed)
            .await
            .unwrap_or_else(|_| Err(CoreError::new(FEED_PANICKED)));
        match result {
            Err(_) if token.is_cancelled() => None,
            Err(cause) => {
                self.host_log(Level::Warn, &format!("{what} {}", cause.message));
                Some(Err(cause))
            }
            done => Some(done),
        }
    }

    fn watcher(&self) -> Auth {
        self.lichess.anonymous(UsageKind::Watch)
    }

    fn begin(&self) -> (u64, CancellationToken) {
        let mut control = lock(&self.control);
        if let Some(previous) = control.cancel.take() {
            previous.cancel();
        }
        control.session += 1;
        let token = CancellationToken::new();
        control.cancel = Some(token.clone());
        (control.session, token)
    }

    fn stop(&self) {
        let mut control = lock(&self.control);
        control.session += 1;
        if let Some(running) = control.cancel.take() {
            running.cancel();
        }
    }

    fn host_log(&self, level: Level, message: &str) {
        self.lichess.host().log(level, "spectate", message);
    }

    fn report(
        &self,
        session: u64,
        token: &CancellationToken,
        phase: WatchPhase,
        message: Option<&kchess_contracts::said::Said>,
    ) {
        if !token.is_cancelled() {
            self.sink.state(WatchState {
                session,
                phase,
                message: message.cloned(),
                kind: None,
            });
        }
    }

    fn report_failure(
        &self,
        session: u64,
        token: &CancellationToken,
        message: &kchess_contracts::said::Said,
        kind: kchess_contracts::error::ErrorKind,
    ) {
        if !token.is_cancelled() {
            self.sink.state(WatchState {
                session,
                phase: WatchPhase::Error,
                message: Some(message.clone()),
                kind: Some(kind),
            });
        }
    }

    fn previous_of(&self, channel: &str) -> Option<Vec<TvPastGame>> {
        lock(&self.control).past.get(channel).cloned()
    }

    fn emit_tv(&self, channel: &str, mut frame: WatchFrame) {
        frame.previous = self.previous_of(channel);
        self.sink.frame(frame);
    }

    async fn follow_tv(
        self: &Arc<Self>,
        channel: &str,
        session: u64,
        token: &CancellationToken,
    ) -> CoreResult<()> {
        let path = if channel == kchess_contracts::types::FEATURED_CHANNEL {
            "/api/tv/feed".to_string()
        } else {
            format!("/api/tv/{}/feed", path_segment(channel))
        };
        let live = Arc::new(Mutex::new(TvLive::default()));
        let mut reopening = Reopening::new(self.lichess.host(), token);
        loop {
            let followed = self
                .lichess
                .client()
                .get(&path, &self.watcher())
                .lane(Lane::Live)
                .cancel(token)
                .follow(
                    || reopening.opened(),
                    |line| {
                        if token.is_cancelled() {
                            return Ok(());
                        }
                        self.handle_tv_line(channel, session, token, &live, line)
                    },
                )
                .await;
            let followed = match followed {
                Ok(Followed::Ended) => Err(connection_dropped()),
                other => other,
            };
            match followed {
                Ok(Followed::Stalled) if !token.is_cancelled() => {}
                Err(cause) => {
                    lock(&live).away = true;
                    let lost = |said: Option<&Said>| {
                        self.report(session, token, WatchPhase::Connecting, said)
                    };
                    if !reopening.after(&cause, lost).await {
                        return Err(cause);
                    }
                }
                other => return other.and_then(Followed::ended),
            }
        }
    }

    fn handle_tv_line(
        self: &Arc<Self>,
        channel: &str,
        session: u64,
        token: &CancellationToken,
        live: &Arc<Mutex<TvLive>>,
        line: &str,
    ) -> CoreResult<()> {
        let message: Value = serde_json::from_str(line).map_err(|cause| {
            CoreError::caused_by(
                kchess_contracts::said::LICHESS_SENT_AN_UNREADABLE_TV_RECORD,
                cause,
            )
        })?;
        match read::<TvRecord>(&message).unwrap_or(TvRecord::Other) {
            TvRecord::Featured(data) => {
                if let Some(game) = Featured::read(data) {
                    self.tv_featured(channel, session, token, live, game);
                }
                Ok(())
            }
            TvRecord::Fen(data) => {
                self.tv_move(channel, session, token, live, &data);
                Ok(())
            }
            TvRecord::Other => Ok(()),
        }
    }

    fn tv_featured(
        self: &Arc<Self>,
        channel: &str,
        session: u64,
        token: &CancellationToken,
        live: &Arc<Mutex<TvLive>>,
        game: Featured,
    ) {
        let game_id = game.game_id.clone();
        let mut state = lock(live);
        let was_away = std::mem::take(&mut state.away);
        if let (Some(mut frame), Some(follow)) = (state.current.clone(), state.follow.clone())
            && frame.game_id == game_id
        {
            let moved = game.go_on(&mut frame, &follow);
            let lined_up = frame.moves.is_some() && frame.moves_behind.is_none();
            state.current = Some(frame.clone());
            self.report_connected(session);
            self.emit_tv(channel, frame);
            drop(state);
            if moved || (was_away && !lined_up) {
                self.line_up(channel, live, &follow, &game_id, token);
            }
            return;
        }
        if let Some(previous) = state.current.as_ref()
            && previous.game_id != game_id
        {
            let previous = previous.clone();
            self.remember(channel, &previous, token);
        }
        let frame = game.first_frame(session, channel);
        let follow = Arc::new(TvFollow::default());
        {
            let mut track = lock(&follow.track);
            track.feed.push(position_key(&game.fen));
            track.raw.push(game.raw);
        }
        state.current = Some(frame.clone());
        state.follow = Some(Arc::clone(&follow));
        self.report_connected(session);
        self.emit_tv(channel, frame);
        drop(state);
        self.line_up(channel, live, &follow, &game_id, token);
    }

    fn tv_move(
        self: &Arc<Self>,
        channel: &str,
        session: u64,
        token: &CancellationToken,
        live: &Arc<Mutex<TvLive>>,
        data: &FeedMove,
    ) {
        let Some(fen) = display_fen(data.fen.0.as_deref().unwrap_or("")) else {
            return;
        };
        let raw = data.fen.0.clone().unwrap_or_default();
        let last_move = uci_or_none(data.lm.0.as_deref());
        let mut state = lock(live);
        let (Some(current), Some(follow)) = (state.current.clone(), state.follow.clone()) else {
            return;
        };
        {
            let mut track = lock(&follow.track);
            track.feed.push(position_key(&fen));
            track.raw.push(raw);
            track.live.push(last_move.clone());
        }
        let behind = current.moves_behind.unwrap_or(0);
        let (moves, moves_behind) = match (current.moves.clone(), last_move.as_ref()) {
            (Some(mut moves), Some(last)) if behind == 0 => {
                moves.push(last.clone());
                (Some(moves), None)
            }
            (Some(moves), _) => (Some(moves), Some(behind + 1)),
            (None, _) => (None, None),
        };
        let frame = WatchFrame {
            fen,
            last_move: last_move.clone(),
            white_clock: data.wc.0.or(current.white_clock),
            black_clock: data.bc.0.or(current.black_clock),
            moves,
            moves_behind,
            ..current
        };
        let game_id = frame.game_id.clone();
        let lined_up = frame.moves.is_some() && frame.moves_behind.is_none();
        state.current = Some(frame.clone());
        self.report_connected(session);
        self.emit_tv(channel, frame);
        drop(state);
        if !lined_up {
            self.line_up(channel, live, &follow, &game_id, token);
        }
    }

    fn report_connected(&self, session: u64) {
        self.sink.state(WatchState {
            session,
            phase: WatchPhase::Connected,
            message: None,
            kind: None,
        });
    }

    fn line_up(
        self: &Arc<Self>,
        channel: &str,
        live: &Arc<Mutex<TvLive>>,
        follow: &Arc<TvFollow>,
        game_id: &str,
        token: &CancellationToken,
    ) {
        {
            let mut track = lock(&follow.track);
            if track.unplayable {
                return;
            }
            if track.lining_up {
                drop(track);
                follow.moved.notify_one();
                return;
            }
            track.lining_up = true;
        }
        let inner = Arc::clone(self);
        let (live, follow, token) = (Arc::clone(live), Arc::clone(follow), token.clone());
        let (channel, game_id) = (channel.to_string(), game_id.to_string());
        crate::tasks::spawn(async move {
            inner
                .lining_up(&channel, &live, &follow, &game_id, &token)
                .await;
        });
    }

    async fn lining_up(
        self: &Arc<Self>,
        channel: &str,
        live: &Arc<Mutex<TvLive>>,
        follow: &Arc<TvFollow>,
        game_id: &str,
        token: &CancellationToken,
    ) {
        let mut left = self.timing.attempts;
        let mut unanswered = 0;
        loop {
            if token.is_cancelled() {
                return;
            }
            let seen = lock(&follow.track).feed.len();
            let fetched = self.fetch_tv_game(game_id, token).await;
            if token.is_cancelled() {
                return;
            }
            if let Err(cause) = &fetched {
                self.lichess.host().log(
                    Level::Debug,
                    "spectate",
                    &format!("TV lineup fetch failed: {game_id} {}", cause.message),
                );
            }
            let lined = match &fetched {
                Ok(game) => self.line_up_export(game, follow).await,
                Err(_) => None,
            };
            if token.is_cancelled() {
                return;
            }
            let transient = fetched.as_ref().is_err_and(CoreError::is_transient);
            unanswered = if transient { unanswered + 1 } else { 0 };
            if unanswered != 1 && self.apply_line_up(channel, live, follow, game_id, fetched, lined)
            {
                return;
            }
            {
                let mut track = lock(&follow.track);
                if track.feed.len() == seen {
                    left = left.saturating_sub(1);
                    if left == 0 {
                        track.lining_up = false;
                        return;
                    }
                } else {
                    left = self.timing.attempts;
                }
            }
            tokio::select! {
                () = tokio::time::sleep(self.timing.delay) => {}
                () = follow.moved.notified() => {}
                () = token.cancelled() => {}
            }
        }
    }

    async fn line_up_export(&self, game: &TvGame, follow: &TvFollow) -> Option<Lined> {
        let setup = game.setup.clone()?;
        let san = game.san.clone();
        let (feed, raw, live) = {
            let track = lock(&follow.track);
            (track.feed.clone(), track.raw.clone(), track.live.clone())
        };
        let seen = feed.len();
        let moves = tokio::task::spawn_blocking(move || tv_moves(&setup, &san, &feed, &raw, &live))
            .await
            .unwrap_or(TvMoves::Unknown);
        Some(Lined { seen, moves })
    }

    fn apply_line_up(
        &self,
        channel: &str,
        live: &Arc<Mutex<TvLive>>,
        follow: &TvFollow,
        game_id: &str,
        fetched: CoreResult<TvGame>,
        lined: Option<Lined>,
    ) -> bool {
        let mut state = lock(live);
        let away = state.away;
        let Some(current) = state.current.as_mut() else {
            return true;
        };
        if current.game_id != game_id {
            return true;
        }
        let before = current.clone();
        let mut track = lock(&follow.track);
        let done = match fetched {
            Err(_) if away => false,
            Err(cause) => {
                current.moves_error = Some(said_or(
                    cause,
                    kchess_contracts::said::LICHESS_DID_NOT_SEND_THE_MOVES,
                ));
                false
            }
            Ok(game) => {
                current.moves_error = None;
                current.rated = game.details.rated;
                current.speed = game.details.speed.clone();
                current.clock = game.details.clock;
                match &game.setup {
                    None => {
                        track.unplayable = true;
                        current.moves_error = Some(UNPLAYABLE);
                        true
                    }
                    Some(setup) => {
                        current.variant = Named::Known(setup.variant);
                        let moves = lined.map_or(TvMoves::Unknown, |lined| lined.caught_up(&track));
                        let (moves, behind) = match moves {
                            TvMoves::Lined(moves) => (Some(moves), None),
                            TvMoves::Behind(moves, behind) => (Some(moves), Some(behind)),
                            TvMoves::Unknown => (None, None),
                        };
                        let lined_up = moves.is_some() && behind.is_none();
                        let known = |moves: &Option<Vec<String>>, behind: Option<u32>| {
                            moves.as_ref().map(|moves| (moves.len(), behind.is_none()))
                        };
                        if moves.is_some()
                            && known(&moves, behind) > known(&current.moves, current.moves_behind)
                        {
                            current.start_fen = Some(setup.fen.clone());
                            current.moves = moves;
                            current.moves_behind = behind;
                        }
                        lined_up
                    }
                }
            }
        };
        if done {
            track.lining_up = false;
        }
        drop(track);
        if *current != before && !away {
            let frame = current.clone();
            self.emit_tv(channel, frame);
        }
        done
    }

    async fn fetch_tv_game(&self, id: &str, token: &CancellationToken) -> CoreResult<TvGame> {
        let query = [
            ("moves", "true".to_string()),
            ("tags", "false".to_string()),
            ("clocks", "false".to_string()),
            ("evals", "false".to_string()),
            ("opening", "false".to_string()),
        ];
        let text = self
            .lichess
            .client()
            .post("/api/games/export/_ids", &self.watcher())
            .query(&query)
            .accept("application/x-ndjson")
            .text(id)
            .cancel(token)
            .read_text(None)
            .await?;
        let line = text
            .lines()
            .find(|line| !line.trim().is_empty())
            .ok_or_else(|| CoreError::new(kchess_contracts::said::LICHESS_HAS_NO_SUCH_GAME))?;
        let raw: Value = serde_json::from_str(line).map_err(|cause| {
            CoreError::caused_by(
                kchess_contracts::said::LICHESS_SENT_AN_UNREADABLE_GAME_RECORD,
                cause,
            )
        })?;
        Ok(parse_tv_game(&raw))
    }

    fn remember(self: &Arc<Self>, channel: &str, frame: &WatchFrame, token: &CancellationToken) {
        let entry = TvPastGame {
            game_id: frame.game_id.clone(),
            white: frame.white.clone(),
            black: frame.black.clone(),
            fen: frame.fen.clone(),
            last_move: frame.last_move.clone(),
            orientation: frame.orientation,
            status: None,
            winner: None,
        };
        {
            let mut control = lock(&self.control);
            let mut list = vec![entry.clone()];
            list.extend(
                control
                    .past
                    .get(channel)
                    .map(Vec::as_slice)
                    .unwrap_or(&[])
                    .iter()
                    .filter(|game| game.game_id != entry.game_id)
                    .cloned(),
            );
            list.truncate(PAST_GAMES);
            control.past.insert(channel.to_string(), list);
        }
        let inner = Arc::clone(self);
        let channel = channel.to_string();
        let token = token.clone();
        crate::tasks::spawn(async move {
            let result = inner.fetch_tv_game(&entry.game_id, &token).await;
            match result {
                Ok(game) => {
                    let mut control = lock(&inner.control);
                    if let Some(list) = control.past.get_mut(&channel)
                        && let Some(stored) = list
                            .iter_mut()
                            .find(|stored| stored.game_id == entry.game_id)
                    {
                        stored.status = game.status;
                        stored.winner = game.winner;
                    }
                }
                Err(cause) => inner.lichess.host().log(
                    Level::Debug,
                    "spectate",
                    &format!(
                        "Past game fetch failed: {} {}",
                        entry.game_id, cause.message
                    ),
                ),
            }
        });
    }

    async fn follow_game(
        &self,
        id: &str,
        session: u64,
        token: &CancellationToken,
    ) -> CoreResult<bool> {
        let path = format!("/api/stream/game/{}", path_segment(id));
        let mut current: Option<WatchFrame> = None;
        let mut reached: Option<Reached> = None;
        let mut reopening = Reopening::new(self.lichess.host(), token);
        loop {
            let followed = self
                .follow_game_once(
                    &path,
                    session,
                    token,
                    &mut current,
                    &mut reached,
                    &mut reopening,
                )
                .await;
            match followed {
                Ok(Followed::Stalled) if !token.is_cancelled() => {}
                Err(_) if current.as_ref().is_some_and(|frame| frame.finished) => return Ok(true),
                Err(cause) => {
                    let lost = |said: Option<&Said>| {
                        self.report(session, token, WatchPhase::Connecting, said)
                    };
                    if !reopening.after(&cause, lost).await {
                        return Err(cause);
                    }
                }
                other => {
                    return other
                        .and_then(Followed::ended)
                        .map(|()| current.is_some_and(|frame| frame.finished));
                }
            }
        }
    }

    async fn follow_game_once(
        &self,
        path: &str,
        session: u64,
        token: &CancellationToken,
        current: &mut Option<WatchFrame>,
        reached: &mut Option<Reached>,
        reopening: &mut Reopening<'_>,
    ) -> CoreResult<Followed> {
        if let Some(reached) = reached.as_mut() {
            reached.replaying = true;
            reached.replayed_at = None;
        }
        self.lichess
            .client()
            .get(path, &self.watcher())
            .lane(Lane::Live)
            .cancel(token)
            .follow(
                || reopening.opened(),
                |line| {
                    if token.is_cancelled() {
                        return Ok(());
                    }
                    let (data, record) = game_record(line)?;
                    let fen = display_fen(record.fen.0.as_deref().unwrap_or(""));
                    if let Some(id) = record.id.0.as_deref() {
                        let game_id = kchess_domain::js::slice_utf16(id, 12).to_string();
                        let reached = current
                            .as_ref()
                            .filter(|frame| fen.is_none() && frame.game_id == game_id);
                        let last_move = uci_or_none(record.last_move.0.as_deref())
                            .or_else(|| reached.and_then(|frame| frame.last_move.clone()));
                        let Some(fen) = fen
                            .or_else(|| reached.map(|frame| frame.fen.clone()))
                            .or_else(|| display_fen(record.initial_fen.0.as_deref()?))
                            .or_else(|| display_fen(kchess_domain::rules::INITIAL_FEN))
                        else {
                            return Ok(());
                        };
                        let status = record
                            .status
                            .0
                            .and_then(|status| status.name.0)
                            .map(Named::from);
                        let players = record.players.0.unwrap_or_default();
                        let winner = record
                            .winner
                            .0
                            .as_deref()
                            .and_then(kchess_domain::color::from_name);
                        let finished = status.as_ref().is_some_and(|status| !playing(status));
                        let details = parse_game_details(&data);
                        *current = Some(WatchFrame {
                            session,
                            source: WatchSource::Game,
                            channel: None,
                            game_id,
                            white: player_of(&players.white),
                            black: player_of(&players.black),
                            orientation: current.as_ref().map_or(Color::White, |c| c.orientation),
                            fen,
                            last_move,
                            white_clock: current.as_ref().and_then(|c| c.white_clock),
                            black_clock: current.as_ref().and_then(|c| c.black_clock),
                            variant: {
                                let key = record.variant.0.and_then(|variant| variant.key.0);
                                kchess_domain::variant::Variant::from_lichess(key.as_deref())
                                    .map_or_else(
                                        || Named::from(key.unwrap_or_default()),
                                        Named::Known,
                                    )
                            },
                            speed: details.speed,
                            rated: details.rated,
                            clock: details.clock,
                            status,
                            winner,
                            finished,
                            start_fen: None,
                            moves: None,
                            moves_behind: None,
                            moves_error: None,
                            previous: None,
                        });
                    } else if let (Some(fen), Some(previous)) = (fen, current.as_ref()) {
                        let mut frame = WatchFrame {
                            fen,
                            last_move: uci_or_none(record.lm.0.as_deref()),
                            white_clock: record.wc.0.or(previous.white_clock),
                            black_clock: record.bc.0.or(previous.black_clock),
                            ..previous.clone()
                        };
                        let ply = record.fen.0.as_deref().and_then(fen_ply);
                        if Reached::replayed(reached, ply, &mut frame, &previous.fen) {
                            return Ok(());
                        }
                        *current = Some(frame);
                    }
                    if let Some(frame) = current.clone() {
                        self.report_connected(session);
                        self.sink.frame(frame);
                    }
                    Ok(())
                },
            )
            .await
    }
}

fn game_record(line: &str) -> CoreResult<(Value, GameRecord)> {
    let data: Value = serde_json::from_str(line).map_err(|cause| {
        CoreError::caused_by(
            kchess_contracts::said::LICHESS_SENT_AN_UNREADABLE_GAME_RECORD,
            cause,
        )
    })?;
    let record = read(&data).unwrap_or_default();
    Ok((data, record))
}
