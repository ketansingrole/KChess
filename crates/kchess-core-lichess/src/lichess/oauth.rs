use std::collections::HashMap;
use std::time::Duration;

use base64::Engine as _;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use serde::Deserialize;
use sha2::{Digest, Sha256};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio_util::sync::CancellationToken;

use super::accounts::Lichess;
use crate::host::Level;
use kchess_contracts::error::{CoreError, Result as CoreResult};
use kchess_contracts::types::{LichessServer, LoginCheck, UsageKind};

pub(crate) const OAUTH_CLIENT_ID: &str = "kchess-desktop";

pub(crate) const CALLBACK_TIMEOUT: Duration = Duration::from_secs(300);
const HEAD_TIMEOUT: Duration = Duration::from_secs(5);
const HEAD_LIMIT: usize = 8192;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Pkce {
    pub verifier: String,
    pub challenge: String,
}

fn random_bytes<const N: usize>() -> CoreResult<[u8; N]> {
    let mut bytes = [0u8; N];
    getrandom::fill(&mut bytes).map_err(|cause| {
        CoreError::caused_by(kchess_contracts::said::RANDOM_BYTES_ARE_UNAVAILABLE, cause)
    })?;
    Ok(bytes)
}

pub fn new_pkce() -> CoreResult<Pkce> {
    let verifier = URL_SAFE_NO_PAD.encode(random_bytes::<32>()?);
    let challenge = URL_SAFE_NO_PAD.encode(Sha256::digest(verifier.as_bytes()));
    Ok(Pkce {
        verifier,
        challenge,
    })
}

pub fn new_state() -> CoreResult<String> {
    Ok(URL_SAFE_NO_PAD.encode(random_bytes::<24>()?))
}

pub(crate) fn authorize_url(
    base: &str,
    redirect: &str,
    challenge: &str,
    state: &str,
    scopes: &[&str],
) -> CoreResult<String> {
    let mut url = reqwest::Url::parse(&format!("{base}/oauth")).map_err(|cause| {
        CoreError::caused_by(kchess_contracts::said::INVALID_LICHESS_URL, cause)
    })?;
    url.query_pairs_mut()
        .append_pair("response_type", "code")
        .append_pair("client_id", OAUTH_CLIENT_ID)
        .append_pair("redirect_uri", redirect)
        .append_pair("scope", &scopes.join(" "))
        .append_pair("code_challenge_method", "S256")
        .append_pair("code_challenge", challenge)
        .append_pair("state", state);
    Ok(url.into())
}

mod page;
pub mod scopes;
pub use page::{callback_page, connection_page};
pub use scopes::{FEATURE_SCOPES, SIGN_IN_SCOPES, every_scope};

pub struct Callback {
    path: String,
    state: Option<String>,
    pub code: Option<String>,
    pub client_id: Option<String>,
}

fn parse_target(target: &str) -> Option<Callback> {
    let url = reqwest::Url::parse(&format!("http://127.0.0.1{target}")).ok()?;
    let first = |name: &str| {
        url.query_pairs()
            .find(|(key, _)| key == name)
            .map(|(_, value)| value.into_owned())
    };
    Some(Callback {
        path: url.path().to_string(),
        state: first("state"),
        code: first("code").filter(|code| !code.is_empty()),
        client_id: first("client_id").filter(|id| !id.is_empty()),
    })
}

fn request_target(head: &[u8]) -> Option<String> {
    let text = String::from_utf8_lossy(head);
    let line = text.lines().next()?;
    line.split_whitespace().nth(1).map(str::to_string)
}

fn accept_language(head: &[u8]) -> String {
    String::from_utf8_lossy(head)
        .lines()
        .skip(1)
        .find_map(|line| {
            let (name, value) = line.split_once(':')?;
            name.trim()
                .eq_ignore_ascii_case("accept-language")
                .then(|| value.trim().to_string())
        })
        .unwrap_or_default()
}

async fn read_head(socket: &mut TcpStream) -> std::io::Result<Vec<u8>> {
    let mut head = Vec::new();
    let mut chunk = [0u8; 1024];
    loop {
        let read = socket.read(&mut chunk).await?;
        if read == 0 {
            break;
        }
        head.extend_from_slice(&chunk[..read]);
        if head.windows(4).any(|window| window == b"\r\n\r\n") || head.len() > HEAD_LIMIT {
            break;
        }
    }
    Ok(head)
}

