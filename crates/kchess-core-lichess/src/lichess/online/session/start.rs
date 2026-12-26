use kchess_contracts::CoreEvent;
use std::sync::Arc;

use serde::Deserialize;
use serde_json::Value;
use tokio_util::sync::CancellationToken;

use crate::host::Level;
use crate::lichess::accounts::path_segment;
use crate::lichess::challenges::{ChallengeInfo, TimeControl};
use crate::lichess::client::{Auth, Lane as RequestLane};
use crate::lichess::decode::{Loose, Object};
use kchess_contracts::error::{CoreError, ErrorKind, Result as CoreResult};

use crate::lichess::online::requests::{Emitter, StreamRequest, game_body};
use crate::lichess::online::state::{
    Handle, Lane, OnlineOptions, OnlineSession, SEEK_REJECTED, StartResult, js_number,
};
use kchess_domain::online_game::server::ServerEvent;
use kchess_domain::online_game::shared::Shared;
use kchess_domain::records::time_control::{can_board_seek, can_direct_challenge, perf_for};

#[derive(Default, Deserialize)]
#[serde(default)]
struct NewChallenge {
    id: Loose<String>,
    url: Loose<String>,
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct ShownStatus {
    status: Loose<String>,
}

impl OnlineSession {
    pub async fn start(&self, options: &OnlineOptions) -> CoreResult<StartResult> {
        {
            let st = self.st();
            let correspondence = st.live.as_ref().is_some_and(|game| game.correspondence);
            if !correspondence && (st.live.is_some() || !st.protected_game.is_empty()) {
                return Err(CoreError::new(
                    kchess_contracts::said::RECONNECT_TO_YOUR_CURRENT_GAME_BEFORE_FINDING,
                ));
            }
        }
        let target = options.target.as_deref().unwrap_or("").trim().to_string();
        let correspondence = options.days.is_some();
        let (minutes, increment) = (f64::from(options.minutes), f64::from(options.increment));
        let perf = perf_for(minutes, increment);
        let label = format!("{}+{}", js_number(minutes), js_number(increment));
        let has_fen = options.fen.as_deref().is_some_and(|fen| !fen.is_empty());
        let direct = !target.is_empty() || options.ai_level.is_some();
        let rated = options.rated && options.ai_level.is_none();
        let rejection = if has_fen && (!direct || rated) {
            Some(kchess_contracts::said::A_GAME_FROM_A_SET_UP_POSITION)
        } else if !correspondence && direct && !can_direct_challenge(minutes, increment) {
            Some(
                kchess_contracts::said::lichess_blocks_even_for_direct_challenges_the(
                    perf.to_string(),
                    label.clone(),
                ),
            )
        } else if !correspondence && !direct && !can_board_seek(minutes, increment) {
            Some(
                kchess_contracts::said::lichess_blocks_for_public_seeks_the_board(
                    perf.to_string(),
                    label.clone(),
                ),
            )
        } else {
            None
        };
        if let Some(message) = rejection {
            return Err(CoreError::new(message));
        }
        self.cancel_for_start();
        let handle = {
            let mut st = self.st();
            let handle = self.next_handle(&mut st);
            st.controller = Some(handle.clone());
            handle
        };
        if correspondence {
            self.share(Shared::seek_ended);
        } else {
            self.share(|game, now| game.seeking(handle.id, options.account.as_deref(), now));
        }
        let mut abandoned = Abandoned {
            session: self.clone(),
            handle: Some(handle.clone()),
            created: Arc::default(),
        };
        let created = Arc::clone(&abandoned.created);
        let started = self
            .start_inner(
                options,
                &target,
                correspondence,
                perf,
                &label,
                (&handle, &created),
            )
            .await;
        let handle = abandoned.handle.take();
        match started {
            Ok(result) => {
                if result.url.as_deref().is_some_and(|url| !url.is_empty()) {
                    self.share(Shared::challenged);
                }
                Ok(result)
            }
            Err(cause) => {
                if let Some(handle) = handle {
                    self.end_start(&handle);
                }
                Err(cause)
            }
        }
    }

    fn end_start(&self, handle: &Handle) {
        self.share(|game, now| game.seek_over(handle.id, now));
        handle.token.cancel();
        let released = {
            let mut st = self.st();
            if st.controller.as_ref().is_some_and(|c| c.id == handle.id) {
                st.controller = None;
                true
            } else {
                false
            }
        };
        if released {
            self.start_lobby();
        }
    }

