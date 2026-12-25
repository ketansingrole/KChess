use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::time::Duration;
use tokio::net::TcpListener;

use kchess_contracts::check::{AiModelName, Moves};
use kchess_contracts::core_api::{AiApi, Assist, EngineApi};
use kchess_contracts::types::{
    AiConnection, AiEffort, AiExplanation, AiKind, AiModelList, AiRequest, BestMoveOptions,
    BestMoveOptionsFields, EngineLevel,
};

use crate::ai::{
    Attempt, CALLBACK_PATH, FIRST_PORT, Model, Problem, Refusal, Tokens, new_host_id, valid_host_id,
};
use crate::core::Core;
use crate::host::Level;
use crate::lichess::oauth::{
    Redirect, connection_page, look, new_pkce, new_state, wait_for_redirect,
};
use crate::time::now_ms;
use kchess_contracts::error::{CoreError, Result};
use kchess_delta::hex;
use kchess_domain::coach::{self, Brief};
use kchess_domain::tactics::Mates;

const CALLBACK_CLOSED: kchess_contracts::said::Said =
    kchess_contracts::said::COULD_NOT_START_THE_CHATGPT_SIGN_IN_COULD_NOT_LISTEN;

const SIGN_IN_TIMEOUT: Duration = Duration::from_secs(300);
const UNREADABLE: kchess_contracts::said::Said =
    kchess_contracts::said::THE_CHATGPT_CONNECTION_SAVED_IN_THIS_PROFILE;
const REFUTATION_MOVETIME_MS: u64 = 500;

#[derive(Serialize, Deserialize, Default, Debug, Clone)]
#[serde(rename_all = "camelCase", default)]
struct Connection {
    host_id: String,
    client_id: Option<String>,
    email: Option<String>,
    sealed: Option<String>,
    model: Option<String>,
    effort: Option<AiEffort>,
    effort_refused: bool,
}

async fn save_connection(
    database: &std::sync::Arc<crate::store::Database>,
    connection: &Connection,
) -> Result<()> {
    let value = serde_json::to_value(connection).map_err(|_| {
        CoreError::new(kchess_contracts::said::CHATGPT_CONNECTION_COULD_NOT_BE_SAVED)
    })?;
    database
        .write_async(move |ctx| crate::store::ai::save_connection(ctx, &value))
        .await
}

fn registered_client(known: Option<&String>, issued: Option<String>) -> Result<String> {
    match (known, issued) {
        (Some(known), Some(issued)) if *known != issued => Err(CoreError::new(
            kchess_contracts::said::CHATGPT_RETURNED_A_DIFFERENT_REGISTRATION,
        )),
        (Some(known), _) => Ok(known.clone()),
        (None, Some(issued)) if issued != "dynamic_agent_client" => Ok(issued),
        _ => Err(CoreError::new(
            kchess_contracts::said::CHATGPT_REGISTRATION_DID_NOT_FINISH,
        )),
    }
}

async fn seal(capabilities: &crate::capabilities::Capabilities, tokens: &Tokens) -> Result<String> {
    let text = serde_json::to_string(tokens).map_err(|_| {
        CoreError::new(kchess_contracts::said::CHATGPT_CONNECTION_COULD_NOT_BE_SAVED)
    })?;
    capabilities.encrypt(&text).await
}

struct Renewal {
    ai: std::sync::Arc<crate::ai::Ai>,
    capabilities: std::sync::Arc<crate::capabilities::Capabilities>,
    database: std::sync::Arc<crate::store::Database>,
    host: std::sync::Arc<dyn crate::host::Host>,
}

