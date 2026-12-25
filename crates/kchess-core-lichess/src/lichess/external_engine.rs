use std::time::Duration;

use futures_util::future::BoxFuture;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use tokio_util::sync::CancellationToken;

use super::accounts::{Lichess, Reply, path_segment};
use super::client::LichessClient;
use super::decode::Loose;
use super::policy::Lane;
use kchess_contracts::error::{CoreError, Result as CoreResult};
use kchess_contracts::types::{LichessEngine, UsageKind};
use kchess_core_base::external_engine::{Acquired, Analysed, ExternalEngineHost, Work};

#[derive(Deserialize, Default)]
#[serde(rename_all = "camelCase")]
struct EngineRaw {
    #[serde(default)]
    id: String,
    #[serde(default)]
    name: Loose<String>,
    #[serde(default)]
    client_secret: Loose<String>,
    #[serde(default)]
    max_threads: Loose<u32>,
    #[serde(default)]
    max_hash: Loose<u32>,
    #[serde(default)]
    variants: Loose<Vec<String>>,
}

#[derive(Clone, Debug)]
pub struct Registered {
    pub engine: LichessEngine,
    pub client_secret: String,
}

impl From<EngineRaw> for Registered {
    fn from(raw: EngineRaw) -> Registered {
        Registered {
            engine: LichessEngine {
                id: raw.id,
                name: raw.name.0.unwrap_or_default(),
                max_threads: raw.max_threads.0.unwrap_or(1),
                max_hash: raw.max_hash.0.unwrap_or(1),
                variants: raw.variants.0.unwrap_or_default(),
                here: false,
            },
            client_secret: raw.client_secret.0.unwrap_or_default(),
        }
    }
}

#[derive(Serialize, Clone, Debug, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct Registration {
    pub name: String,
    pub max_threads: u32,
    pub max_hash: u32,
    pub variants: Vec<String>,
    pub provider_secret: String,
    pub provider_data: String,
}

fn engine_path(id: &str) -> String {
    format!("/api/external-engine/{}", path_segment(id))
}

impl Lichess {
    pub async fn external_engines(&self, account: &str) -> CoreResult<Reply<Vec<Registered>>> {
        self.as_account(account, UsageKind::Analysis, |auth| async move {
            let list: Vec<EngineRaw> = self
                .client()
                .get("/api/external-engine", &auth)
                .read_json()
                .await?;
            Ok(list.into_iter().map(Registered::from).collect())
        })
        .await
    }

    pub async fn external_engine(&self, account: &str, id: &str) -> CoreResult<Reply<Registered>> {
        self.as_account(account, UsageKind::Analysis, |auth| async move {
            let raw: EngineRaw = self
                .client()
                .get(&engine_path(id), &auth)
                .read_json()
                .await?;
            Ok(raw.into())
        })
        .await
    }

    pub async fn register_external_engine(
        &self,
        account: &str,
        registration: &Registration,
    ) -> CoreResult<Reply<Registered>> {
        let body = registration_body(registration)?;
        self.as_account(account, UsageKind::Analysis, |auth| async move {
            let raw: EngineRaw = self
                .client()
                .post("/api/external-engine", &auth)
                .json(&body)
                .read_json()
                .await?;
            Ok(raw.into())
        })
        .await
    }

    pub async fn update_external_engine(
        &self,
        account: &str,
        id: &str,
        registration: &Registration,
    ) -> CoreResult<Reply<Registered>> {
        let body = registration_body(registration)?;
        self.as_account(account, UsageKind::Analysis, |auth| async move {
            let raw: EngineRaw = self
                .client()
                .request(reqwest::Method::PUT, &engine_path(id), &auth)
                .json(&body)
                .read_json()
                .await?;
            Ok(raw.into())
        })
        .await
    }

    pub async fn delete_external_engine(&self, account: &str, id: &str) -> CoreResult<Reply<bool>> {
        self.as_account(account, UsageKind::Analysis, |auth| async move {
            self.client()
                .delete(&engine_path(id), &auth)
                .accept("application/json")
                .send()
                .await
                .map(|()| true)
        })
        .await
    }
}

fn registration_body(registration: &Registration) -> CoreResult<Value> {
    serde_json::to_value(registration)
        .map_err(|_| CoreError::new(kchess_contracts::said::THE_ENGINE_COULD_NOT_BE_REGISTERED))
}

#[derive(Deserialize)]
struct AcquiredRaw {
    id: String,
    work: Work,
    #[serde(default)]
    engine: EngineRaw,
}

#[derive(Clone)]
pub struct EngineHost {
    client: LichessClient,
}

impl EngineHost {
    pub fn new(client: LichessClient) -> EngineHost {
        EngineHost { client }
    }
}

impl ExternalEngineHost for EngineHost {
    fn acquire<'a>(
        &'a self,
        provider_secret: &'a str,
        cancel: &'a CancellationToken,
    ) -> BoxFuture<'a, CoreResult<Option<Acquired>>> {
        Box::pin(async move {
            let auth = self.client.anonymous(UsageKind::Analysis);
            let text = self
                .client
                .post("/api/external-engine/work", &auth)
                .json(&json!({ "providerSecret": provider_secret }))
                .lane(Lane::Provide)
                .cancel(cancel)
                .read_text(None)
                .await?;
            if text.trim().is_empty() {
                return Ok(None);
            }
            let raw: AcquiredRaw = serde_json::from_str(&text).map_err(|_| {
                CoreError::new(kchess_contracts::said::LICHESS_SENT_AN_ANALYSIS_REQUEST_KCHESS_CANT)
            })?;
            Ok(Some(Acquired {
                id: raw.id,
                work: raw.work,
                engine_id: raw.engine.id,
            }))
        })
    }

    fn submit<'a>(
        &'a self,
        id: &'a str,
        body: reqwest::Body,
        cancel: &'a CancellationToken,
    ) -> BoxFuture<'a, CoreResult<()>> {
        Box::pin(async move {
            let auth = self.client.anonymous(UsageKind::Analysis);
            self.client
                .post(
                    &format!("/api/external-engine/work/{}", path_segment(id)),
                    &auth,
                )
                .text_stream(body)
                .lane(Lane::Provide)
                .cancel(cancel)
                .send()
                .await
        })
    }

    fn analyse<'a>(
        &'a self,
        id: &'a str,
        client_secret: &'a str,
        work: &'a Work,
        cancel: &'a CancellationToken,
        on_report: &'a mut (dyn FnMut(Analysed) + Send),
    ) -> BoxFuture<'a, CoreResult<()>> {
        Box::pin(async move {
            let auth = self.client.anonymous(UsageKind::Analysis);
            let body = json!({ "clientSecret": client_secret, "work": work });
            self.client
                .post(
                    &format!("/api/external-engine/{}/analyse", path_segment(id)),
                    &auth,
                )
                .json(&body)
                .accept("application/x-ndjson")
                .lane(Lane::Live)
                .cancel(cancel)
                .lines(
                    || {},
                    |line: &str| {
                        if let Ok(report) = serde_json::from_str::<Analysed>(line) {
                            on_report(report);
                        }
                        Ok(())
                    },
                )
                .await
        })
    }

    fn request_timeout(&self) -> Duration {
        super::policy::REQUEST_TIMEOUT
    }

    fn timed_out(&self) -> CoreError {
        super::policy::timed_out()
    }
}
