use kchess_contracts::CoreEvent;
use kchess_domain::online_game::server::ServerEvent;
use kchess_domain::perf::Speed;
use kchess_domain::records::challenge::is_game_id;
use kchess_domain::records::games::GameStatus;
use std::collections::{BTreeMap, HashSet};
use std::sync::Arc;

use crate::host::Level;
use std::sync::atomic::{AtomicBool, Ordering};
use tokio::time::Instant;

use kchess_contracts::types::{Assistance, OnlinePhase, UsageKind};
use serde::Deserialize;
use serde::de::IgnoredAny;
use serde_json::{Number, Value};

use crate::lichess::accounts::path_segment;
use crate::lichess::client::{Auth, Lane as RequestLane};
use crate::lichess::decode::{Loose, Object};
use crate::lichess::settle::{read_again, settle};
use kchess_contracts::error::{CoreError, ErrorKind, Result as CoreResult};

use crate::lichess::online::ongoing::NowPlaying;
use crate::lichess::online::requests::{Emitter, Listen, StreamRequest};
use crate::lichess::online::state::{
    ChatLine, Lane, LiveGame, OnlineAction, OnlineSession, PRESENCE_MAX, PRESENCE_TTL,
    PresenceReport, UserPresence,
};

const ADDED_SECONDS: u32 = 15;

#[derive(Default, Deserialize)]
struct GameFullRaw {
    #[serde(default, rename = "type")]
    kind: Loose<String>,
    #[serde(default)]
    state: Loose<GameStateRaw>,
}

#[derive(Deserialize)]
struct GameStateRaw {
    #[serde(default)]
    status: Loose<String>,
    #[serde(default)]
    moves: Loose<String>,
}

#[derive(Deserialize)]
struct ChatRaw {
    user: String,
    text: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct StatusRaw {
    id: String,
    #[serde(default)]
    playing_id: Loose<String>,
    #[serde(default)]
    online: Loose<bool>,
    #[serde(default)]
    playing: Loose<bool>,
    #[serde(default)]
    signal: Loose<Number>,
}

struct MoveInFlight<'a> {
    session: &'a OnlineSession,
}

impl<'a> MoveInFlight<'a> {
    fn claim(session: &'a OnlineSession) -> CoreResult<MoveInFlight<'a>> {
        let mut st = session.st();
        if st.move_in_flight {
            return Err(CoreError::new(
                kchess_contracts::said::A_MOVE_IS_ALREADY_BEING_SENT,
            ));
        }
        st.move_in_flight = true;
        Ok(MoveInFlight { session })
    }
}

impl Drop for MoveInFlight<'_> {
    fn drop(&mut self) {
        self.session.st().move_in_flight = false;
    }
}

impl LiveGame {
    fn reported(&mut self, moves: Option<&str>) {
        let Some(moves) = moves else {
            return;
        };
        let count = moves.split_whitespace().count() as u32;
        let previous = match (&self.state, &self.full) {
            (Some(ServerEvent::GameState(state)), _) => state.moves.as_deref(),
            (_, Some(ServerEvent::GameFull(full))) => {
                full.state.as_ref().and_then(|state| state.moves.as_deref())
            }
            _ => None,
        };
        if self.pending_ply != Some(count)
            || previous.is_some_and(|line| line.split_whitespace().ne(moves.split_whitespace()))
        {
            self.pending_ply = None;
            self.unconfirmed = false;
        }
        self.plies = Some(count);
    }
}

impl OnlineSession {
    pub(super) fn begin_game(&self, id: &str, auth: &Auth) {
        let look_again = tokio::sync::watch::Sender::new(());
        let asked_again = look_again.subscribe();
        let (handle, account, session) = {
            let mut st = self.st();
            if let Some(previous) = st.game_controller.take() {
                previous.token.cancel();
            }
            let handle = self.next_handle(&mut st);
            st.game_controller = Some(handle.clone());
            st.live = Some(LiveGame {
                id: id.to_string(),
                correspondence: false,
                plies: None,
                full: None,
                state: None,
                unconfirmed: false,
                pending_ply: None,
                look_again,
                recounted: tokio::sync::watch::Sender::new(None),
            });
            st.protected_game = id.to_string();
            st.protected_account = st.current_account.clone();
            st.elsewhere.remove(id);
            st.resume_attempt += 1;
            (handle, st.current_account.clone(), st.epoch)
        };
        let finished = Arc::new(AtomicBool::new(false));
        let this = self.clone();
        let (game_id, finished_for_emit) = (id.to_string(), Arc::clone(&finished));
        let handle_id = handle.id;
        let emit: Emitter = Arc::new(move |event: Value| {
            this.on_game_event(handle_id, &game_id, &finished_for_emit, event);
        });
        let options = Listen {
            lane: Lane::Game,
            reconnect: true,
            finished: Some(Arc::clone(&finished)),
            quiet: None,
            session,
            account,
            game_id: id.to_string(),
            refused: None,
            challenges: None,
            look_again: Some(asked_again),
        };
        let request =
            StreamRequest::get(format!("/api/board/game/stream/{}", path_segment(id)), auth)
                .kept_alive(crate::lichess::stream::EVENTS_KEEP_ALIVE);
        let this = self.clone();
        let game_id = id.to_string();
        let cancel = handle.token.clone();
        crate::tasks::spawn(async move {
            this.listen(request, cancel, emit, options).await;
            this.st()
                .stream_ended(&game_id, handle_id, finished.load(Ordering::SeqCst));
        });
    }

