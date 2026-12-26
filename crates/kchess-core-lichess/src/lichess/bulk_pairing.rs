use serde::Deserialize;

use super::accounts::{Lichess, Reply, path_segment};
use super::client::{Auth, TextLimit};
use super::settle::settle;
use kchess_contracts::error::{CoreError, ErrorKind, Result as CoreResult};
use kchess_contracts::types::{BulkClock, BulkGame, BulkPairing, Named, NewBulkPairing, UsageKind};
use kchess_domain::variant::Variant;

const GAMES_LIMIT: TextLimit<'static> = TextLimit {
    utf16_units: 20_000_000,
    message: &kchess_contracts::said::THE_BULK_PAIRINGS_GAMES_ARE_TOO_LARGE,
};

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct RawBulk {
    id: String,
    #[serde(default)]
    games: Vec<BulkGame>,
    #[serde(default)]
    variant: Option<String>,
    #[serde(default)]
    clock: Option<BulkClock>,
    #[serde(default)]
    rated: bool,
    #[serde(default)]
    pair_at: i64,
    #[serde(default)]
    paired_at: Option<i64>,
    #[serde(default)]
    start_clocks_at: Option<i64>,
    #[serde(default)]
    scheduled_at: i64,
}

impl From<RawBulk> for BulkPairing {
    fn from(raw: RawBulk) -> BulkPairing {
        BulkPairing {
            id: raw.id,
            games: raw.games,
            variant: raw
                .variant
                .map_or(Named::Known(Variant::Standard), Named::from),
            clock: raw.clock,
            rated: raw.rated,
            pair_at: raw.pair_at,
            paired_at: raw.paired_at,
            start_clocks_at: raw.start_clocks_at,
            scheduled_at: raw.scheduled_at,
        }
    }
}

#[derive(Deserialize)]
struct RawBulks {
    bulks: Vec<RawBulk>,
}

fn bulk_path(id: &str) -> String {
    format!("/api/bulk-pairing/{}", path_segment(id))
}

const CLOCK_SKEW_MS: i64 = 5 * 60_000;

fn made_by(bulk: &RawBulk, pairing: &NewBulkPairing, sent_at: i64) -> bool {
    let same_games = bulk.games.len() == pairing.pairs.len()
        && bulk.games.iter().zip(&pairing.pairs).all(|(game, pair)| {
            game.white.eq_ignore_ascii_case(&pair.white)
                && game.black.eq_ignore_ascii_case(&pair.black)
        });
    let since = sent_at - CLOCK_SKEW_MS;
    same_games
        && bulk.clock == pairing.clock
        && bulk.scheduled_at >= since
        && pairing
            .pair_at
            .map_or(bulk.pair_at >= since, |at| bulk.pair_at == at)
}

fn not_connected(name: &str) -> CoreError {
    CoreError::new(kchess_contracts::said::connect_in_kchess_to_pair_them(
        name.to_string(),
    ))
    .with_kind(ErrorKind::Refused)
}

impl Lichess {
    async fn players_logins(&self, names: &[&str]) -> CoreResult<Vec<String>> {
        let connected = self.connected_accounts().await?;
        let mut logins = Vec::with_capacity(names.len());
        for name in names {
            let account = connected
                .iter()
                .find(|known| known.eq_ignore_ascii_case(name))
                .ok_or_else(|| not_connected(name))?;
            let token = self
                .stored_login(account)
                .await?
                .ok_or_else(|| not_connected(name))?;
            logins.push(token);
        }
        Ok(logins)
    }

    pub async fn bulk_pairings(&self, account: &str) -> CoreResult<Reply<Vec<BulkPairing>>> {
        self.as_account(account, UsageKind::Tournament, |auth| async move {
            let raw: RawBulks = self
                .client()
                .get("/api/bulk-pairing", &auth)
                .read_json()
                .await?;
            Ok(raw.bulks.into_iter().map(BulkPairing::from).collect())
        })
        .await
    }

    pub async fn bulk_pairing(&self, account: &str, id: &str) -> CoreResult<Reply<BulkPairing>> {
        self.as_account(account, UsageKind::Tournament, |auth| async move {
            let raw: RawBulk = self.client().get(&bulk_path(id), &auth).read_json().await?;
            Ok(BulkPairing::from(raw))
        })
        .await
    }