impl Renewal {
    async fn run(
        self,
        mut connection: Connection,
        tokens: Tokens,
        client_id: String,
        now: f64,
    ) -> std::result::Result<String, Refusal> {
        let unavailable = |detail: &str| Refusal {
            problem: Problem::Unavailable,
            detail: detail.to_string(),
        };
        match self.ai.refresh(&tokens, &client_id, now).await {
            Ok(renewed) => {
                connection.sealed = Some(
                    seal(&self.capabilities, &renewed)
                        .await
                        .map_err(|_| unavailable("seal"))?,
                );
                save_connection(&self.database, &connection)
                    .await
                    .map_err(|_| unavailable("save"))?;
                Ok(renewed.access)
            }
            Err(refusal) => {
                if refusal.problem == Problem::Connect {
                    connection.sealed = None;
                    if let Err(cause) = save_connection(&self.database, &connection).await {
                        self.host.log(
                            Level::Warn,
                            "ai",
                            &format!("Save failed: {}", cause.message),
                        );
                    }
                }
                Err(refusal)
            }
        }
    }
}

fn explanation_key(model: &str, brief: &Brief) -> String {
    hex(Sha256::digest(format!("{model}\n{}", brief.input).as_bytes()).as_slice())
}

fn problem(refusal: Problem) -> AiExplanation {
    AiExplanation::Refused { problem: refusal }
}

impl Core {
    async fn ai_connection(&self) -> Result<Connection> {
        let stored = self
            .database
            .read_async(crate::store::ai::connection)
            .await?;
        let Some(text) = stored else {
            return Ok(Connection::default());
        };
        serde_json::from_str(&text).map_err(|cause| {
            self.host
                .log(Level::Warn, "ai", &format!("{UNREADABLE} {cause}"));
            CoreError::new(UNREADABLE)
        })
    }

    async fn save_ai_connection(&self, connection: &Connection) -> Result<()> {
        save_connection(&self.database, connection).await
    }

    async fn seal_tokens(&self, tokens: &Tokens) -> Result<String> {
        seal(&self.capabilities, tokens).await
    }

    async fn ai_access(&self) -> std::result::Result<String, Refusal> {
        let unavailable = |detail: &str| Refusal {
            problem: Problem::Unavailable,
            detail: detail.to_string(),
        };
        let renewing = std::sync::Arc::clone(&self.ai.refreshing)
            .lock_owned()
            .await;
        let connection = self
            .ai_connection()
            .await
            .map_err(|_| unavailable("read"))?;
        let (Some(sealed), Some(client_id)) =
            (connection.sealed.clone(), connection.client_id.clone())
        else {
            return Err(Refusal {
                problem: Problem::Connect,
                detail: "not connected".into(),
            });
        };
        let text = self
            .capabilities
            .decrypt(&sealed)
            .await
            .map_err(|_| unavailable("locked"))?;
        let tokens: Tokens = serde_json::from_str(&text).map_err(|_| unavailable("tokens"))?;
        let now = now_ms() as f64;
        if tokens.fresh(now) {
            return Ok(tokens.access);
        }
        let renewal = Renewal {
            ai: std::sync::Arc::clone(&self.ai),
            capabilities: std::sync::Arc::clone(&self.capabilities),
            database: std::sync::Arc::clone(&self.database),
            host: std::sync::Arc::clone(&self.host),
        };
        let Some(renewing) = self.ai.renew(async move {
            let _renewing = renewing;
            renewal.run(connection, tokens, client_id, now).await
        }) else {
            return Err(unavailable("closing"));
        };
        renewing
            .await
            .unwrap_or_else(|_| Err(unavailable("stopped")))
    }

