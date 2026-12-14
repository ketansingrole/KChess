use kchess_contracts::CoreEvent;
use kchess_contracts::types::OnlinePhase;
use serde_json::Value;

use std::sync::Arc;

use futures_util::FutureExt;
use kchess_domain::online_game::shared::Shared;

use crate::host::Level;
use crate::lichess::client::Auth;
use kchess_contracts::error::{CoreError, ErrorKind, Result as CoreResult};

use crate::lichess::decode::Object;
use crate::lichess::online::ongoing::{Checking, NowPlaying, PlayingGame, ongoing_game};
use crate::lichess::online::state::{Lane, OngoingGame, OnlineSession, Resumed};

impl OnlineSession {
    pub(super) fn cancel_inner(&self) {
        self.end_session(true);
    }

    pub(super) fn cancel_for_start(&self) {
        self.end_session(false);
    }

    fn end_session(&self, report_unverified: bool) {
        self.end_session_if(report_unverified, |_| true);
    }

    fn end_session_if(
        &self,
        report_unverified: bool,
        commit: impl FnOnce(&mut crate::lichess::online::state::State) -> bool,
    ) -> bool {
        let (phase_report, cancel_pending) = {
            let mut st = self.st();
            if !commit(&mut st) {
                return false;
            }
            st.attach_generation += 1;
            st.attaching_account.clear();
            st.attaching_game.clear();
            st.queued_game.clear();
            let leaving_correspondence = st
                .live
                .as_ref()
                .is_some_and(|game| game.correspondence && st.protected_game == game.id);
            if leaving_correspondence {
                st.protected_game.clear();
            }
            st.resume_attempt += 1;
            st.presence.clear();
            st.epoch += 1;
            st.live = None;
            if let Some(controller) = st.controller.take() {
                controller.token.cancel();
            }
            if let Some(controller) = st.game_controller.take() {
                controller.token.cancel();
            }
            let report =
                if !st.protected_game.is_empty() || (report_unverified && st.recovery_unverified) {
                    Some((
                        OnlinePhase::Disconnected,
                        st.protected_game.clone(),
                        Some(kchess_contracts::said::RECONNECT_TO_VERIFY_BEFORE_ASSISTANCE),
                    ))
                } else if leaving_correspondence {
                    Some((OnlinePhase::Idle, String::new(), None))
                } else {
                    None
                };
            let epoch = st.epoch;
            let account = st.current_account.clone();
            let phase_report =
                report.map(|(phase, game, message)| (epoch, account, game, phase, message));
            let cancel_pending = st
                .pending_challenge
                .take()
                .map(|id| (id, st.current_account.clone()));
            if let Some((id, _)) = &cancel_pending {
                st.started_elsewhere(id);
            }
            (phase_report, cancel_pending)
        };
        self.sync_streams();
        if let Some((session, account, game, phase, message)) = phase_report {
            self.emit_state(
                session,
                &account,
                &game,
                Lane::Game,
                phase,
                message.as_ref(),
            );
        } else {
            self.refresh_assistance();
        }
        if let Some((id, account)) = cancel_pending {
            let this = self.clone();
            crate::tasks::spawn(async move {
                match this.login(&account).await {
                    Ok(Some(auth)) => this.cancel_challenge(&id, &auth).await,
                    Ok(None) => {}
                    Err(cause) => this.log(
                        Level::Debug,
                        format!("Pending challenge cancel failed: {id} {}", cause.message),
                    ),
                }
            });
        }
        true
    }

    pub fn cancel(&self) {
        self.share(Shared::left);
        self.cancel_inner();
        self.schedule_lobby();
    }

    pub(super) fn schedule_lobby(&self) {
        match tokio::runtime::Handle::try_current() {
            Ok(handle) => {
                let this = self.clone();
                handle.spawn(async move { this.start_lobby() });
            }
            Err(_) => self.start_lobby(),
        }
    }

    #[doc(hidden)]
    pub async fn attach(&self, account: &str, id: &str) -> CoreResult<()> {
        let generation = {
            let mut st = self.st();
            if st.is_live(id) {
                return Ok(());
            }
            if st.attaching_game == id {
                return Ok(());
            }
            st.attach_generation += 1;
            st.attaching_account = account.to_string();
            st.attaching_game = id.to_string();
            st.attach_generation
        };
        let outcome = self.attach_inner(account, id, generation).await;
        let current = self.attachment_current(generation);
        if current {
            let mut st = self.st();
            st.attaching_account.clear();
            st.attaching_game.clear();
        }
        match outcome {
            Err(_) if !current => Err(CoreError::aborted(
                kchess_contracts::said::ATTACHMENT_CANCELLED,
            )),
            outcome => outcome,
        }
    }