    fn on_game_event(&self, handle_id: u64, game_id: &str, finished: &AtomicBool, event: Value) {
        let event = ServerEvent::read(&event).for_game(game_id);
        let over = {
            let mut st = self.st();
            if !st
                .game_controller
                .as_ref()
                .is_some_and(|handle| handle.id == handle_id && !handle.token.is_cancelled())
            {
                return;
            }
            let status = match &event {
                ServerEvent::GameFull(full) => {
                    let correspondence = full
                        .speed
                        .as_ref()
                        .is_some_and(|speed| *speed == Speed::Correspondence);
                    let moves = full.state.as_ref().and_then(|state| state.moves.as_deref());
                    if let Some(game) = st.live.as_mut().filter(|game| game.id == game_id) {
                        game.correspondence = correspondence;
                        if game.unconfirmed && moves.is_some() {
                            game.pending_ply = None;
                            game.unconfirmed = false;
                        }
                        game.reported(moves);
                        game.recounted.send_replace(game.plies);
                        game.full = Some(event.clone());
                        game.state = None;
                    }
                    full.state.as_ref().and_then(|state| state.status.clone())
                }
                ServerEvent::GameState(state) => {
                    if let Some(game) = st.live.as_mut().filter(|game| game.id == game_id) {
                        game.reported(state.moves.as_deref());
                        game.state = Some(event.clone());
                    }
                    state.status.clone()
                }
                _ => None,
            };
            let over = status.is_some_and(|status| {
                !status.as_str().is_empty() && !status.known().is_some_and(GameStatus::in_progress)
            });
            if over {
                finished.store(true, Ordering::SeqCst);
                st.end_live(game_id);
                if st.protected_game == game_id {
                    st.protected_game.clear();
                }
            }
            over
        };
        if over {
            self.refresh_assistance();
            self.open_queued();
        }
        self.emit(CoreEvent::OnlineEvent(event));
    }

    #[doc(hidden)]
    pub fn set_state_hook(&self, hook: Arc<dyn Fn(bool, bool) + Send + Sync>) {
        *crate::tasks::lock(&self.inner.state_hook) = Some(hook);
    }

    pub(super) fn started_elsewhere(&self, id: &str, correspondence: bool) {
        if correspondence || id.is_empty() {
            return;
        }
        if self.st().started_elsewhere(id) {
            self.refresh_assistance();
        }
    }

    pub(super) fn open_queued(&self) {
        let (account, id) = {
            let mut st = self.st();
            let id = std::mem::take(&mut st.queued_game);
            let finished = st.finished.iter().any(|done| *done == id);
            if id.is_empty() || finished || st.live.is_some() {
                return;
            }
            (st.current_account.clone(), id)
        };
        let this = self.clone();
        crate::tasks::spawn(async move {
            if let Err(cause) = this.attach(&account, &id).await {
                if !cause.aborted {
                    this.log(
                        Level::Warn,
                        format!("Could not open game: {account} {id} {}", cause.message),
                    );
                    this.report(&cause, None);
                }
                this.ongoing_changed();
            }
        });
    }

    pub(super) fn finished_elsewhere(&self, id: &str) {
        if self.st().finished_elsewhere(id) {
            self.refresh_assistance();
        }
    }

    pub(super) fn refresh_assistance(&self) {
        self.run_state_hook(false);
    }