fn not_found() -> &'static [u8] {
    b"HTTP/1.1 404 Not Found\r\nConnection: close\r\nContent-Length: 0\r\n\r\n"
}

fn page_response(status: u16, body: &str) -> Vec<u8> {
    let reason = if status == 200 { "OK" } else { "Bad Request" };
    format!(
        "HTTP/1.1 {status} {reason}\r\n\
         Content-Type: text/html; charset=utf-8\r\n\
         Cache-Control: no-store\r\n\
         Referrer-Policy: no-referrer\r\n\
         Content-Security-Policy: default-src 'none'; style-src 'unsafe-inline'; base-uri 'none'; frame-ancestors 'none'\r\n\
         X-Content-Type-Options: nosniff\r\n\
         Connection: close\r\n\
         Content-Length: {}\r\n\r\n{body}",
        body.len()
    )
    .into_bytes()
}

fn hand_back(mut socket: TcpStream) {
    crate::tasks::spawn(async move { crate::loopback::close_after_client(&mut socket).await });
}

pub struct Redirect<'a> {
    pub path: &'a str,
    pub state: &'a str,
    pub page: &'a (dyn Fn(bool, &str) -> String + Sync),
    pub timed_out: kchess_contracts::said::Said,
    pub timeout: Duration,
}

pub async fn wait_for_redirect(
    listener: &TcpListener,
    redirect: Redirect<'_>,
    cancel: &CancellationToken,
    on_return: &(dyn Fn() + Sync),
) -> CoreResult<Callback> {
    let Redirect {
        path,
        state,
        page,
        timed_out,
        timeout,
    } = redirect;
    let deadline = tokio::time::sleep(timeout);
    tokio::pin!(deadline);
    let mut heads = tokio::task::JoinSet::new();
    loop {
        let (mut socket, head) = tokio::select! {
            _ = cancel.cancelled() => return Err(CoreError::aborted(kchess_contracts::said::CORE_CLOSED)),
            _ = &mut deadline => return Err(CoreError::new(timed_out.clone())),
            accepted = listener.accept(), if heads.len() < PENDING_HEADS => {
                let (mut socket, _) = accepted.map_err(|cause| {
                    CoreError::caused_by(kchess_contracts::said::COULD_NOT_START_THE_LICHESS_SIGN_IN, cause)
                })?;
                heads.spawn(async move {
                    let head = tokio::time::timeout(HEAD_TIMEOUT, read_head(&mut socket)).await;
                    (socket, head)
                });
                continue;
            }
            Some(read) = heads.join_next() => match read {
                Ok(read) => read,
                Err(_) => continue,
            },
        };
        let Ok(Ok(head)) = head else {
            let _ = socket.shutdown().await;
            continue;
        };
        let callback = request_target(&head)
            .as_deref()
            .and_then(parse_target)
            .filter(|callback| {
                callback.path == path
                    && callback
                        .state
                        .as_deref()
                        .is_some_and(|given| same_secret_in_constant_time(given, state))
            });
        let Some(callback) = callback else {
            let _ = socket.write_all(not_found()).await;
            hand_back(socket);
            continue;
        };
        on_return();
        let authorized = callback.code.is_some();
        let status = if authorized { 200 } else { 400 };
        let _ = socket
            .write_all(&page_response(
                status,
                &page(authorized, &accept_language(&head)),
            ))
            .await;
        hand_back(socket);
        return Ok(callback);
    }
}

const PENDING_HEADS: usize = 16;

fn same_secret_in_constant_time(a: &str, b: &str) -> bool {
    a.len() == b.len()
        && a.bytes()
            .zip(b.bytes())
            .fold(0u8, |difference, (x, y)| difference | (x ^ y))
            == 0
}

pub(crate) async fn wait_for_callback(
    listener: &TcpListener,
    state: &str,
    timeout: Duration,
    cancel: &CancellationToken,
    on_return: &(dyn Fn() + Sync),
) -> CoreResult<String> {
    let redirect = Redirect {
        path: "/callback",
        state,
        page: &callback_page,
        timed_out: kchess_contracts::said::LICHESS_LOGIN_TIMED_OUT,
        timeout,
    };
    let callback = wait_for_redirect(listener, redirect, cancel, on_return).await?;
    callback
        .code
        .ok_or_else(|| CoreError::new(kchess_contracts::said::LICHESS_LOGIN_WAS_NOT_COMPLETED))
}