    fn attachment_current(&self, generation: u64) -> bool {
        self.st().attach_generation == generation
    }

    async fn attach_inner(&self, account: &str, id: &str, generation: u64) -> CoreResult<()> {
        let auth = self.login(account).await?;
        if !self.attachment_current(generation) {
            return Err(CoreError::aborted(
                kchess_contracts::said::ATTACHMENT_CANCELLED,
            ));
        }
        let Some(auth) = auth else {
            return Err(crate::lichess::accounts::login_unavailable(account));
        };
        if self.st().is_live(id) {
            return Ok(());
        }
        if self.st().realtime_live() {
            return Err(CoreError::new(
                kchess_contracts::said::FINISH_THE_GAME_ON_THE_BOARD_BEFORE,
            ));
        }
        self.cancel_inner();
        let handle = {
            let mut st = self.st();
            st.current_account = account.to_string();
            let handle = self.next_handle(&mut st);
            st.controller = Some(handle.clone());
            handle
        };
        let opened = resumed(account, id);
        self.share(|game, now| game.opening(&opened, now));
        self.start_event_stream(auth.clone(), handle);
        self.begin_game(id, &auth);
        Ok(())
    }

    pub async fn resume(&self) -> CoreResult<Option<Resumed>> {
        let clock = self.game().value.timing.clock;
        let attached = self
            .st()
            .attached()
            .map(|(resumed, game)| (resumed, game.replay(clock.as_ref())));
        if let Some((resumed, replay)) = attached {
            if let Some(event) = replay {
                self.inner.host.emit(CoreEvent::OnlineEvent(event));
            }
            return Ok(Some(resumed));
        }
        let check = {
            let mut st = self.st();
            match &st.resuming {
                Some((attempt, check)) if *attempt == st.resume_attempt => check.clone(),
                _ => {
                    st.attach_generation += 1;
                    st.attaching_account.clear();
                    st.attaching_game.clear();
                    st.resume_attempt += 1;
                    st.recovery_unverified = true;
                    let attempt = st.resume_attempt;
                    let this = self.clone();
                    let check = async move {
                        this.share(Shared::checking);
                        let found = this.resume_attempt(attempt).await;
                        let last = {
                            let mut st = this.st();
                            let last = st.resuming.as_ref().is_some_and(|(at, _)| *at == attempt);
                            if last {
                                st.resuming = None;
                            }
                            last
                        };
                        if last {
                            this.share(|game, now| game.checked(found.is_err(), now));
                        }
                        found
                    }
                    .boxed()
                    .shared();
                    st.resuming = Some((attempt, check.clone()));
                    crate::tasks::spawn(check.clone().map(drop));
                    check
                }
            }
        };
        check.await
    }

    async fn resume_attempt(&self, attempt: u64) -> CoreResult<Option<Resumed>> {
        let mut checking = Checking {
            began: self.st().elsewhere_changes,
            ..Checking::default()
        };
        let (session, account, game) = {
            let st = self.st();
            (
                st.epoch,
                st.current_account.clone(),
                st.protected_game.clone(),
            )
        };
        checking.account = account.clone();
        self.emit_state(
            session,
            &account,
            &game,
            Lane::Game,
            OnlinePhase::Checking,
            Some(&kchess_contracts::said::CHECKING_LICHESS_FOR_AN_ONGOING_GAME),
        );
        let outcome = self.resume_body(attempt, &mut checking).await;
        match outcome {
            Ok(found) => Ok(found),
            Err(cause) => {
                if attempt == self.st().resume_attempt {
                    let (session, protected_account, protected_game) = {
                        let st = self.st();
                        (
                            st.epoch,
                            st.protected_account.clone(),
                            st.protected_game.clone(),
                        )
                    };
                    let account = if protected_account.is_empty() {
                        checking.account.clone()
                    } else {
                        protected_account
                    };
                    let phase = if checking.auth_required || cause.kind == Some(ErrorKind::Login) {
                        OnlinePhase::AuthRequired
                    } else {
                        OnlinePhase::Disconnected
                    };
                    self.emit_state(
                        session,
                        &account,
                        &protected_game,
                        Lane::Game,
                        phase,
                        Some(&cause.said),
                    );
                }
                Err(cause)
            }
        }
    }