    pub(super) fn run_state_hook(&self, live_game: bool) {
        let hook = crate::tasks::lock(&self.inner.state_hook).clone();
        if let Some(hook) = hook {
            let _turn = crate::tasks::lock(&self.inner.state_hook_turn);
            hook(live_game, self.assistance_blocked());
        }
        self.report_assistance();
    }

    fn report_assistance(&self) {
        let mut reported = crate::tasks::lock(&self.inner.assistance_reported);
        let now = self.assistance();
        if *reported != Some(now) {
            *reported = Some(now);
            self.emit(CoreEvent::Assistance(now));
        }
    }

    pub fn publish_analysis(
        &self,
        connection: u64,
        mut update: kchess_contracts::types::AnalysisUpdate,
    ) {
        let reported = crate::tasks::lock(&self.inner.assistance_reported);
        if reported.is_some_and(|why| why != Assistance::Allowed) || self.assistance_blocked() {
            if !update.done {
                return;
            }
            update.lines.clear();
            update.depth = 0.;
            update.nps = None;
            update.error = None;
            update.reason = Some(kchess_contracts::types::AnalysisReason::Interrupted);
        }
        self.inner
            .host
            .emit_to(connection, CoreEvent::Analysis(update));
    }

    pub fn playing(&self) -> bool {
        let st = self.st();
        st.live.is_some() || !st.protected_game.is_empty()
    }

    pub fn assistance_blocked(&self) -> bool {
        self.assistance() != Assistance::Allowed
    }

    pub fn assistance(&self) -> Assistance {
        let st = self.st();
        if st.live.is_some() || !st.protected_game.is_empty() || !st.elsewhere.is_empty() {
            Assistance::LiveGame
        } else if st.in_arena() {
            Assistance::Arena
        } else if !st.recovery_verified
            || (st.accounts_unchecked && !st.others_watched())
            || st.watching_unknown()
        {
            Assistance::Unverified
        } else {
            Assistance::Allowed
        }
    }

    async fn live_login(&self, id: &str, what: &str) -> CoreResult<Auth> {
        let account = {
            let st = self.st();
            if !st.is_live(id) {
                return Err(CoreError::new(
                    kchess_contracts::said::reconnect_to_this_game_before(what.to_string()),
                ));
            }
            st.current_account.clone()
        };
        self.inner
            .lichess
            .signed_in(&account, UsageKind::Play)
            .await
    }

    async fn chat_login(&self, id: &str, what: &str) -> CoreResult<(Auth, String, bool)> {
        let ended = {
            let st = self.st();
            st.ended
                .as_ref()
                .filter(|(ended, _)| ended == id && !st.is_live(id))
                .map(|(_, account)| account.clone())
        };
        match ended {
            Some(account) => {
                let auth = self
                    .inner
                    .lichess
                    .signed_in(&account, UsageKind::Play)
                    .await?;
                Ok((auth, account, true))
            }
            None => {
                let auth = self.live_login(id, what).await?;
                let account = self.st().current_account.clone();
                Ok((auth, account, false))
            }
        }
    }

    async fn send_action(&self, auth: &Auth, path: &str) -> CoreResult<()> {
        self.inner
            .lichess
            .client()
            .post(path, auth)
            .form(&[] as &[(&str, &str)])
            .lane(RequestLane::Interactive)
            .read_json::<IgnoredAny>()
            .await
            .map(|_| ())
    }

