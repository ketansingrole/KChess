use serde::Deserialize;
use serde_json::Value;
use tokio_util::sync::CancellationToken;

use super::listings::{RoundRaw, TourDetailRaw, tour_detail};
use super::{BroadcastRoundRef, BroadcastTourDetail};
use crate::lichess::accounts::{Lichess, path_segment};
use crate::lichess::client::Lane;
use crate::lichess::decode::{Loose, Object, Text, read};
use kchess_contracts::error::{CoreError, Result as CoreResult};
use kchess_contracts::types::{
    BroadcastForm, BroadcastPushed, BroadcastRoundForm, BroadcastScope, BroadcastSourceKind,
    MyBroadcastRound, Reply, UsageKind,
};

const MY_ROUNDS: usize = 100;

#[derive(Deserialize)]
struct MyRoundRaw {
    round: RoundRaw,
    tour: TourNameRaw,
    #[serde(default)]
    study: Loose<StudyRaw>,
}

#[derive(Deserialize)]
struct TourNameRaw {
    id: Text<12>,
    name: Text<200>,
}

#[derive(Default, Deserialize)]
struct StudyRaw {
    #[serde(default)]
    writeable: Loose<bool>,
}

pub async fn my_rounds(
    lichess: &Lichess,
    account: &str,
) -> CoreResult<Reply<Vec<MyBroadcastRound>>> {
    lichess
        .as_account(account, UsageKind::Watch, |auth| async move {
            lichess
                .client()
                .get("/api/broadcast/my-rounds", &auth)
                .query(&[("nb", MY_ROUNDS.to_string())])
                .lane(Lane::List)
                .records("broadcast round", MY_ROUNDS, |raw: MyRoundRaw| {
                    let finished_at = raw.round.finished_at.is_some_and(|at| at > 0.0);
                    let round = raw.round.round_ref();
                    Some(MyBroadcastRound {
                        tour_id: raw.tour.id.into(),
                        tour_name: raw.tour.name.into(),
                        round_id: round.id,
                        round_name: round.name,
                        writeable: raw.study.0.and_then(|study| study.writeable.0) == Some(true),
                        ongoing: round.ongoing,
                        finished: round.finished || finished_at,
                        starts_at: round.starts_at,
                    })
                })
                .await
        })
        .await
}

fn tour_fields(form: &BroadcastForm) -> Vec<(&'static str, String)> {
    let info = &form.info;
    let text = |value: &Option<String>| value.clone().unwrap_or_default();
    vec![
        ("name", form.name.clone()),
        ("info.format", text(&info.format)),
        ("info.tc", text(&info.time_control)),
        ("info.fideTC", text(&info.fide_time_control)),
        ("info.timeZone", text(&info.time_zone)),
        ("info.location", text(&info.location)),
        ("info.players", text(&info.players)),
        ("info.website", text(&info.website)),
        ("info.standings", text(&info.standings)),
        ("info.regulations", text(&info.regulations)),
        ("markdown", text(&form.description)),
        ("showScores", form.show_scores.to_string()),
        ("showRatingDiffs", form.show_rating_diffs.to_string()),
        ("teamTable", form.team_table.to_string()),
        ("visibility", form.visibility.as_str().to_string()),
    ]
    .into_iter()
    .filter(|(key, value)| !value.is_empty() || !key.starts_with("info."))
    .collect()
}