    pub async fn create_bulk_pairing(
        &self,
        account: &str,
        pairing: &NewBulkPairing,
    ) -> CoreResult<Reply<BulkPairing>> {
        let names: Vec<&str> = pairing
            .pairs
            .iter()
            .flat_map(|pair| [pair.white.as_str(), pair.black.as_str()])
            .collect();
        let logins = self.players_logins(&names).await?;
        let players = logins
            .chunks(2)
            .map(|pair| pair.join(":"))
            .collect::<Vec<_>>()
            .join(",");
        let mut form = vec![
            ("players", players),
            ("rated", pairing.rated.to_string()),
            ("variant", pairing.variant.as_str().to_string()),
        ];
        if let Some(clock) = pairing.clock {
            form.push(("clock.limit", clock.limit.to_string()));
            form.push(("clock.increment", clock.increment.to_string()));
        }
        if let Some(days) = pairing.days {
            form.push(("days", days.to_string()));
        }
        if let Some(fen) = &pairing.fen {
            form.push(("fen", fen.clone()));
        }
        if let Some(at) = pairing.pair_at {
            form.push(("pairAt", at.to_string()));
        }
        if let Some(at) = pairing.start_clocks_at {
            form.push(("startClocksAt", at.to_string()));
        }
        if let Some(message) = &pairing.message {
            form.push(("message", message.clone()));
        }
        if !pairing.rules.is_empty() {
            let rules: Vec<&str> = pairing.rules.iter().map(|rule| rule.as_str()).collect();
            form.push(("rules", rules.join(",")));
        }
        self.as_account(account, UsageKind::Tournament, |auth| async move {
            let sent_at = crate::time::now_ms();
            let sent = self
                .client()
                .post("/api/bulk-pairing", &auth)
                .form(&form)
                .read_json::<RawBulk>()
                .await;
            match sent {
                Ok(raw) => Ok(BulkPairing::from(raw)),
                Err(cause) if cause.may_have_been_done() => {
                    self.settle_schedule(&auth, pairing, sent_at, cause).await
                }
                Err(cause) => Err(cause),
            }
        })
        .await
    }

    async fn settle_schedule(
        &self,
        auth: &Auth,
        pairing: &NewBulkPairing,
        sent_at: i64,
        cause: CoreError,
    ) -> CoreResult<BulkPairing> {
        let unsure = kchess_contracts::said::LICHESS_MAY_HAVE_SCHEDULED_THESE_GAMES_CHECK;
        settle(cause, unsure, || async {
            let listed = self
                .client()
                .get("/api/bulk-pairing", auth)
                .read_json::<RawBulks>()
                .await?;
            Ok(listed
                .bulks
                .into_iter()
                .find(|bulk| made_by(bulk, pairing, sent_at))
                .map(BulkPairing::from))
        })
        .await
    }

    pub async fn cancel_bulk_pairing(&self, account: &str, id: &str) -> CoreResult<Reply<bool>> {
        self.as_account(account, UsageKind::Tournament, |auth| async move {
            self.client().delete(&bulk_path(id), &auth).send().await?;
            Ok(true)
        })
        .await
    }

    pub async fn start_bulk_pairing_clocks(
        &self,
        account: &str,
        id: &str,
    ) -> CoreResult<Reply<bool>> {
        self.as_account(account, UsageKind::Tournament, |auth| async move {
            let path = format!("{}/start-clocks", bulk_path(id));
            self.client().post(&path, &auth).send().await?;
            Ok(true)
        })
        .await
    }

    pub async fn bulk_pairing_games(&self, account: &str, id: &str) -> CoreResult<Reply<String>> {
        self.as_account(account, UsageKind::Tournament, |auth| async move {
            let path = format!("{}/games", bulk_path(id));
            self.client()
                .get(&path, &auth)
                .query(&[("clocks", "true"), ("opening", "true")])
                .accept("application/x-chess-pgn")
                .read_text(Some(GAMES_LIMIT))
                .await
        })
        .await
    }

    pub async fn start_game_clocks(
        &self,
        game: &str,
        white: &str,
        black: &str,
    ) -> CoreResult<Reply<bool>> {
        let logins = self.players_logins(&[white, black]).await?;
        self.as_account(white, UsageKind::Play, |auth| async move {
            let path = format!("/api/challenge/{}/start-clocks", path_segment(game));
            self.client()
                .post(&path, &auth)
                .query(&[("token1", &logins[0]), ("token2", &logins[1])])
                .send()
                .await?;
            Ok(true)
        })
        .await
    }
}