    pub async fn move_uci(&self, id: &str, uci: &str, after: Option<u32>) -> CoreResult<()> {
        let _sending = MoveInFlight::claim(self)?;
        let stream = self.st().game_controller.as_ref().map(|handle| handle.id);
        let auth = self.live_login(id, "sending a move").await?;
        let (before, mut recounted) = {
            let mut st = self.st();
            if st.game_controller.as_ref().map(|handle| handle.id) != stream
                || st.protected_account != st.current_account
            {
                return Err(moved_on());
            }
            let game = st
                .live
                .as_mut()
                .filter(|game| game.id == id)
                .ok_or_else(moved_on)?;
            if game.pending_ply.is_some() {
                return Err(CoreError::new(
                    kchess_contracts::said::A_MOVE_IS_ALREADY_BEING_SENT,
                ));
            }
            if after
                .zip(game.plies)
                .is_some_and(|(expected, current)| expected != current)
            {
                return Err(moved_on());
            }
            game.pending_ply = Some(game.plies.or(after).unwrap_or_default());
            (game.plies, game.recounted.subscribe())
        };
        let path = format!(
            "/api/board/game/{}/move/{}",
            path_segment(id),
            path_segment(uci)
        );
        let recounts = recounted.clone();
        let played = async {
            while recounted.changed().await.is_ok() {
                if before.is_some() && *recounted.borrow() > before {
                    return;
                }
            }
            std::future::pending().await
        };
        let sent = tokio::select! {
            biased;
            sent = self.send_action(&auth, &path) => sent,
            () = played => return Ok(()),
        };
        if let Err(error) = &sent {
            {
                let mut st = self.st();
                if st.game_controller.as_ref().map(|handle| handle.id) != stream {
                    return sent;
                }
                if before.is_some() && st.live_plies(id) > before {
                    return Ok(());
                }
                let Some(game) = st
                    .live
                    .as_mut()
                    .filter(|game| game.id == id && game.pending_ply.is_some())
                else {
                    return sent;
                };
                if matches!(
                    error.kind,
                    Some(
                        ErrorKind::Refused
                            | ErrorKind::Login
                            | ErrorKind::NotFound
                            | ErrorKind::RateLimited
                    )
                ) {
                    game.pending_ply = None;
                    return sent;
                }
                game.unconfirmed = true;
                if recounts.has_changed().unwrap_or_default() {
                    game.look_again.send_replace(());
                }
            }
            self.share(|game, now| game.unconfirmed(id, now));
        }
        sent
    }

    pub async fn correspondence_turn(&self, account: &str, id: &str, fen: &str) -> CoreResult<u32> {
        let auth = self
            .inner
            .lichess
            .signed_in(account, UsageKind::Play)
            .await?;
        self.turn_at(&auth, id, fen).await
    }

    pub async fn move_correspondence(
        &self,
        account: &str,
        id: &str,
        fen: &str,
        plies: u32,
        uci: &str,
    ) -> CoreResult<()> {
        let _sending = MoveInFlight::claim(self)?;
        let auth = self
            .inner
            .lichess
            .signed_in(account, UsageKind::Play)
            .await?;
        if self.turn_at(&auth, id, fen).await? != plies {
            return Err(moved_on());
        }
        let path = format!(
            "/api/board/game/{}/move/{}",
            path_segment(id),
            path_segment(uci)
        );
        self.send_action(&auth, &path).await
    }

    async fn turn_at(&self, auth: &Auth, id: &str, fen: &str) -> CoreResult<u32> {
        let client = self.inner.lichess.client();
        let playing: Object<NowPlaying> = client
            .get("/api/account/playing", auth)
            .query(&[("nb", "50")])
            .read_json()
            .await?;
        let playing = playing
            .0
            .map_or_else(Vec::new, |playing| playing.now_playing);
        let game = playing
            .iter()
            .find(|game| game.id() == Some(id))
            .ok_or_else(|| {
                CoreError::new(kchess_contracts::said::THIS_GAME_IS_NO_LONGER_IN_PROGRESS)
            })?;
        let placement = |fen: &str| {
            fen.split_whitespace()
                .next()
                .unwrap_or_default()
                .to_string()
        };
        let current = game.fields.fen.0.as_deref().unwrap_or_default();
        if game.fields.is_my_turn.0 != Some(true) || placement(current) != placement(fen) {
            return Err(moved_on());
        }
        let mut full: Option<Loose<GameFullRaw>> = None;
        let read = client
            .get(
                &format!("/api/board/game/stream/{}", path_segment(id)),
                auth,
            )
            .lines(
                || {},
                |line| {
                    full = Some(serde_json::from_str(line).map_err(|cause| {
                        CoreError::caused_by(
                            kchess_contracts::said::LICHESS_SENT_AN_UNREADABLE_GAME_RECORD,
                            cause,
                        )
                    })?);
                    Err(CoreError::new(kchess_contracts::said::READ))
                },
            )
            .await;
        let Some(full) = full else {
            return Err(read.err().unwrap_or_else(|| {
                CoreError::new(kchess_contracts::said::THE_GAME_COULD_NOT_BE_READ)
            }));
        };
        let full = full.0.unwrap_or_default();
        let state = full
            .state
            .0
            .filter(|state| state.status.0.as_deref() == Some("started"));
        let Some(state) = state.filter(|_| full.kind.0.as_deref() == Some("gameFull")) else {
            return Err(CoreError::new(
                kchess_contracts::said::THIS_GAME_IS_NO_LONGER_IN_PROGRESS,
            ));
        };
        let moves = state.moves.0.as_deref().unwrap_or_default();
        Ok(u32::try_from(moves.split_whitespace().count()).unwrap_or(u32::MAX))
    }