pub async fn create(
    lichess: &Lichess,
    account: &str,
    form: &BroadcastForm,
) -> CoreResult<Reply<BroadcastTourDetail>> {
    let fields = tour_fields(form);
    lichess
        .as_account(account, UsageKind::Watch, |auth| async move {
            let raw: Value = lichess
                .client()
                .post("/broadcast/new", &auth)
                .form(&fields)
                .read_json()
                .await?;
            read::<TourDetailRaw>(&raw)
                .ok_or_else(|| {
                    CoreError::new(
                        kchess_contracts::said::LICHESS_CREATED_THE_BROADCAST_BUT_SENT_DETAILS,
                    )
                })
                .and_then(tour_detail)
        })
        .await
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct Done {
    ok: Loose<bool>,
}

fn ok(raw: &Object<Done>, what: &str) -> CoreResult<bool> {
    if raw.0.as_ref().and_then(|raw| raw.ok.0) == Some(true) {
        Ok(true)
    } else {
        Err(CoreError::new(kchess_contracts::said::lichess_did_not(
            what.to_string(),
        )))
    }
}

pub async fn update(
    lichess: &Lichess,
    account: &str,
    tour: &str,
    form: &BroadcastForm,
) -> CoreResult<Reply<bool>> {
    let fields = tour_fields(form);
    let path = format!("/broadcast/{}/edit", path_segment(tour));
    lichess
        .as_account(account, UsageKind::Watch, |auth| async move {
            let raw: Object<Done> = lichess
                .client()
                .post(&path, &auth)
                .form(&fields)
                .read_json()
                .await?;
            ok(&raw, "save the broadcast")
        })
        .await
}

fn round_fields(form: &BroadcastRoundForm) -> Vec<(&'static str, String)> {
    let mut fields = vec![("name", form.name.clone())];
    if let Some(source) = &form.source {
        fields.push(("syncSource", source.kind.as_str().to_string()));
        let key = match source.kind {
            BroadcastSourceKind::Push => None,
            BroadcastSourceKind::Url => Some("syncUrl"),
            BroadcastSourceKind::Urls => Some("syncUrls"),
            BroadcastSourceKind::Ids => Some("syncIds"),
            BroadcastSourceKind::Users => Some("syncUsers"),
        };
        if let Some(key) = key {
            fields.push((key, source.value.clone()));
        }
    }
    if let Some(starts) = form.starts_at {
        fields.push(("startsAt", starts.to_string()));
    }
    if let Some(delay) = form.delay {
        fields.push(("delay", delay.to_string()));
    }
    fields
}

#[derive(Deserialize)]
struct RoundAnswerRaw {
    round: RoundRaw,
}

fn round_answer(raw: &Value) -> CoreResult<BroadcastRoundRef> {
    read::<RoundAnswerRaw>(raw)
        .map(|raw| raw.round.round_ref())
        .ok_or_else(|| {
            CoreError::new(kchess_contracts::said::LICHESS_SAVED_THE_ROUND_BUT_SENT_DETAILS)
        })
}

pub async fn create_round(
    lichess: &Lichess,
    account: &str,
    tour: &str,
    form: &BroadcastRoundForm,
) -> CoreResult<Reply<BroadcastRoundRef>> {
    let fields = round_fields(form);
    let path = format!("/broadcast/{}/new", path_segment(tour));
    lichess
        .as_account(account, UsageKind::Watch, |auth| async move {
            let raw: Value = lichess
                .client()
                .post(&path, &auth)
                .form(&fields)
                .read_json()
                .await?;
            round_answer(&raw)
        })
        .await
}

pub async fn update_round(
    lichess: &Lichess,
    account: &str,
    round: &str,
    form: &BroadcastRoundForm,
) -> CoreResult<Reply<BroadcastRoundRef>> {
    let fields = round_fields(form);
    let path = format!("/broadcast/round/{}/edit", path_segment(round));
    lichess
        .as_account(account, UsageKind::Watch, |auth| async move {
            let raw: Value = lichess
                .client()
                .post(&path, &auth)
                .query(&[("patch", "true")])
                .form(&fields)
                .read_json()
                .await?;
            round_answer(&raw)
        })
        .await
}

pub async fn reset_round(lichess: &Lichess, account: &str, round: &str) -> CoreResult<Reply<bool>> {
    let path = format!("/api/broadcast/round/{}/reset", path_segment(round));
    lichess
        .as_account(account, UsageKind::Watch, |auth| async move {
            let raw: Object<Done> = lichess
                .client()
                .post(&path, &auth)
                .accept("application/json")
                .read_json()
                .await?;
            ok(&raw, "reset the round")
        })
        .await
}

#[derive(Deserialize)]
struct PushedGameRaw {
    #[serde(default)]
    error: Loose<Text<400>>,
}

#[derive(Deserialize)]
struct PushedRaw {
    #[serde(default)]
    games: Loose<Vec<Loose<PushedGameRaw>>>,
}

pub async fn push(
    lichess: &Lichess,
    account: &str,
    round: &str,
    pgn: &str,
) -> CoreResult<Reply<BroadcastPushed>> {
    let path = format!("/api/broadcast/round/{}/push", path_segment(round));
    let pgn = pgn.to_string();
    lichess
        .as_account(account, UsageKind::Watch, |auth| async move {
            let raw: PushedRaw = lichess
                .client()
                .post(&path, &auth)
                .accept("application/json")
                .text(pgn)
                .read_json()
                .await?;
            let games: Vec<PushedGameRaw> = raw
                .games
                .0
                .unwrap_or_default()
                .into_iter()
                .filter_map(|game| game.0)
                .collect();
            let errors: Vec<String> = games
                .iter()
                .filter_map(|game| game.error.0.clone().map(String::from))
                .collect();
            Ok(BroadcastPushed {
                games: (games.len() - errors.len()) as u32,
                errors,
            })
        })
        .await
}

pub async fn broadcast_games(
    lichess: &Lichess,
    scope: BroadcastScope,
    id: &str,
    cancel: &CancellationToken,
    on_text: &mut (dyn FnMut(&str) -> CoreResult<()> + Send),
) -> CoreResult<()> {
    let path = match scope {
        BroadcastScope::Round => format!("/api/broadcast/round/{}.pgn", path_segment(id)),
        BroadcastScope::Tour => format!("/api/broadcast/{}.pgn", path_segment(id)),
    };
    let on_text = std::sync::Mutex::new(on_text);
    let on_text = &on_text;
    lichess
        .as_any_account(None, UsageKind::Games, |auth| {
            let path = path.clone();
            async move {
                lichess
                    .client()
                    .get(&path, &auth)
                    .query(&[("clocks", "true"), ("comments", "true")])
                    .accept("application/x-chess-pgn")
                    .lane(Lane::Export)
                    .cancel(cancel)
                    .chunks(|text| (crate::tasks::lock(on_text))(text))
                    .await
            }
        })
        .await
}
