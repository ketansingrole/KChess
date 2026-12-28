use std::collections::{BTreeMap, BTreeSet};
use std::sync::{Arc, Mutex};

use kchess_contracts::types::OnlinePhase;
use kchess_domain::online_game::server::ServerEvent;
use serde_json::Value;
use tokio::sync::watch;
use tokio_util::sync::CancellationToken;

use kchess_contracts::error::Result as CoreResult;

use crate::lichess::client::Auth;
use crate::lichess::online::requests::{Emitter, Listen, Quiet};
use crate::lichess::online::state::{Lane, OnlineSession, State};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Role {
    Watch,
    Lobby,
}

pub(crate) struct AccountStream {
    pub(crate) token: CancellationToken,
    role: watch::Sender<Role>,
}

impl AccountStream {
    pub(crate) fn serves_lobby(&self) -> bool {
        !self.token.is_cancelled() && *self.role.borrow() == Role::Lobby
    }
}

#[derive(Default)]
struct Link {
    phase: Option<(OnlinePhase, Option<kchess_contracts::said::Said>)>,
    started_while_watched: BTreeMap<String, Value>,
}

impl Link {
    fn connected(&self) -> bool {
        matches!(self.phase, Some((OnlinePhase::Connected, _)))
    }

    fn remember(&mut self, event: &Value, role: Role) {
        match ServerEvent::read(event) {
            ServerEvent::GameStart { game: Some(game) } if role == Role::Watch => {
                let id = game.game_id.unwrap_or_default();
                self.started_while_watched.insert(id, event.clone());
            }
            ServerEvent::GameFinish { game: Some(game) } => {
                self.started_while_watched
                    .remove(&game.game_id.unwrap_or_default());
            }
            _ => {}
        }
    }
}

fn covered(st: &State) -> Option<String> {
    st.controller
        .is_some()
        .then(|| st.current_account.to_lowercase())
}

fn wanted(st: &State) -> BTreeMap<String, (String, Role)> {
    let mut wanted: BTreeMap<String, (String, Role)> = st
        .watched
        .iter()
        .map(|account| (account.to_lowercase(), (account.clone(), Role::Watch)))
        .collect();
    if !st.lobby_account.is_empty() && st.controller.is_none() {
        wanted.insert(
            st.lobby_account.to_lowercase(),
            (st.lobby_account.clone(), Role::Lobby),
        );
    }
    if let Some(covered) = covered(st) {
        wanted.remove(&covered);
    }
    wanted
}

impl State {
    pub(crate) fn others_watched(&self) -> bool {
        let covered = covered(self);
        !self.watched.is_empty()
            && self
                .watched
                .iter()
                .map(|account| account.to_lowercase())
                .filter(|key| Some(key) != covered.as_ref())
                .all(|key| self.watch_established.contains(&key))
    }

    pub(crate) fn watching_unknown(&self) -> bool {
        !self.watch_refused.is_empty()
            || self.streams.iter().any(|(account, stream)| {
                stream.token.is_cancelled() && !self.watch_established.contains(account)
            })
    }

    pub(crate) fn serves_lobby(&self, account: &str) -> bool {
        self.streams
            .get(&account.to_lowercase())
            .is_some_and(AccountStream::serves_lobby)
    }
}

impl OnlineSession {
    pub async fn watch_accounts(&self) -> CoreResult<()> {
        let accounts: Vec<String> = self.inner.lichess.connected_accounts().await?;
        self.watch(accounts);
        Ok(())
    }

    pub(super) fn watch(&self, accounts: Vec<String>) {
        {
            let mut st = self.st();
            st.watch_refused.clear();
            st.streams.retain(|_, stream| !stream.token.is_cancelled());
            st.watched = accounts;
        }
        self.sync_streams();
    }

    pub(super) fn reopen_lobby(&self) {
        let mut st = self.st();
        if st.controller.is_some() || st.lobby_account.is_empty() {
            return;
        }
        let key = st.lobby_account.to_lowercase();
        if st
            .streams
            .get(&key)
            .is_some_and(|stream| stream.token.is_cancelled())
        {
            st.streams.remove(&key);
        }
        st.watch_refused.remove(&key);
    }

    pub(super) fn sync_streams(&self) {
        let started = {
            let mut st = self.st();
            let wanted = wanted(&st);
            st.streams.retain(|key, stream| match wanted.get(key) {
                Some((_, role)) => {
                    stream.role.send_if_modified(|now| {
                        let changed = *now != *role;
                        *now = *role;
                        changed
                    });
                    true
                }
                None => {
                    stream.token.cancel();
                    false
                }
            });
            st.watch_refused.retain(|key| wanted.contains_key(key));
            let watched: BTreeSet<String> = st
                .watched
                .iter()
                .chain(std::iter::once(&st.lobby_account))
                .map(|account| account.to_lowercase())
                .collect();
            st.watch_established.retain(|key| watched.contains(key));
            let mut started = Vec::new();
            for (key, (account, role)) in wanted {
                if st.streams.contains_key(&key) || st.watch_refused.contains(&key) {
                    continue;
                }
                let token = CancellationToken::new();
                let (sender, receiver) = watch::channel(role);
                st.streams.insert(
                    key.clone(),
                    AccountStream {
                        token: token.clone(),
                        role: sender,
                    },
                );
                started.push((account, key, token, receiver));
            }
            started
        };
        for (account, key, token, role) in started {
            let this = self.clone();
            crate::tasks::spawn(async move {
                this.stream_task(&account, &key, &token, role).await;
                token.cancel();
                this.refresh_assistance();
            });
        }
        self.refresh_assistance();
    }