    pub async fn chat(&self, id: &str) -> CoreResult<Vec<ChatLine>> {
        let (auth, _, over) = self.chat_login(id, "reading the chat").await?;
        let spectators = async {
            if over {
                Some(read_again(|| crate::lichess::watch::game_chat(&self.inner.lichess, id)).await)
            } else {
                None
            }
        };
        let (players, spectators) = futures_util::future::join(
            read_again(|| self.players_chat(id, &auth, RequestLane::Background)),
            spectators,
        )
        .await;
        let all = players?;
        let start = all.len().saturating_sub(200);
        let mut lines: Vec<ChatLine> = all[start..]
            .iter()
            .map(|line| ChatLine {
                user: kchess_domain::js::slice_utf16(&line.user, 40).to_string(),
                text: kchess_domain::js::slice_utf16(&line.text, 400).to_string(),
                room: kchess_contracts::types::ChatRoom::Player,
            })
            .collect();
        match spectators {
            None => {}
            Some(Ok(spectators)) => lines.extend(spectators),
            Some(Err(cause)) => self.log(
                Level::Warn,
                format!(
                    "Could not read the spectators' chat: {id} {}",
                    cause.message
                ),
            ),
        }
        Ok(lines)
    }

    async fn players_chat(
        &self,
        id: &str,
        auth: &Auth,
        lane: RequestLane,
    ) -> CoreResult<Vec<ChatRaw>> {
        let path = format!("/api/board/game/{}/chat", path_segment(id));
        let lines: Loose<Vec<Loose<ChatRaw>>> = self
            .inner
            .lichess
            .client()
            .get(&path, auth)
            .lane(lane)
            .read_json()
            .await?;
        Ok(lines
            .0
            .unwrap_or_default()
            .into_iter()
            .filter_map(|line| line.0)
            .collect())
    }

    async fn times_said(
        &self,
        id: &str,
        room: &str,
        auth: &Auth,
        account: &str,
        text: &str,
    ) -> CoreResult<usize> {
        let lines: Vec<(String, String)> =
            if room == kchess_contracts::types::ChatRoom::Player.as_str() {
                let lines = self.players_chat(id, auth, RequestLane::Asked).await?;
                lines
                    .into_iter()
                    .map(|line| (line.user, line.text))
                    .collect()
            } else {
                let lines = crate::lichess::watch::game_chat(&self.inner.lichess, id).await?;
                lines
                    .into_iter()
                    .map(|line| (line.user, line.text))
                    .collect()
            };
        Ok(lines
            .iter()
            .filter(|(user, said)| user.eq_ignore_ascii_case(account) && said == text)
            .count())
    }

    pub async fn send_chat(&self, id: &str, room: &str, text: &str) -> CoreResult<()> {
        let (auth, account, _) = self.chat_login(id, "chatting").await?;
        let path = format!("/api/board/game/{}/chat", path_segment(id));
        let before = self.times_said(id, room, &auth, &account, text).await.ok();
        let sent = self
            .inner
            .lichess
            .client()
            .post(&path, &auth)
            .form(&[("room", room), ("text", text)])
            .lane(RequestLane::Asked)
            .read_json::<IgnoredAny>()
            .await;
        let unsure = kchess_contracts::said::LICHESS_MAY_HAVE_SENT_YOUR_MESSAGE_LOOK;
        match (sent, before) {
            (Ok(_), _) => Ok(()),
            (Err(cause), Some(before)) if cause.may_have_been_done() => {
                settle(cause, unsure, || async {
                    let now = self.times_said(id, room, &auth, &account, text).await?;
                    Ok((now > before).then_some(()))
                })
                .await
            }
            (Err(cause), None) if cause.may_have_been_done() => {
                Err(CoreError::new(unsure).with_kind(ErrorKind::Unavailable))
            }
            (Err(cause), _) => Err(cause),
        }
    }

    pub async fn presence(&self, usernames: &[String]) -> CoreResult<PresenceReport> {
        let account = self.st().current_account.clone();
        let mut ids: Vec<String> = usernames.iter().map(|name| name.to_lowercase()).collect();
        ids.sort();
        ids.dedup();
        let key = format!("{account}|{}", ids.join(","));
        {
            let mut st = self.st();
            st.presence
                .retain(|(_, stored, _)| stored.elapsed() < PRESENCE_TTL);
            if let Some((_, _, report)) = st.presence.iter().find(|(known, _, _)| *known == key) {
                return Ok(report.clone());
            }
        }
        let report = self.fetch_presence(&ids, &account).await?;
        let mut st = self.st();
        st.presence.retain(|(known, _, _)| *known != key);
        if st.presence.len() >= PRESENCE_MAX {
            st.presence.remove(0);
        }
        st.presence.push((key, Instant::now(), report.clone()));
        Ok(report)
    }