    async fn ai_sign_in(&self) -> Result<AiConnection> {
        let disconnects = *self.ai.refreshing.lock().await;
        let mut connection = self.ai_connection().await?;
        if !valid_host_id(&connection.host_id) {
            connection.host_id = new_host_id()?;
            self.save_ai_connection(&connection).await?;
        }
        let pkce = new_pkce()?;
        let (state, nonce) = (new_state()?, new_state()?);
        let listener = match TcpListener::bind(("127.0.0.1", self.ai.callback_port())).await {
            Ok(listener) => listener,
            Err(_) if connection.client_id.is_some() => TcpListener::bind("127.0.0.1:0")
                .await
                .map_err(|cause| CoreError::caused_by(CALLBACK_CLOSED, cause))?,
            Err(_) => {
                return Err(CoreError::new(
                    kchess_contracts::said::port_is_busy_close_what_uses_it(FIRST_PORT.to_string()),
                ));
            }
        };
        let port = listener
            .local_addr()
            .map_err(|cause| CoreError::caused_by(CALLBACK_CLOSED, cause))?
            .port();
        let redirect = format!("http://127.0.0.1:{port}{CALLBACK_PATH}");
        let url = self.ai.authorize_url(&Attempt {
            client_id: connection.client_id.as_deref(),
            host_id: &connection.host_id,
            redirect: &redirect,
            state: &state,
            nonce: &nonce,
            challenge: &pkce.challenge,
        })?;
        let look = look();
        let page = |authorized: bool, accept_language: &str| {
            connection_page(authorized, &look, "ChatGPT", accept_language)
        };
        let opening = async {
            self.capabilities.open_external(&url).await?;
            std::future::pending::<Result<crate::lichess::oauth::Callback>>().await
        };
        let returned = tokio::select! {
            returned = wait_for_redirect(
                &listener,
                Redirect {
                    path: CALLBACK_PATH,
                    state: &state,
                    page: &page,
                    timed_out: kchess_contracts::said::CHATGPT_SIGN_IN_TIMED_OUT,
                    timeout: SIGN_IN_TIMEOUT,
                },
                self.ai.lifetime(),
                &|| {},
            ) => returned?,
            failed = opening => failed?,
        };
        if let Err(cause) = self.capabilities.focus().await {
            self.host.log(
                Level::Warn,
                "ai",
                &format!("Could not focus: {}", cause.message),
            );
        }
        let code = returned
            .code
            .ok_or_else(|| CoreError::new(kchess_contracts::said::CHATGPT_SIGN_IN_WAS_CANCELLED))?;
        let client_id = registered_client(connection.client_id.as_ref(), returned.client_id)?;
        let signed = self
            .ai
            .exchange(
                &code,
                &pkce.verifier,
                &redirect,
                &client_id,
                &nonce,
                now_ms() as f64,
            )
            .await?;
        let sealed = self.seal_tokens(&signed.tokens).await?;
        let renewing = self.ai.refreshing.lock().await;
        if *renewing != disconnects {
            return Err(CoreError::new(
                kchess_contracts::said::CHATGPT_WAS_DISCONNECTED_DURING_THE_SIGN_IN,
            ));
        }
        let mut saved = self.ai_connection().await?;
        saved.host_id = connection.host_id;
        saved.sealed = Some(sealed);
        saved.client_id = Some(client_id);
        saved.email = signed.identity.email;
        self.save_ai_connection(&saved).await?;
        drop(renewing);
        self.ai_state().await
    }

    async fn ai_model_list(&self) -> std::result::Result<Vec<Model>, Refusal> {
        let asked_by = self.ai_email().await;
        let access = self.ai_access().await?;
        let models = self.ai.models(&access).await?;
        if let Some(email) = self.ai_email().await
            && asked_by.as_ref() == Some(&email)
        {
            self.ai.remember_first_model(email, &models);
        }
        Ok(models)
    }

    async fn ai_email(&self) -> Option<String> {
        self.ai_connection().await.ok()?.email
    }

    async fn ai_state(&self) -> Result<AiConnection> {
        let connection = self.ai_connection().await?;
        Ok(AiConnection {
            connected: connection.sealed.is_some(),
            registered: connection.client_id.is_some(),
            email: connection.email,
            model: connection.model,
            effort: connection.effort.unwrap_or(AiEffort::Auto),
            effort_refused: connection.effort_refused,
        })
    }