    pub async fn resume_until_answered(&self) -> CoreResult<Option<Resumed>> {
        let chain = self.stop_rechecking();
        let outcome = self.resume().await;
        if let Err(cause) = &outcome
            && cause.is_transient()
        {
            self.recheck_later(chain);
        }
        outcome
    }

    pub(super) fn stop_rechecking(&self) -> u64 {
        let mut st = self.st();
        st.rechecks += 1;
        if let Some(recheck) = st.recheck.take() {
            recheck.abort();
        }
        st.rechecks
    }

    fn recheck_wanted(&self, chain: u64) -> bool {
        let st = self.st();
        st.rechecks == chain
            && st.recovery_unverified
            && st.live.is_none()
            && st.controller.is_none()
            && st.protected_game.is_empty()
    }

    fn recheck_later(&self, chain: u64) {
        let connectivity = self.inner.host.connectivity();
        if let Some(connectivity) = &connectivity {
            connectivity.watch(Arc::clone(&self.inner.host));
        }
        let this = self.clone();
        let task = crate::tasks::spawn(async move {
            let back_online = || {
                let returned = connectivity.as_ref().map(|network| network.back_online());
                async move {
                    match returned {
                        Some(returned) => returned.await,
                        None => std::future::pending().await,
                    }
                }
            };
            let answered = super::RECHECK
                .run_after_a_failure_or_sooner(
                    back_online,
                    |cause: &CoreError| cause.is_transient(),
                    || async {
                        if this.recheck_wanted(chain) {
                            this.resume().await
                        } else {
                            Err(CoreError::aborted(
                                kchess_contracts::said::RECOVERY_CANCELLED,
                            ))
                        }
                    },
                )
                .await;
            if let Ok(found) = answered
                && this.st().rechecks == chain
            {
                this.emit(CoreEvent::OnlineRechecked(found));
            }
        });
        let mut st = self.st();
        if st.rechecks == chain {
            st.recheck = Some(task);
        } else {
            task.abort();
        }
    }

    async fn resume_body(
        &self,
        attempt: u64,
        checking: &mut Checking,
    ) -> CoreResult<Option<Resumed>> {
        let mut accounts: Vec<String> = self.inner.lichess.connected_accounts().await?;
        if attempt != self.st().resume_attempt {
            return Err(CoreError::aborted(
                kchess_contracts::said::RECOVERY_CANCELLED,
            ));
        }
        let watched = accounts.clone();
        let protected_account = {
            let st = self.st();
            if st.protected_game.is_empty() {
                String::new()
            } else {
                st.protected_account.clone()
            }
        };
        if !protected_account.is_empty() {
            accounts.retain(|name| !name.eq_ignore_ascii_case(&protected_account));
            accounts.insert(0, protected_account.clone());
        }
        let mut first_error: Option<CoreError> = None;
        let total = accounts.len();
        for (index, account) in accounts.into_iter().enumerate() {
            checking.account = account.clone();
            checking.others_unchecked = index + 1 < total || first_error.is_some();
            match self
                .resume_account(attempt, &account, &protected_account, checking)
                .await
            {
                Ok(Some(found)) => {
                    self.watch(watched);
                    return Ok(Some(found));
                }
                Ok(None) => {}
                Err(cause) => return Err(cause),
            }
            if let Some(error) = checking.error.take() {
                first_error.get_or_insert(error);
            }
        }
        if attempt != self.st().resume_attempt {
            return Err(CoreError::aborted(
                kchess_contracts::said::RECOVERY_CANCELLED,
            ));
        }
        if let Some(error) = first_error {
            return Err(error);
        }
        let elsewhere = std::mem::take(&mut checking.elsewhere);
        let kept_waiting = {
            let mut st = self.st();
            if attempt != st.resume_attempt {
                return Err(CoreError::aborted(
                    kchess_contracts::said::RECOVERY_CANCELLED,
                ));
            }
            let waiting = st.waiting_for_opponent();
            if waiting {
                st.found_elsewhere(elsewhere.clone(), checking.began, true);
                st.recovery_unverified = false;
                st.accounts_unchecked = false;
            }
            waiting.then(|| (st.epoch, st.current_account.clone()))
        };
        if let Some((session, account)) = kept_waiting {
            self.refresh_assistance();
            self.emit_state(session, &account, "", Lane::Game, OnlinePhase::Idle, None);
            self.watch(watched);
            return Ok(None);
        }
        let committed = self.end_session_if(true, |st| {
            if attempt != st.resume_attempt {
                return false;
            }
            st.found_elsewhere(elsewhere, checking.began, true);
            st.recovery_unverified = false;
            st.accounts_unchecked = false;
            true
        });
        if !committed {
            return Err(CoreError::aborted(
                kchess_contracts::said::RECOVERY_CANCELLED,
            ));
        }
        let (session, account) = {
            let mut st = self.st();
            st.protected_game.clear();
            (st.epoch, st.current_account.clone())
        };
        self.emit_state(session, &account, "", Lane::Game, OnlinePhase::Idle, None);
        self.start_lobby();
        self.watch(watched);
        Ok(None)
    }