    async fn start_inner(
        &self,
        options: &OnlineOptions,
        target: &str,
        correspondence: bool,
        perf: &str,
        label: &str,
        (handle, created): (&Handle, &Created),
    ) -> CoreResult<StartResult> {
        let connected = self.inner.lichess.connected_accounts().await?;
        if handle.token.is_cancelled() {
            return Err(crate::lichess::aborted());
        }
        if connected.is_empty() {
            return Err(CoreError::new(
                kchess_contracts::said::CONNECT_YOUR_LICHESS_ACCOUNT_IN_SETTINGS_ACCOUNTS,
            )
            .with_kind(ErrorKind::Login));
        }
        let account = match options.account.as_deref().filter(|name| !name.is_empty()) {
            Some(wanted) => connected
                .iter()
                .find(|name| name.eq_ignore_ascii_case(wanted))
                .cloned()
                .ok_or_else(|| {
                    CoreError::new(
                        kchess_contracts::said::is_not_connected_connect_it_in_settings(
                            wanted.to_string(),
                        ),
                    )
                    .with_kind(ErrorKind::Login)
                })?,
            None => connected[0].clone(),
        };
        self.st().current_account = account.clone();
        let auth = self.login(&account).await?;
        if handle.token.is_cancelled() {
            return Err(crate::lichess::aborted());
        }
        let Some(auth) = auth else {
            return Err(crate::lichess::accounts::login_unavailable(&account));
        };
        if correspondence {
            return self
                .start_correspondence(options, &auth, handle, target)
                .await;
        }
        self.start_event_stream(auth.clone(), handle.clone());
        let direct_request = if let Some(level) = options.ai_level {
            Some((
                "/api/challenge/ai".to_string(),
                ai_body(options, level, None),
            ))
        } else if !target.is_empty() {
            let mut form: Vec<(&'static str, String)> = vec![
                ("clock.limit", (options.minutes * 60).to_string()),
                ("clock.increment", options.increment.to_string()),
            ];
            form.extend(game_body(options));
            Some((format!("/api/challenge/{}", path_segment(target)), form))
        } else {
            None
        };
        if let Some((path, form)) = direct_request {
            return self
                .challenge(path, form, &auth, (handle, created), (perf, label))
                .await;
        }
        Ok(self.seek(options, auth))
    }

    async fn start_correspondence(
        &self,
        options: &OnlineOptions,
        auth: &Auth,
        handle: &Handle,
        target: &str,
    ) -> CoreResult<StartResult> {
        let created = self
            .create_correspondence(options, auth, &handle.token, target)
            .await?;
        handle.token.cancel();
        {
            let mut st = self.st();
            if st.controller.as_ref().is_some_and(|c| c.id == handle.id) {
                st.controller = None;
            }
        }
        self.start_lobby();
        Ok(StartResult {
            id: created.id,
            url: created.url,
            seeking: None,
            correspondence: Some(true),
        })
    }