#[derive(Deserialize)]
struct TokenResponse {
    access_token: String,
}

#[derive(Deserialize)]
struct AccountResponse {
    username: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Connected {
    pub username: String,
}

impl Lichess {
    pub async fn connect_lichess(
        &self,
        on_return: Option<&(dyn Fn() + Sync)>,
    ) -> CoreResult<Connected> {
        self.connect_lichess_within(on_return, CALLBACK_TIMEOUT)
            .await
    }

    #[doc(hidden)]
    pub async fn connect_lichess_within(
        &self,
        on_return: Option<&(dyn Fn() + Sync)>,
        timeout: Duration,
    ) -> CoreResult<Connected> {
        let epoch = self.login_epoch();
        let pkce = new_pkce()?;
        let state = new_state()?;
        let listener = TcpListener::bind("127.0.0.1:0").await.map_err(|cause| {
            CoreError::caused_by(
                kchess_contracts::said::COULD_NOT_START_THE_LICHESS_SIGN_IN,
                cause,
            )
        })?;
        let port = listener
            .local_addr()
            .map_err(|cause| {
                CoreError::caused_by(
                    kchess_contracts::said::COULD_NOT_START_THE_LICHESS_SIGN_IN,
                    cause,
                )
            })?
            .port();
        let redirect = format!("http://127.0.0.1:{port}/callback");
        let scopes = self.scopes_to_ask().await;
        let url = authorize_url(
            self.client().base(),
            &redirect,
            &pkce.challenge,
            &state,
            &scopes,
        )?;
        let noop = || {};
        let on_return: &(dyn Fn() + Sync) = on_return.unwrap_or(&noop);
        let cancel = self.lifetime().clone();
        let opening = async {
            match self.capabilities().open_external(&url).await {
                Ok(()) => std::future::pending::<CoreResult<String>>().await,
                Err(cause) => {
                    self.host().log(
                        Level::Warn,
                        "lichess",
                        &format!("Could not open Lichess login page: {}", cause.message),
                    );
                    Err(cause)
                }
            }
        };
        let code = tokio::select! {
            answer = wait_for_callback(&listener, &state, timeout, &cancel, on_return) => answer?,
            answer = opening => answer?,
        };
        if let Err(cause) = self.capabilities().focus().await {
            self.host().log(
                Level::Warn,
                "lichess",
                &format!("Could not bring KChess forward: {}", cause.message),
            );
        }
        let anonymous = self.anonymous(UsageKind::Other);
        let token: TokenResponse = self
            .client()
            .post("/api/token", &anonymous)
            .form(&[
                ("grant_type", "authorization_code"),
                ("code", code.as_str()),
                ("redirect_uri", redirect.as_str()),
                ("client_id", OAUTH_CLIENT_ID),
                ("code_verifier", pkce.verifier.as_str()),
            ])
            .cancel(&cancel)
            .read_json()
            .await?;
        let account: AccountResponse = self
            .client()
            .get(
                "/api/account",
                &anonymous.with_token(token.access_token.as_str()),
            )
            .cancel(&cancel)
            .read_json()
            .await?;
        self.save_login(&account.username, &token.access_token, epoch)
            .await?;
        Ok(Connected {
            username: account.username,
        })
    }

    async fn save_login(&self, username: &str, token: &str, epoch: u64) -> CoreResult<()> {
        if epoch != self.login_epoch() {
            return Err(CoreError::new(
                kchess_contracts::said::LOGIN_WAS_CANCELLED_BY_LOGOUT,
            ));
        }
        if !self.capabilities().secrets_available().await? {
            return Err(CoreError::new(
                kchess_contracts::said::OS_CREDENTIAL_ENCRYPTION_IS_UNAVAILABLE,
            ));
        }
        let ciphertext = self.capabilities().encrypt(token).await?;
        let current = || epoch == self.login_epoch();
        self.store()
            .save_login(username, &ciphertext, &current)
            .await
    }