    async fn resume_account(
        &self,
        attempt: u64,
        account: &str,
        protected_account: &str,
        checking: &mut Checking,
    ) -> CoreResult<Option<Resumed>> {
        let checked = self.check_account(attempt, account, checking).await;
        match checked {
            Ok(found) => Ok(found),
            Err(cause) => {
                if attempt != self.st().resume_attempt || cause.aborted {
                    return Err(cause);
                }
                let protected = !protected_account.is_empty()
                    && account.eq_ignore_ascii_case(protected_account);
                if protected {
                    return Err(cause);
                }
                self.log(
                    Level::Warn,
                    format!("Game recovery check failed: {account} {}", cause.message),
                );
                checking.error = Some(cause);
                Ok(None)
            }
        }
    }

    async fn check_account(
        &self,
        attempt: u64,
        account: &str,
        checking: &mut Checking,
    ) -> CoreResult<Option<Resumed>> {
        let auth = self.login(account).await?;
        if attempt != self.st().resume_attempt {
            return Err(CoreError::aborted(
                kchess_contracts::said::RECOVERY_CANCELLED,
            ));
        }
        let Some(auth) = auth else {
            checking.auth_required = true;
            let (session, game) = {
                let st = self.st();
                (st.epoch, st.protected_game.clone())
            };
            self.emit_state(
                session,
                account,
                &game,
                Lane::Game,
                OnlinePhase::AuthRequired,
                Some(&kchess_contracts::said::LICHESS_LOGIN_IS_UNAVAILABLE_RECONNECT),
            );
            return Err(crate::lichess::accounts::login_unavailable(account));
        };
        let playing: Object<NowPlaying> = self
            .inner
            .lichess
            .client()
            .get("/api/account/playing", &auth)
            .read_json()
            .await?;
        let Some(NowPlaying { now_playing }) = playing.0 else {
            return Err(CoreError::new(
                kchess_contracts::said::LICHESS_RETURNED_AN_INVALID_ONGOING_GAME_RESPONSE,
            ));
        };
        let id = now_playing
            .iter()
            .find(|playing| !playing.game.correspondence() && playing.game.board_compatible())
            .and_then(PlayingGame::id)
            .map(str::to_string);
        checking.elsewhere.extend(
            now_playing
                .iter()
                .filter(|playing| !playing.game.correspondence())
                .filter_map(PlayingGame::id)
                .filter(|game| Some(*game) != id.as_deref())
                .map(str::to_string),
        );
        if attempt != self.st().resume_attempt {
            return Err(CoreError::aborted(
                kchess_contracts::said::RECOVERY_CANCELLED,
            ));
        }
        let Some(id) = id else {
            return Ok(None);
        };
        {
            let found = checking.elsewhere.clone();
            self.st().found_elsewhere(found, checking.began, false);
        }
        self.cancel_for_start();
        {
            let mut st = self.st();
            st.current_account = account.to_string();
        }
        let handle = {
            let mut st = self.st();
            let handle = self.next_handle(&mut st);
            st.controller = Some(handle.clone());
            handle
        };
        let found = resumed(account, &id);
        self.share(|game, now| game.found(&found, now));
        self.start_event_stream(auth.clone(), handle);
        self.begin_game(&id, &auth);
        {
            let mut st = self.st();
            st.recovery_unverified = false;
            st.accounts_unchecked = checking.others_unchecked;
        }
        Ok(Some(found))
    }