    async fn ai_answer(
        &self,
        connection: &mut Connection,
        model: &str,
        brief: &Brief,
    ) -> std::result::Result<String, Refusal> {
        let access = self.ai_access().await?;
        let mut input = brief.input.clone();
        for _ in 0..2 {
            let effort = connection
                .effort
                .filter(|effort| *effort != AiEffort::Auto && !connection.effort_refused)
                .map(AiEffort::as_str);
            let reply = self
                .ai
                .respond(&access, model, effort, brief.instructions, &input)
                .await;
            let text = match reply {
                Err(refusal) if refusal.problem == Problem::Unsupported && effort.is_some() => {
                    let (chosen, refused) = (connection.model.clone(), connection.effort);
                    connection.effort_refused = true;
                    if let Err(cause) = self.refuse_ai_effort(chosen, refused).await {
                        self.host.log(
                            Level::Warn,
                            "ai",
                            &format!("Save failed: {}", cause.message),
                        );
                    }
                    self.ai
                        .respond(&access, model, None, brief.instructions, &input)
                        .await?
                }
                reply => reply?,
            };
            if coach::check_reply(&text, &brief.allowed) {
                return Ok(text.trim().to_string());
            }
            self.host.log(
                Level::Debug,
                "ai",
                "An answer named something outside the facts.",
            );
            input = format!(
                "{}\nYour last answer named something outside these facts. Keep strictly to them.",
                brief.input
            );
        }
        Err(Refusal {
            problem: Problem::Unverified,
            detail: "outside the facts".into(),
        })
    }

    async fn refuse_ai_effort(
        &self,
        model: Option<String>,
        effort: Option<AiEffort>,
    ) -> Result<()> {
        let _renewing = self.ai.refreshing.lock().await;
        let mut connection = self.ai_connection().await?;
        if connection.model != model || connection.effort != effort {
            return Ok(());
        }
        connection.effort_refused = true;
        self.save_ai_connection(&connection).await
    }

    async fn ai_refutation(&self, fen: &str, played: &str) -> Vec<String> {
        let Some(mut after) = kchess_domain::rules::standard_from_fen(fen) else {
            return Vec::new();
        };
        let Some(chosen) = kchess_domain::rules::parse_uci(played)
            .and_then(|uci| kchess_domain::rules::legal_move(&after, uci))
        else {
            return Vec::new();
        };
        kchess_domain::rules::san_and_play(&mut after, chosen);
        let Ok(options) = BestMoveOptions::new(BestMoveOptionsFields {
            fen: Some(kchess_domain::rules::make_fen(&after)),
            movetime: Some(REFUTATION_MOVETIME_MS),
            ..BestMoveOptionsFields::default()
        }) else {
            return Vec::new();
        };
        let reply = async {
            self.assistance_allowed(Assist::Engine)?;
            EngineApi::best_move(self, Moves::default(), EngineLevel::Club, Some(options)).await
        };
        match reply.await {
            Ok(reply) => vec![reply],
            Err(cause) => {
                self.host.log(
                    Level::Debug,
                    "ai",
                    &format!("No refutation: {}", cause.message),
                );
                Vec::new()
            }
        }
    }

    async fn ai_brief(&self, request: &AiRequest) -> Result<Brief> {
        let invalid = || CoreError::new(kchess_contracts::said::THAT_POSITION_CANNOT_BE_EXPLAINED);
        let (fen, moves) = (request.fen.as_str(), &request.moves);
        match request.kind {
            AiKind::Move => {
                let played = request.played.as_deref().ok_or_else(invalid)?;
                let mates = Mates {
                    before: request.mate_before.map(|mate| mate as i32),
                    after: request.mate_after.map(|mate| mate as i32),
                };
                coach::move_brief(fen, played, &request.best, &request.refutation, mates)
                    .map(|(_, brief)| brief)
            }
            AiKind::Nudge => coach::nudge_brief(fen, moves),
            AiKind::Solution => coach::solution_brief(fen, moves),
            AiKind::Wrong => {
                let played = request.played.as_deref().ok_or_else(invalid)?;
                let refutation = self.ai_refutation(fen, played).await;
                coach::wrong_brief(fen, moves, played, &refutation)
            }
        }
        .ok_or_else(invalid)
    }