    pub async fn server_version(&self) -> CoreResult<LichessServer> {
        let answer: VersionAnswer = self
            .client()
            .get("/api/version", &self.anonymous(UsageKind::Other))
            .read_json()
            .await?;
        Ok(answer.server)
    }

    pub async fn login_checks(&self) -> CoreResult<Vec<LoginCheck>> {
        Ok(self
            .granted_scopes()
            .await?
            .into_iter()
            .filter_map(|(username, granted)| {
                let missing = scopes::missing_sign_in_scopes(granted.as_deref());
                (!missing.is_empty()).then_some(LoginCheck { username, missing })
            })
            .collect())
    }

    async fn granted_scopes(&self) -> CoreResult<Vec<(String, Option<String>)>> {
        let mut logins = Vec::new();
        for account in self.connected_accounts().await? {
            if let Ok(Some(token)) = self.stored_login(&account).await {
                logins.push((account, token));
            }
        }
        if logins.is_empty() {
            return Ok(Vec::new());
        }
        let tokens: Vec<&str> = logins.iter().map(|(_, token)| token.as_str()).collect();
        let answer: HashMap<String, Option<TokenInfo>> = self
            .client()
            .post("/api/token/test", &self.anonymous(UsageKind::Other))
            .text(tokens.join(","))
            .read_json()
            .await?;
        Ok(logins
            .into_iter()
            .map(|(username, token)| {
                let granted = answer.get(&token).cloned().flatten();
                (username, granted.map(|info| info.scopes))
            })
            .collect())
    }

    async fn scopes_to_ask(&self) -> Vec<&'static str> {
        let granted: Vec<String> = match self.granted_scopes().await {
            Ok(logins) => logins
                .into_iter()
                .filter_map(|(_, granted)| granted)
                .flat_map(|granted| {
                    granted
                        .split(',')
                        .map(|scope| scope.trim().to_string())
                        .collect::<Vec<_>>()
                })
                .collect(),
            Err(cause) => {
                self.host().log(
                    Level::Warn,
                    "lichess",
                    &format!("Could not read the permissions granted: {}", cause.message),
                );
                Vec::new()
            }
        };
        scopes::scopes_to_ask(&granted, &self.client().policy().wanted_scopes().wanted())
    }
}

#[derive(Deserialize)]
struct VersionAnswer {
    server: LichessServer,
}

#[derive(Deserialize, Clone)]
struct TokenInfo {
    #[serde(default)]
    scopes: String,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_challenge_is_the_s256_of_the_verifier() {
        let pkce = new_pkce().unwrap();
        assert_eq!(pkce.verifier.len(), 43);
        let expected = URL_SAFE_NO_PAD.encode(Sha256::digest(pkce.verifier.as_bytes()));
        assert_eq!(pkce.challenge, expected);
        assert_ne!(new_pkce().unwrap().verifier, pkce.verifier);
    }

    #[test]
    fn the_authorize_url_carries_the_login_parameters_in_order() {
        let url = authorize_url(
            "https://lichess.org",
            "http://127.0.0.1:4000/callback",
            "CH",
            "ST",
            &SIGN_IN_SCOPES,
        )
        .unwrap();
        assert!(
            url.starts_with(
                "https://lichess.org/oauth?response_type=code&client_id=kchess-desktop"
            )
        );
        assert!(url.contains("code_challenge_method=S256"));
        assert!(url.contains("state=ST"));
        assert!(
            url.contains("follow%3Aread")
                || url.contains("follow:read")
                || url.contains("follow%3aread")
        );
    }

    #[test]
    fn callback_targets_are_parsed() {
        let callback = parse_target("/callback?code=abc&state=xyz").unwrap();
        assert_eq!(callback.path, "/callback");
        assert_eq!(callback.state.as_deref(), Some("xyz"));
        assert_eq!(callback.code.as_deref(), Some("abc"));
        assert_eq!(parse_target("/callback?state=x&code=").unwrap().code, None);
    }

    #[test]
    fn the_state_compares_whole() {
        assert!(same_secret_in_constant_time("abc", "abc"));
        assert!(!same_secret_in_constant_time("abc", "abd"));
        assert!(!same_secret_in_constant_time("abc", "ab"));
    }
}
