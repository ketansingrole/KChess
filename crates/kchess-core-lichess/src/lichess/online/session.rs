use kchess_contracts::CoreEvent;
use kchess_contracts::said::{self, Said};
use kchess_domain::online_game::server::ServerEvent;
use kchess_readers::lichess::events::EventKind;
use std::sync::Arc;
use std::sync::{Mutex, MutexGuard};

use kchess_contracts::types::{OnlineConnection, OnlinePhase, Revised};
use serde_json::Value;
use tokio_util::sync::CancellationToken;

use super::super::accounts::Lichess;
use super::super::challenges::ChallengeInbox;
use super::super::client::{Auth, Lane as RequestLane};
use crate::host::Level;
use crate::lichess::stream::Backoff;
use crate::time::now_ms;
use kchess_contracts::error::{CoreError, ErrorKind, Result as CoreResult};
use kchess_contracts::types::UsageKind;
use kchess_core_base::retry::Retry;

use fresh::{Fresh, Opening};

use super::requests::{Emitter, Listen, StreamRequest};
use super::state::{
    ANNOUNCED_MAX, Handle, Inner, LOST_CONNECTION, LOST_STREAM, Lane, MAX_RECONNECTS,
    ONGOING_DEBOUNCE, OnlineSession, PLAYED_ELSEWHERE, SUPERSEDED_TIMES, SUPERSEDED_WITHIN, State,
    lock,
};

pub const RETRY: Retry = Retry {
    backoff: Backoff {
        first: std::time::Duration::from_secs(1),
        most: std::time::Duration::from_secs(60),
    },
    budget: std::time::Duration::from_secs(10 * 60),
};

pub const RECHECK: Retry = Retry {
    backoff: Backoff {
        first: std::time::Duration::from_secs(15),
        most: std::time::Duration::from_secs(5 * 60),
    },
    budget: std::time::Duration::MAX,
};

mod arenas;
mod fresh;
mod lobby;
mod watchers;
pub(crate) use watchers::AccountStream;
mod play;
mod sessions;
mod start;

struct StateUpdate<'a> {
    session: u64,
    account: &'a str,
    game_id: &'a str,
    lane: Lane,
    phase: OnlinePhase,
    message: Option<&'a Said>,
    kind: Option<ErrorKind>,
}

impl OnlineSession {
    pub(crate) fn new(lichess: Arc<Lichess>) -> OnlineSession {
        OnlineSession::with_backoff(lichess, Backoff::default())
    }

    #[doc(hidden)]
    pub fn with_backoff(lichess: Arc<Lichess>, backoff: Backoff) -> OnlineSession {
        let host = Arc::clone(lichess.host());
        let challenges = ChallengeInbox::new(Arc::clone(&host), Arc::new(now_ms));
        OnlineSession {
            inner: Arc::new(Inner {
                lichess,
                host,
                challenges,
                listing_challenges: Mutex::default(),
                state: Mutex::default(),
                backoff,
                state_hook: Mutex::new(None),
                state_hook_turn: Mutex::new(()),
                assistance_reported: Mutex::new(None),
                game: Mutex::new(kchess_domain::online_game::shared::Shared::new()),
            }),
        }
    }

    pub fn challenges(&self) -> &ChallengeInbox {
        &self.inner.challenges
    }