    pub(crate) async fn fetch_presence(
        &self,
        ids: &[String],
        account: &str,
    ) -> CoreResult<PresenceReport> {
        let client = self.inner.lichess.client();
        let auth = self
            .inner
            .lichess
            .optional_login(account, UsageKind::Presence)
            .await;
        let started = Instant::now();
        let query = [
            ("ids", ids.join(",")),
            ("withSignal", "true".to_string()),
            ("withGameIds", "true".to_string()),
        ];
        let rows: Loose<Vec<Loose<StatusRaw>>> = client
            .get("/api/users/status", &auth)
            .query(&query)
            .read_json()
            .await?;
        let latency_ms = (started.elapsed().as_secs_f64() * 1000.0).round() as u64;
        let mut users = BTreeMap::new();
        for row in rows.0.into_iter().flatten().filter_map(|row| row.0) {
            let playing_id = row.playing_id.0.filter(|game| is_game_id(game));
            users.insert(
                row.id.to_lowercase(),
                UserPresence {
                    online: row.online.0.unwrap_or(false),
                    playing: row.playing.0.unwrap_or(false),
                    signal: row.signal.0,
                    playing_id,
                },
            );
        }
        Ok(PresenceReport { users, latency_ms })
    }

    pub async fn action(&self, id: &str, action: OnlineAction) -> CoreResult<()> {
        let auth = self.live_login(id, "sending an action").await?;
        let game = path_segment(id);
        let path = match action {
            OnlineAction::Resign => format!("/api/board/game/{game}/resign"),
            OnlineAction::Abort => format!("/api/board/game/{game}/abort"),
            OnlineAction::OfferDraw | OnlineAction::AcceptDraw | OnlineAction::DeclineDraw => {
                format!(
                    "/api/board/game/{game}/draw/{}",
                    if action == OnlineAction::DeclineDraw {
                        "false"
                    } else {
                        "yes"
                    }
                )
            }
            OnlineAction::ClaimVictory => format!("/api/board/game/{game}/claim-victory"),
            OnlineAction::ClaimDraw => format!("/api/board/game/{game}/claim-draw"),
            OnlineAction::Berserk => format!("/api/board/game/{game}/berserk"),
            OnlineAction::AddTime => format!("/api/round/{game}/add-time/{ADDED_SECONDS}"),
            OnlineAction::Takeback | OnlineAction::DeclineTakeback => format!(
                "/api/board/game/{game}/takeback/{}",
                if action == OnlineAction::Takeback {
                    "yes"
                } else {
                    "false"
                }
            ),
        };
        self.send_action(&auth, &path).await?;
        self.share(|game, now| game.acted(id, action, now));
        Ok(())
    }

    pub fn logout(&self, accounts: Option<&[String]>) {
        if let Some(accounts) = accounts {
            let names: HashSet<String> = accounts.iter().map(|name| name.to_lowercase()).collect();
            let (related, lobby_account) = {
                let st = self.st();
                let related = names.contains(&st.attaching_account.to_lowercase())
                    || names.contains(&st.current_account.to_lowercase())
                    || names.contains(&st.protected_account.to_lowercase())
                    || (!st.recovery_verified
                        && st.current_account.is_empty()
                        && st.protected_account.is_empty());
                (related, st.lobby_account.clone())
            };
            if !related {
                if names.contains(&lobby_account.to_lowercase()) {
                    self.stay_connected("");
                }
                return;
            }
        }
        self.close();
        let session = {
            let mut st = self.st();
            st.protected_game.clear();
            st.protected_account.clear();
            st.current_account.clear();
            st.recovery_verified = true;
            st.accounts_unchecked = false;
            st.epoch
        };
        self.emit_state(session, "", "", OnlinePhase::Idle, None);
    }

    pub fn close(&self) {
        self.st().lobby_account.clear();
        self.st().watched.clear();
        self.cancel();
        self.sync_streams();
        if let Some(timer) = self.st().ongoing_timer.take() {
            timer.abort();
        }
        self.stop_rechecking();
    }
}

fn moved_on() -> CoreError {
    CoreError::new(kchess_contracts::said::THE_GAME_HAS_MOVED_ON_OPEN_IT)
}