    async fn saved_explanation(&self, model: &str, brief: &Brief) -> Result<Option<AiExplanation>> {
        let key = explanation_key(model, brief);
        let saved = self
            .database
            .read_async(move |ctx| crate::store::ai::explanation(ctx, &key))
            .await?;
        Ok(match saved {
            Value::String(text) => Some(AiExplanation::Told { text }),
            _ => None,
        })
    }

    async fn explain(&self, request: AiRequest) -> Result<AiExplanation> {
        let brief = self.ai_brief(&request).await?;
        let mut connection = self.ai_connection().await?;
        if connection.sealed.is_none() {
            return Ok(problem(Problem::Connect));
        }
        let known = connection.model.clone().or_else(|| {
            let email = connection.email.as_deref()?;
            self.ai.first_model_of(email)
        });
        if let Some(known) = &known
            && let Some(saved) = self.saved_explanation(known, &brief).await?
        {
            return Ok(saved);
        }
        let model = match connection.model.clone() {
            Some(model) => model,
            None => match self.ai_model_list().await {
                Ok(models) => match models.into_iter().next() {
                    Some(first) => first.slug,
                    None => return Ok(problem(Problem::Ineligible)),
                },
                Err(refusal) => return Ok(problem(refusal.problem)),
            },
        };
        if known.as_ref() != Some(&model)
            && let Some(saved) = self.saved_explanation(&model, &brief).await?
        {
            return Ok(saved);
        }
        match self.ai_answer(&mut connection, &model, &brief).await {
            Ok(text) => {
                let (key, answer) = (json!(explanation_key(&model, &brief)), json!(text));
                let saved = self
                    .database
                    .write_async(move |ctx| crate::store::ai::save_explanation(ctx, key, answer))
                    .await;
                if let Err(cause) = saved {
                    self.host
                        .log(Level::Warn, "ai", &format!("Not saved: {}", cause.message));
                }
                Ok(AiExplanation::Told { text })
            }
            Err(refusal) => {
                self.host
                    .log(Level::Warn, "ai", &format!("Refused: {}", refusal.detail));
                Ok(problem(refusal.problem))
            }
        }
    }
}

impl AiApi for Core {
    async fn ai_status(&self) -> Result<AiConnection> {
        self.ai_state().await
    }

    async fn ai_connect(&self) -> Result<AiConnection> {
        self.ai_sign_in().await
    }

    async fn ai_disconnect(&self) -> Result<AiConnection> {
        let mut renewing = self.ai.refreshing.lock().await;
        *renewing += 1;
        let mut connection = self.ai_connection().await?;
        connection.sealed = None;
        connection.email = None;
        self.save_ai_connection(&connection).await?;
        self.ai_state().await
    }

    async fn ai_models(&self) -> Result<AiModelList> {
        match self.ai_model_list().await {
            Ok(models) => Ok(AiModelList::Listed { models }),
            Err(refusal) => {
                self.host
                    .log(Level::Warn, "ai", &format!("Refused: {}", refusal.detail));
                Ok(AiModelList::Refused {
                    problem: refusal.problem,
                })
            }
        }
    }

    async fn ai_set_options(
        &self,
        model: Option<AiModelName>,
        effort: AiEffort,
    ) -> Result<AiConnection> {
        let _renewing = self.ai.refreshing.lock().await;
        let mut connection = self.ai_connection().await?;
        let model = model.map(AiModelName::into_string);
        let effort = Some(effort);
        connection.effort_refused &= connection.model == model && connection.effort == effort;
        connection.model = model;
        connection.effort = effort;
        self.save_ai_connection(&connection).await?;
        self.ai_state().await
    }

    async fn ai_explain(&self, request: AiRequest) -> Result<AiExplanation> {
        self.explain(request).await
    }
}