    fn st(&self) -> MutexGuard<'_, State> {
        lock(&self.inner.state)
    }

    fn emit(&self, event: CoreEvent) {
        let followed = super::game::follow(&mut lock(&self.inner.game), &event);
        self.inner.host.emit(event);
        if let Some(revised) = followed {
            self.inner
                .host
                .emit(CoreEvent::OnlineGameRevised(Box::new(revised)));
        }
    }

    fn log(&self, level: Level, message: String) {
        self.inner.host.log(level, "lichess", &message);
    }

    fn emit_error(&self, message: &Said) {
        self.emit(CoreEvent::OnlineError(message.clone()));
    }

    fn emit_state(
        &self,
        session: u64,
        account: &str,
        game_id: &str,
        phase: OnlinePhase,
        message: Option<&Said>,
    ) {
        self.emit_state_update(StateUpdate {
            session,
            account,
            game_id,
            lane: Lane::Game,
            phase,
            message,
            kind: None,
        });
    }

    fn emit_state_update(&self, update: StateUpdate<'_>) {
        let StateUpdate {
            session,
            account,
            game_id,
            lane,
            phase,
            message,
            kind,
        } = update;
        let payload = OnlineConnection {
            session: session.into(),
            account: account.to_string(),
            game_id: game_id.to_string(),
            lane,
            phase,
            message: message.cloned(),
            kind,
        };
        let live_game = super::state::reports_live_game(phase, game_id);
        self.run_state_hook(live_game);
        let revised = {
            let mut st = self.st();
            if lane == Lane::Game {
                st.game_reported = Some(payload.clone());
            }
            st.reported = Revised {
                revision: st.reported.revision + 1,
                value: Some(payload.clone()),
            };
            st.reported.clone()
        };
        self.emit(CoreEvent::OnlineState(payload));
        self.emit(CoreEvent::OnlineRevised(revised));
    }

    pub fn revised(&self) -> Revised<Option<OnlineConnection>> {
        self.st().reported.clone()
    }

    fn report(&self, cause: &CoreError, refused: Option<&Said>) {
        if cause.aborted {
            return;
        }
        match refused {
            Some(message) if cause.kind == Some(ErrorKind::Refused) => self.emit_error(message),
            _ => self.emit_error(&cause.said),
        }
    }

    async fn login(&self, account: &str) -> CoreResult<Option<Auth>> {
        let lichess = &self.inner.lichess;
        Ok(lichess.stored_login(account).await?.map(|token| {
            lichess
                .client()
                .counted(account, UsageKind::Play)
                .with_token(token)
        }))
    }

    fn next_handle(&self, st: &mut State) -> Handle {
        st.next_handle += 1;
        Handle {
            id: st.next_handle,
            token: CancellationToken::new(),
        }
    }

    async fn read_stream(
        &self,
        request: &StreamRequest,
        cancel: &CancellationToken,
        on_open: &mut (dyn FnMut() + Send),
        on_line: &mut (dyn FnMut(&str) -> CoreResult<()> + Send),
    ) -> CoreResult<()> {
        let mut built = self
            .inner
            .lichess
            .client()
            .request(request.method.clone(), &request.path, &request.auth)
            .lane(RequestLane::Live)
            .cancel(cancel)
            .heartbeats();
        if let Some(form) = &request.form {
            built = built.form(form);
        }
        if let Some(every) = request.keep_alive {
            built = built.kept_alive(every);
        }
        built.lines(on_open, on_line).await
    }

    fn listen_state(
        &self,
        options: &Listen,
        cancel: &CancellationToken,
        phase: OnlinePhase,
        message: Option<&Said>,
    ) {
        self.listen_report(options, cancel, phase, message, None);
    }

    fn listen_failed(
        &self,
        options: &Listen,
        cancel: &CancellationToken,
        phase: OnlinePhase,
        cause: &CoreError,
    ) {
        let kind = cause.kind.unwrap_or(ErrorKind::Unavailable);
        self.listen_report(options, cancel, phase, Some(&cause.said), Some(kind));
    }

    fn listen_report(
        &self,
        options: &Listen,
        cancel: &CancellationToken,
        phase: OnlinePhase,
        message: Option<&Said>,
        kind: Option<ErrorKind>,
    ) {
        if cancel.is_cancelled() {
            return;
        }
        if let Some(quiet) = &options.quiet {
            quiet(phase, message);
        } else if options.session == self.st().epoch {
            self.emit_state_update(StateUpdate {
                session: options.session,
                account: &options.account,
                game_id: &options.game_id,
                lane: options.lane,
                phase,
                message,
                kind,
            });
        }
    }

    fn listen_lost(&self, options: &Listen, cancel: &CancellationToken) {
        self.listen_state(
            options,
            cancel,
            OnlinePhase::Disconnected,
            Some(&LOST_STREAM),
        );
        if options.quiet.is_none() && !cancel.is_cancelled() {
            self.emit_error(&LOST_CONNECTION);
        }
    }

    async fn listen(
        &self,
        request: StreamRequest,
        cancel: CancellationToken,
        emit: Emitter,
        options: Listen,
    ) {
        let listened = crate::tasks::caught(self.listen_loop(&request, &cancel, &emit, &options));
        if listened.await.is_err() {
            self.listen_lost(&options, &cancel);
        }
    }

    async fn listen_loop(
        &self,
        request: &StreamRequest,
        cancel: &CancellationToken,
        emit: &Emitter,
        options: &Listen,
    ) {
        let mut failures: u32 = 0;
        let mut refusals: u32 = 0;
        let mut heard_at = tokio::time::Instant::now();
        let mut superseded: u32 = 0;
        let mut fresh = Fresh::new(&self.inner.host, options);
        self.listen_state(options, cancel, OnlinePhase::Connecting, None);
        while !cancel.is_cancelled() {
            let opened = tokio::time::Instant::now();
            let StreamRead {
                outcome,
                received,
                malformed,
            } = self
                .read_and_replace(request, cancel, emit, options, &mut fresh)
                .await;
            let ended_cleanly = outcome.is_ok();
            let network = outcome.as_ref().is_err_and(CoreError::is_transient);
            if let Err(cause) = outcome
                && self.stream_failed(options, cancel, &cause)
            {
                return;
            }
            if cancel.is_cancelled() || options.over() {
                return;
            }
            if !options.reconnect {
                self.listen_state(
                    options,
                    cancel,
                    OnlinePhase::Disconnected,
                    Some(&said::THE_SEEK_ENDED_TRY_AGAIN),
                );
                return;
            }
            superseded = if options.lane == Lane::Game
                && ended_cleanly
                && opened.elapsed() < SUPERSEDED_WITHIN
            {
                superseded + 1
            } else {
                0
            };
            if superseded >= SUPERSEDED_TIMES {
                self.log(
                    Level::Info,
                    format!(
                        "Lichess game stream taken by another device: {} {}",
                        options.account, options.game_id
                    ),
                );
                let cause = CoreError::new(PLAYED_ELSEWHERE).with_kind(ErrorKind::Elsewhere);
                self.listen_failed(options, cancel, OnlinePhase::Disconnected, &cause);
                return;
            }
            if received && !malformed {
                failures = 1;
                refusals = 0;
                heard_at = tokio::time::Instant::now();
            } else {
                failures += 1;
                refusals += u32::from(!network);
            }
            if refusals > MAX_RECONNECTS || heard_at.elapsed() > RETRY.budget {
                self.log(
                    Level::Warn,
                    format!(
                        "Lichess stream gave up reconnecting: {} {} failures={failures}",
                        options.account, options.game_id
                    ),
                );
                self.listen_lost(options, cancel);
                return;
            }
            self.listen_state(
                options,
                cancel,
                OnlinePhase::Reconnecting,
                Some(&said::CONNECTION_INTERRUPTED_RECONNECTING),
            );
            self.reconnect_wait(failures, network, cancel).await;
        }
    }

    async fn reconnect_wait(&self, failures: u32, network: bool, cancel: &CancellationToken) {
        let connectivity = self.inner.host.connectivity();
        if let Some(connectivity) = &connectivity {
            connectivity.watch(Arc::clone(&self.inner.host));
        }
        let returned = connectivity
            .as_ref()
            .filter(|_| network)
            .map(|connectivity| connectivity.back_online());
        let back_online = async move {
            match returned {
                Some(returned) => returned.await,
                None => std::future::pending().await,
            }
        };
        tokio::select! {
            _ = cancel.cancelled() => {}
            _ = tokio::time::sleep(self.inner.backoff.after(failures)) => {}
            () = back_online => {}
        }
    }

    async fn read_once(
        &self,
        request: &StreamRequest,
        cancel: &CancellationToken,
        emit: &Emitter,
        options: &Listen,
        opening: &Opening,
    ) -> StreamRead {
        let line_cancel = cancel.child_token();
        let mut line_error: Option<Said> = None;
        let mut on_open = || {
            opening.opened();
            if options.quiet.is_some() {
                if opening.replaces {
                    self.listen_state(options, cancel, OnlinePhase::Connecting, None);
                }
                self.listen_state(options, cancel, OnlinePhase::Connected, None);
            }
            if let Some(auth) = &options.challenges {
                self.list_challenges_later(&options.account, auth.clone());
            }
        };
        let mut on_line = |line: &str| -> CoreResult<()> {
            let told_already = opening.replaces && options.over();
            if cancel.is_cancelled() || line_error.is_some() || told_already {
                return Ok(());
            }
            opening.heard();
            if line.is_empty() {
                return Ok(());
            }
            let parsed = match serde_json::from_str::<Value>(line) {
                Ok(raw) => kchess_readers::lichess::events::validate(&raw),
                Err(_) => Err(said::LICHESS_SENT_AN_UNREADABLE_GAME_EVENT),
            };
            match parsed {
                Ok(Some(event)) => {
                    self.listen_state(options, cancel, OnlinePhase::Connected, None);
                    emit(event);
                }
                Ok(None) => {}
                Err(message) => {
                    line_error = Some(message);
                    line_cancel.cancel();
                }
            }
            Ok(())
        };
        let outcome = self
            .read_stream(request, &line_cancel, &mut on_open, &mut on_line)
            .await;
        let malformed = line_error.is_some();
        let outcome = match line_error.take() {
            Some(message) => Err(CoreError::new(message)),
            None => outcome,
        };
        StreamRead {
            outcome,
            received: opening.has_heard(),
            malformed,
        }
    }

    fn stream_failed(
        &self,
        options: &Listen,
        cancel: &CancellationToken,
        cause: &CoreError,
    ) -> bool {
        if cancel.is_cancelled() {
            return true;
        }
        self.log(
            Level::Debug,
            format!(
                "Stream failed: {} {} {}",
                options.account, options.game_id, cause.message
            ),
        );
        let permanent = matches!(
            cause.kind,
            Some(ErrorKind::Login | ErrorKind::Refused | ErrorKind::NotFound)
        );
        if options.reconnect && !permanent {
            return false;
        }
        let phase = if cause.kind == Some(ErrorKind::Login) {
            OnlinePhase::AuthRequired
        } else {
            OnlinePhase::Disconnected
        };
        self.listen_failed(options, cancel, phase, cause);
        if options.quiet.is_none() {
            self.report(cause, options.refused);
        }
        true
    }

    fn listen_options(&self, lane: Lane, reconnect: bool) -> Listen {
        let st = self.st();
        Listen {
            lane,
            reconnect,
            finished: None,
            quiet: None,
            session: st.epoch,
            account: st.current_account.clone(),
            game_id: st.lane_game(lane).to_string(),
            refused: None,
            challenges: None,
            look_again: None,
        }
    }

    fn events_request(auth: &Auth) -> StreamRequest {
        StreamRequest::get("/api/stream/event", auth)
            .kept_alive(crate::lichess::stream::EVENTS_KEEP_ALIVE)
    }

    fn start_event_stream(&self, auth: Auth, handle: Handle) {
        self.sync_streams();
        let account = self.st().current_account.clone();
        let mut options = self.listen_options(Lane::Events, true);
        options.challenges = Some(auth.clone());
        let this = self.clone();
        let request = Self::events_request(&auth);
        let cancel = handle.token.clone();
        let emit: Emitter = Arc::new(move |event| {
            this.on_event_stream(&account, &auth, &cancel, event);
        });
        let this = self.clone();
        let cancel = handle.token;
        crate::tasks::spawn(async move {
            this.listen(request, cancel, emit, options).await;
        });
    }

    fn on_event_stream(
        &self,
        account: &str,
        auth: &Auth,
        cancel: &CancellationToken,
        event: Value,
    ) {
        if cancel.is_cancelled() {
            return;
        }
        let kind = EventKind::of(&event);
        if kind.is_some_and(EventKind::is_challenge) {
            self.on_challenge(account, &event);
            return;
        }
        let read = ServerEvent::read(&event);
        if let ServerEvent::GameStart { game } = &read {
            let game = game.clone().unwrap_or_default();
            let game_id = game.game_id.clone().unwrap_or_default();
            self.challenge_became_game(&game_id);
            if !game.board_compatible() {
                self.started_elsewhere(&game_id, game.correspondence());
                self.ongoing_changed();
                return;
            }
            let correspondence = game.correspondence();
            let started = self.st().started(&game_id, correspondence);
            match started {
                super::state::Started::OnBoard => {}
                super::state::Started::ListedOnly => {
                    if !correspondence {
                        self.st().queued_game = game_id.clone();
                    }
                    self.started_elsewhere(&game_id, correspondence);
                    self.ongoing_changed();
                    return;
                }
                super::state::Started::Opens => {
                    self.st().pending_challenge = None;
                    self.begin_game(&game_id, auth);
                }
            }
            self.announce(&game_id, read);
            return;
        }
        if let ServerEvent::GameFinish { game } = &read {
            self.ongoing_changed();
            let game_id = game
                .as_ref()
                .and_then(|game| game.game_id.clone())
                .unwrap_or_default();
            self.finished_elsewhere(&game_id);
            {
                let mut st = self.st();
                if !st.concerns(&game_id) {
                    return;
                }
                st.end_live(&game_id);
                if st.protected_game == game_id {
                    st.protected_game.clear();
                }
            }
            self.refresh_assistance();
            self.open_queued();
        }
        self.emit(CoreEvent::OnlineEvent(read));
    }

    fn on_challenge(&self, account: &str, event: &Value) {
        if let Some(info) = self.inner.challenges.ingest(account, event) {
            self.emit(CoreEvent::ChallengeReceived(Box::new(info)));
        }
    }

    pub(super) fn challenge_became_game(&self, game_id: &str) {
        if !game_id.is_empty() {
            self.inner.challenges.remove(game_id);
        }
    }

    fn announce(&self, game_id: &str, event: ServerEvent) {
        {
            let mut st = self.st();
            if st.announced.iter().any(|known| known == game_id) {
                return;
            }
            st.announced.push(game_id.to_string());
            if st.announced.len() > ANNOUNCED_MAX {
                st.announced.remove(0);
            }
        }
        self.emit(CoreEvent::OnlineEvent(event));
    }

    fn ongoing_changed(&self) {
        let this = self.clone();
        let mut st = self.st();
        if let Some(timer) = st.ongoing_timer.take() {
            timer.abort();
        }
        st.ongoing_timer = Some(crate::tasks::spawn(async move {
            tokio::time::sleep(ONGOING_DEBOUNCE).await;
            this.emit(CoreEvent::OngoingChanged(()));
        }));
    }
}

struct StreamRead {
    outcome: CoreResult<()>,
    received: bool,
    malformed: bool,
}