    pub async fn ongoing(&self) -> CoreResult<Vec<OngoingGame>> {
        let accounts: Vec<String> = self.inner.lichess.connected_accounts().await?;
        let watched = accounts.clone();
        let challenges_wanted = self
            .inner
            .lichess
            .store()
            .receives_challenges()
            .await
            .unwrap_or(false);
        let mut games = Vec::new();
        let mut first_error: Option<CoreError> = None;
        let began = self.st().elsewhere_changes;
        let mut elsewhere = std::collections::BTreeSet::new();
        let mut complete = true;
        for account in accounts {
            let loaded: CoreResult<()> = async {
                let Some(auth) = self.login(&account).await? else {
                    complete = false;
                    return Ok(());
                };
                let playing: Object<NowPlaying> = self
                    .inner
                    .lichess
                    .client()
                    .get("/api/account/playing", &auth)
                    .query(&[("nb", "50")])
                    .read_json()
                    .await?;
                let Some(NowPlaying { now_playing }) = playing.0 else {
                    return Err(CoreError::new(
                        kchess_contracts::said::LICHESS_RETURNED_AN_INVALID_ONGOING_GAME_RESPONSE,
                    ));
                };
                for game in &now_playing {
                    if !game.game.correspondence()
                        && let Some(id) = game.id()
                    {
                        elsewhere.insert(id.to_string());
                    }
                    games.push(ongoing_game(game, &account));
                }
                if challenges_wanted && !self.has_event_stream(&account) {
                    self.list_challenges_later(&account, auth);
                }
                Ok(())
            }
            .await;
            if let Err(cause) = loaded {
                complete = false;
                if cause.aborted {
                    continue;
                }
                self.log(
                    Level::Warn,
                    format!("Could not load ongoing games: {account} {}", cause.message),
                );
                first_error.get_or_insert(cause);
            }
        }
        {
            let mut st = self.st();
            elsewhere.retain(|id| !st.concerns(id));
            st.found_elsewhere(elsewhere, began, complete);
            if complete {
                st.accounts_unchecked = false;
            }
        }
        self.watch(watched);
        self.refresh_assistance();
        if let Some(error) = first_error.filter(|_| games.is_empty()) {
            return Err(error);
        }
        games.sort_by_key(|a| std::cmp::Reverse(a.is_my_turn));
        Ok(games)
    }

    pub async fn open(&self, account: &str, id: &str) -> CoreResult<()> {
        {
            let st = self.st();
            if st.is_live(id) {
                return Ok(());
            }
            if st.realtime_live() {
                return Err(CoreError::new(
                    kchess_contracts::said::FINISH_THE_LIVE_GAME_ON_THE_BOARD,
                ));
            }
            if !st.protected_game.is_empty()
                && st.protected_game != id
                && st.protected_game != st.live_id()
            {
                return Err(CoreError::new(
                    kchess_contracts::said::RECONNECT_TO_YOUR_CURRENT_GAME_BEFORE_OPENING,
                ));
            }
        }
        self.attach(account, id).await
    }

    fn has_event_stream(&self, account: &str) -> bool {
        let st = self.st();
        st.serves_lobby(account)
            || (st.controller.is_some() && st.current_account.eq_ignore_ascii_case(account))
    }

    pub(super) fn list_challenges_later(&self, account: &str, auth: Auth) {
        if !crate::tasks::lock(&self.inner.listing_challenges).insert(account.to_string()) {
            return;
        }
        self.inner.challenges.listing_started(account);
        let this = self.clone();
        let account = account.to_string();
        crate::tasks::spawn(async move {
            let _listed = crate::tasks::on_drop(|| {
                this.inner.challenges.listing_ended(&account);
                crate::tasks::lock(&this.inner.listing_challenges).remove(&account);
            });
            let mut listed_before = false;
            let _ = super::RETRY
                .run(
                    |cause: &CoreError| cause.is_transient() && this.has_event_stream(&account),
                    || {
                        if std::mem::replace(&mut listed_before, true) {
                            this.inner.challenges.listing_started(&account);
                        }
                        this.sync_challenges(&account, &auth)
                    },
                )
                .await;
        });
    }

    async fn sync_challenges(&self, account: &str, auth: &Auth) -> CoreResult<()> {
        let listed = self
            .inner
            .lichess
            .client()
            .get("/api/challenge", auth)
            .read_json::<Value>()
            .await;
        let listed = match listed {
            Ok(listed) => listed,
            Err(cause) => {
                if !cause.aborted {
                    self.log(
                        Level::Warn,
                        format!("Could not load challenges: {account} {}", cause.message),
                    );
                }
                return Err(cause);
            }
        };
        let Some(fresh) = self.inner.challenges.sync(account, &listed) else {
            self.log(
                Level::Warn,
                format!("Lichess returned an invalid challenge list: {account}"),
            );
            return Ok(());
        };
        for info in fresh {
            self.emit(CoreEvent::ChallengeReceived(Box::new(info)));
        }
        Ok(())
    }
}

fn resumed(account: &str, id: &str) -> Resumed {
    Resumed {
        id: id.to_string(),
        account: account.to_string(),
    }
}