    async fn stream_task(
        &self,
        account: &str,
        key: &str,
        cancel: &CancellationToken,
        mut role: watch::Receiver<Role>,
    ) {
        let auth = self.login(account).await;
        if cancel.is_cancelled() {
            return;
        }
        let Ok(Some(auth)) = auth else {
            if *role.borrow() == Role::Lobby {
                self.lobby_state(
                    account,
                    OnlinePhase::AuthRequired,
                    Some(&kchess_contracts::said::ITS_LICHESS_LOGIN_IS_UNAVAILABLE_RECONNECT),
                );
            }
            self.watch_refused(key, cancel);
            return;
        };
        let link: Arc<Mutex<Link>> = Arc::default();
        let quiet = self.stream_quiet(account, key, cancel, &auth, &role, &link);
        let emit = self.stream_emit(account, cancel, &role, &link);
        let options = Listen {
            lane: Lane::Events,
            reconnect: true,
            finished: None,
            quiet: Some(quiet),
            session: 0,
            account: account.to_string(),
            game_id: String::new(),
            refused: None,
            challenges: None,
            look_again: None,
        };
        let request = Self::events_request(&auth);
        let listening = self.listen(request, cancel.clone(), emit, options);
        tokio::pin!(listening);
        loop {
            tokio::select! {
                () = &mut listening => return,
                changed = role.changed() => {
                    if changed.is_err() {
                        listening.await;
                        return;
                    }
                    if *role.borrow_and_update() == Role::Lobby {
                        self.lobby_taken(account, &auth, &link);
                    }
                }
            }
        }
    }

    fn lobby_taken(&self, account: &str, auth: &Auth, link: &Mutex<Link>) {
        let (phase, connected, started) = {
            let mut link = crate::tasks::lock(link);
            let started = std::mem::take(&mut link.started_while_watched);
            (link.phase.clone(), link.connected(), started)
        };
        if let Some((phase, message)) = phase {
            self.lobby_state(account, phase, message.as_ref());
        }
        if connected {
            self.list_challenges_later(account, auth.clone());
            for event in started.values() {
                self.on_lobby_event(account, event);
            }
        }
    }

    fn stream_quiet(
        &self,
        account: &str,
        key: &str,
        cancel: &CancellationToken,
        auth: &Auth,
        role: &watch::Receiver<Role>,
        link: &Arc<Mutex<Link>>,
    ) -> Quiet {
        let this = self.clone();
        let (account, key, cancel, auth) = (
            account.to_string(),
            key.to_string(),
            cancel.clone(),
            auth.clone(),
        );
        let (role, link) = (role.clone(), Arc::clone(link));
        Arc::new(move |phase, message| {
            let opened = {
                let mut link = crate::tasks::lock(&link);
                let opened = phase == OnlinePhase::Connected && !link.connected();
                if opened {
                    link.started_while_watched.clear();
                }
                link.phase = Some((phase, message.cloned()));
                opened
            };
            match phase {
                OnlinePhase::Connected => this.watch_established(&key, &cancel),
                OnlinePhase::AuthRequired => this.watch_refused(&key, &cancel),
                _ => {}
            }
            if *role.borrow() == Role::Lobby {
                this.lobby_state(&account, phase, message);
                if opened {
                    this.list_challenges_later(&account, auth.clone());
                }
            }
        })
    }

    fn stream_emit(
        &self,
        account: &str,
        cancel: &CancellationToken,
        role: &watch::Receiver<Role>,
        link: &Arc<Mutex<Link>>,
    ) -> Emitter {
        let this = self.clone();
        let (account, cancel, role) = (account.to_string(), cancel.clone(), role.clone());
        let link = Arc::clone(link);
        Arc::new(move |event: Value| {
            if cancel.is_cancelled() {
                return;
            }
            let now = *role.borrow();
            crate::tasks::lock(&link).remember(&event, now);
            if now == Role::Lobby {
                this.on_lobby_event(&account, &event);
            } else {
                this.on_watched_event(&event);
            }
        })
    }

    fn on_watched_event(&self, event: &Value) {
        match ServerEvent::read(event) {
            ServerEvent::GameStart { game } => {
                let game = game.unwrap_or_default();
                let game_id = game.game_id.clone().unwrap_or_default();
                self.challenge_became_game(&game_id);
                self.started_elsewhere(&game_id, game.correspondence());
                self.ongoing_changed();
            }
            ServerEvent::GameFinish { game } => {
                let game_id = game.and_then(|game| game.game_id).unwrap_or_default();
                self.finished_elsewhere(&game_id);
                self.ongoing_changed();
            }
            _ => {}
        }
    }

    fn watch_established(&self, key: &str, cancel: &CancellationToken) {
        if cancel.is_cancelled() {
            return;
        }
        if self.st().watch_established.insert(key.to_string()) {
            self.refresh_assistance();
        }
    }

    fn watch_refused(&self, key: &str, cancel: &CancellationToken) {
        if cancel.is_cancelled() {
            return;
        }
        if self.st().watch_refused.insert(key.to_string()) {
            self.refresh_assistance();
        }
    }
}