    async fn challenge(
        &self,
        path: String,
        form: Vec<(&'static str, String)>,
        auth: &Auth,
        (handle, created): (&Handle, &Created),
        (perf, label): (&str, &str),
    ) -> CoreResult<StartResult> {
        let creation = {
            let this = self.clone();
            let auth = auth.clone();
            let cancelled = handle.token.clone();
            let created = Arc::clone(created);
            crate::tasks::spawn(async move {
                let reply = this
                    .post_form(&path, &form, &auth, &CancellationToken::new())
                    .await;
                if let Ok(challenge) = &reply {
                    let id = challenge.id.0.clone().unwrap_or_default();
                    let cancel = {
                        let mut unclaimed = crate::tasks::lock(&created);
                        if cancelled.is_cancelled() {
                            true
                        } else {
                            *unclaimed = Some((id.clone(), auth.clone()));
                            false
                        }
                    };
                    if cancel {
                        this.cancel_challenge(&id, &auth).await;
                    }
                }
                reply
            })
        };
        let reply = creation
            .await
            .map_err(|_| CoreError::new(kchess_contracts::said::THE_CHALLENGE_COULD_NOT_BE_SENT))?;
        let unclaimed = crate::tasks::lock(created).take();
        let challenge = match reply {
            Ok(challenge) => challenge,
            Err(_) if handle.token.is_cancelled() => {
                return Err(crate::lichess::aborted());
            }
            Err(cause) => {
                if cause.kind == Some(ErrorKind::Refused) {
                    return Err(CoreError::new(
                        kchess_contracts::said::lichess_rejected_this_challenge_the_board_api(
                            perf.to_string(),
                            label.to_string(),
                            cause.message.clone(),
                        ),
                    ));
                }
                return Err(cause);
            }
        };
        let id = challenge.id.0.clone().unwrap_or_default();
        let kept = {
            let mut st = self.st();
            let kept = !handle.token.is_cancelled();
            if kept && st.live.is_none() {
                st.pending_challenge = Some(id.clone()).filter(|id| !id.is_empty());
            }
            kept
        };
        if !kept {
            if let Some((id, auth)) = unclaimed {
                let this = self.clone();
                crate::tasks::spawn(async move { this.cancel_challenge(&id, &auth).await });
            }
            return Err(crate::lichess::aborted());
        }
        Ok(StartResult {
            id: Some(id),
            url: challenge.url.0,
            seeking: None,
            correspondence: None,
        })
    }

    fn seek(&self, options: &OnlineOptions, auth: Auth) -> StartResult {
        let seek = {
            let mut st = self.st();
            let seek = self.next_handle(&mut st);
            st.game_controller = Some(seek.clone());
            seek
        };
        let mut form: Vec<(&'static str, String)> = vec![
            ("time", options.minutes.to_string()),
            ("increment", options.increment.to_string()),
        ];
        form.extend(game_body(options));
        let request = StreamRequest {
            method: reqwest::Method::POST,
            path: "/api/board/seek".into(),
            query: Vec::new(),
            auth,
            form: Some(form),
            keep_alive: Some(crate::lichess::stream::SEEK_KEEP_ALIVE),
        };
        let emit_self = self.clone();
        let emit: Emitter = Arc::new(move |event| {
            emit_self.emit(CoreEvent::OnlineEvent(ServerEvent::read(&event)))
        });
        let mut options_listen = self.listen_options(Lane::Seek, false, None, None);
        options_listen.refused = Some(&SEEK_REJECTED);
        let listen_self = self.clone();
        crate::tasks::spawn(async move {
            listen_self
                .listen(request, seek.token, emit, options_listen)
                .await;
        });
        StartResult {
            id: None,
            url: None,
            seeking: Some(true),
            correspondence: None,
        }
    }

    async fn create_correspondence(
        &self,
        options: &OnlineOptions,
        auth: &Auth,
        cancel: &CancellationToken,
        target: &str,
    ) -> CoreResult<StartResult> {
        let days = options.days.unwrap_or_default();
        if let Some(level) = options.ai_level {
            let form = ai_body(options, level, Some(days));
            let created = self
                .post_form("/api/challenge/ai", &form, auth, cancel)
                .await?;
            return Ok(StartResult {
                id: created.id.0,
                url: None,
                seeking: None,
                correspondence: None,
            });
        }
        let mut form: Vec<(&'static str, String)> = vec![("days", days.to_string())];
        form.extend(game_body(options));
        let path = if target.is_empty() {
            "/api/board/seek".to_string()
        } else {
            format!("/api/challenge/{}", path_segment(target))
        };
        let created = self.post_form(&path, &form, auth, cancel).await?;
        Ok(StartResult {
            id: created.id.0,
            url: created.url.0,
            seeking: None,
            correspondence: None,
        })
    }

    async fn post_form(
        &self,
        path: &str,
        form: &[(&str, String)],
        auth: &Auth,
        cancel: &CancellationToken,
    ) -> CoreResult<NewChallenge> {
        self.inner
            .lichess
            .client()
            .post(path, auth)
            .form(form)
            .lane(RequestLane::Asked)
            .cancel(cancel)
            .read_json::<Object<NewChallenge>>()
            .await
            .map(|created| created.0.unwrap_or_default())
    }

    pub(super) async fn cancel_challenge(&self, id: &str, auth: &Auth) {
        self.started_elsewhere(id, false);
        let path = format!("/api/challenge/{}/cancel", path_segment(id));
        let withdrawn = super::RETRY
            .run(CoreError::is_transient, || async {
                self.challenge_post(auth, &path, &[])
                    .await
                    .inspect_err(|cause| {
                        self.log(
                            Level::Debug,
                            format!("Challenge cancel failed: {id} {}", cause.message),
                        );
                    })
            })
            .await;
        let cause = match withdrawn {
            Ok(()) => return self.finished_elsewhere(id),
            Err(cause) => cause,
        };
        if cause.kind == Some(ErrorKind::NotFound) {
            let shown = self
                .inner
                .lichess
                .client()
                .get(&format!("/api/challenge/{}/show", path_segment(id)), auth)
                .read_json::<Object<ShownStatus>>()
                .await;
            if let Ok(shown) = shown
                && shown.0.and_then(|shown| shown.status.0).as_deref() != Some("accepted")
            {
                return self.finished_elsewhere(id);
            }
        }
        self.ongoing_changed();
    }

    async fn challenge_post(
        &self,
        auth: &Auth,
        path: &str,
        form: &[(&str, &str)],
    ) -> CoreResult<()> {
        self.inner
            .lichess
            .client()
            .post(path, auth)
            .form(form)
            .lane(RequestLane::Asked)
            .read_json::<Value>()
            .await
            .map(|_| ())
    }

    pub async fn accept_challenge(&self, challenge: &ChallengeInfo) -> CoreResult<()> {
        let live = matches!(challenge.time_control, TimeControl::Clock { .. });
        if live {
            let st = self.st();
            if st.realtime_live() {
                return Err(CoreError::new(
                    kchess_contracts::said::FINISH_THE_GAME_ON_THE_BOARD_BEFORE_2,
                ));
            }
        }
        let auth = self
            .inner
            .lichess
            .signed_in(&challenge.account, kchess_contracts::types::UsageKind::Play)
            .await?;
        let path = format!("/api/challenge/{}/accept", path_segment(&challenge.id));
        self.challenge_post(&auth, &path, &[]).await?;
        if live {
            let attached = self.attach(&challenge.account, &challenge.id).await;
            if attached.is_err() && {
                let st = self.st();
                st.realtime_live() && !st.is_live(&challenge.id)
            } {
                self.started_elsewhere(&challenge.id, false);
                self.ongoing_changed();
            }
            attached
        } else {
            self.ongoing_changed();
            Ok(())
        }
    }

    pub async fn decline_challenge(
        &self,
        challenge: &ChallengeInfo,
        reason: &str,
    ) -> CoreResult<()> {
        let auth = self
            .inner
            .lichess
            .signed_in(&challenge.account, kchess_contracts::types::UsageKind::Play)
            .await?;
        let path = format!("/api/challenge/{}/decline", path_segment(&challenge.id));
        self.challenge_post(&auth, &path, &[("reason", reason)])
            .await
    }

    pub async fn withdraw_challenge(&self, challenge: &ChallengeInfo) -> CoreResult<()> {
        let auth = self
            .inner
            .lichess
            .signed_in(&challenge.account, kchess_contracts::types::UsageKind::Play)
            .await?;
        let waited_for = self
            .st()
            .pending_challenge
            .take_if(|pending| *pending == challenge.id)
            .is_some();
        if waited_for {
            self.share(Shared::seek_ended);
        }
        let path = format!("/api/challenge/{}/cancel", path_segment(&challenge.id));
        self.challenge_post(&auth, &path, &[]).await
    }
}

fn ai_body(options: &OnlineOptions, level: u8, days: Option<u32>) -> Vec<(&'static str, String)> {
    let mut form: Vec<(&'static str, String)> = vec![("level", level.to_string())];
    match days {
        Some(days) => form.push(("days", days.to_string())),
        None => form.extend([
            ("clock.limit", (options.minutes * 60).to_string()),
            ("clock.increment", options.increment.to_string()),
        ]),
    }
    form.extend(
        game_body(options)
            .into_iter()
            .filter(|(key, _)| *key != "rated"),
    );
    form
}

struct Abandoned {
    session: OnlineSession,
    handle: Option<Handle>,
    created: Created,
}

type Created = Arc<std::sync::Mutex<Option<(String, Auth)>>>;

impl Drop for Abandoned {
    fn drop(&mut self) {
        if let Some(handle) = self.handle.take() {
            self.session.end_start(&handle);
            let unclaimed = crate::tasks::lock(&self.created).take();
            if let Some((id, auth)) = unclaimed {
                let session = self.session.clone();
                crate::tasks::spawn(async move { session.cancel_challenge(&id, &auth).await });
            }
        }
    }
}
