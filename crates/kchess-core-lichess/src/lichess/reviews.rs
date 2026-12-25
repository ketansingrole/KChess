use serde::Deserialize;
use serde_json::{Number, Value};

use super::accounts::Lichess;
use super::client::Lane;
use super::decode::{Loose, read};
use crate::time::now_ms;
use kchess_contracts::error::{CoreError, Result as CoreResult};
use kchess_contracts::types::{
    Judgment, ReviewAccuracy, ReviewEval, ReviewSource, StoredReview, UsageKind,
};
use kchess_domain::{js, records, replay, review as domain_review};

pub(crate) const MAX_REVIEW_IDS: usize = 300;

#[derive(Default, Deserialize)]
struct RawAnalysis {
    #[serde(default)]
    mate: Loose<Number>,
    #[serde(default)]
    eval: Loose<Number>,
    #[serde(default)]
    best: Loose<String>,
    #[serde(default)]
    variation: Loose<String>,
    #[serde(default)]
    judgment: Loose<RawJudgment>,
}

#[derive(Deserialize)]
struct RawJudgment {
    #[serde(default)]
    name: Loose<String>,
}

#[derive(Deserialize)]
struct RawAccuracy {
    #[serde(default)]
    accuracy: Loose<Number>,
}

#[derive(Deserialize)]
struct RawPlayer {
    #[serde(default)]
    analysis: Loose<RawAccuracy>,
}

#[derive(Default, Deserialize)]
struct RawPlayers {
    #[serde(default)]
    white: Loose<RawPlayer>,
    #[serde(default)]
    black: Loose<RawPlayer>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct RawGame {
    #[serde(default)]
    status: Option<Value>,
    #[serde(default)]
    analysis: Loose<Vec<Loose<RawAnalysis>>>,
    #[serde(default)]
    variant: Loose<String>,
    #[serde(default)]
    moves: Loose<String>,
    #[serde(default)]
    initial_fen: Loose<String>,
    #[serde(default)]
    players: Loose<RawPlayers>,
    #[serde(default)]
    id: Loose<String>,
}

#[doc(hidden)]
pub fn review_from_lichess(raw: &Value) -> Option<StoredReview> {
    let game: RawGame = read(raw)?;
    if records::games::is_game_in_progress(game.status.as_ref()) {
        return None;
    }
    let analysis = game.analysis.0?;
    if analysis.is_empty() {
        return None;
    }
    let variant = game.variant.0.as_deref();
    if variant != Some("standard") && variant != Some("fromPosition") {
        return None;
    }
    let moves_text = game.moves.0.as_deref().unwrap_or("");
    let initial = game.initial_fen.0.as_deref();
    let (fen, moves) = domain_review::lichess_line(moves_text, None, initial);
    if moves.is_empty() {
        return None;
    }
    let positions = replay::replay_positions(&fen, &moves);
    let mut evals: Vec<Option<ReviewEval>> = vec![None; moves.len() + 1];
    if fen == kchess_domain::rules::INITIAL_FEN {
        evals[0] = Some(ReviewEval {
            cp: Some(15.0),
            ..ReviewEval::default()
        });
    }
    let mut judgments: Vec<Option<Judgment>> = vec![None; moves.len()];
    for (i, entry) in analysis.into_iter().take(moves.len()).enumerate() {
        let entry = entry.0.unwrap_or_default();
        let (mate, cp) = match (entry.mate.0, entry.eval.0) {
            (Some(mate), _) => (mate.as_f64(), None),
            (None, eval) => (None, eval.as_ref().and_then(Number::as_f64)),
        };
        if mate.is_some() || cp.is_some() {
            let slot = evals[i + 1].get_or_insert_with(ReviewEval::default);
            slot.mate = mate;
            slot.cp = cp;
        }
        if let Some(best) = entry.best.0.as_deref().filter(|best| !best.is_empty()) {
            let variation = entry.variation.0.as_deref().filter(|text| !text.is_empty());
            let pv: Vec<String> = match variation {
                Some(text) => {
                    let start = positions.get(i).map_or(fen.as_str(), |p| p.fen.as_str());
                    domain_review::san_to_uci(start, &split_whitespace(text))
                }
                None => Vec::new(),
            };
            let pv = if pv.is_empty() {
                vec![best.to_string()]
            } else {
                pv
            };
            let slot = evals[i].get_or_insert_with(ReviewEval::default);
            slot.best = Some(best.to_string());
            slot.pv = Some(pv);
        }
        judgments[i] = entry
            .judgment
            .0
            .and_then(|judgment| judgment.name.0)
            .and_then(|name| Judgment::from_key(&name.to_lowercase()));
    }
    let players = game.players.0.unwrap_or_default();
    let [white, black] = [players.white, players.black].map(|player| {
        player
            .0
            .and_then(|player| player.analysis.0)
            .and_then(|analysis| analysis.accuracy.0)
    });
    Some(StoredReview {
        key: records::review::review_key(&fen, &moves, None),
        fen,
        moves,
        source: ReviewSource::Lichess,
        engine: None,
        evals,
        depth: 0,
        complete: true,
        updated_at: now_ms(),
        game_id: Some(game.id.0?),
        judgments: Some(judgments),
        accuracy: Some(ReviewAccuracy { white, black }),
        variant: None,
        rest: kchess_domain::records::review::Unread::default(),
    })
}

pub async fn fetch_lichess_reviews(
    lichess: &Lichess,
    account: &str,
    ids: &[String],
) -> CoreResult<Vec<StoredReview>> {
    if ids.is_empty() {
        return Ok(Vec::new());
    }
    let epoch = lichess.account_epoch(account);
    let batch: Vec<String> = ids.iter().take(MAX_REVIEW_IDS).cloned().collect();
    let body = batch.join(",");
    let query = [
        ("moves", "true".to_string()),
        ("evals", "true".to_string()),
        ("accuracy", "true".to_string()),
    ];
    let parsed = lichess
        .as_owner(account, UsageKind::Games, |auth| {
            let (body, query) = (body.clone(), &query);
            async move {
                lichess
                    .client()
                    .post("/api/games/export/_ids", &auth)
                    .query(query)
                    .text(body)
                    .lane(Lane::Export)
                    .records("game", usize::MAX, |raw: Value| review_from_lichess(&raw))
                    .await
            }
        })
        .await?;
    if epoch != lichess.account_epoch(account) {
        return Err(CoreError::new(kchess_contracts::said::SYNC_WAS_CANCELLED));
    }
    let current = || lichess.account_epoch(account) == epoch;
    let found = lichess.store().save_reviews(&parsed, &current).await?;
    lichess.store().mark_checked(&batch, &current).await?;
    Ok(found)
}

pub(crate) fn split_whitespace(text: &str) -> Vec<&str> {
    let mut parts = Vec::new();
    let mut start = 0;
    let mut run: Option<usize> = None;
    for (index, c) in text.char_indices() {
        if js::is_space(c) {
            run.get_or_insert(index);
        } else if let Some(run_start) = run.take() {
            parts.push(&text[start..run_start]);
            start = index;
        }
    }
    match run {
        Some(run_start) => {
            parts.push(&text[start..run_start]);
            parts.push("");
        }
        None => parts.push(&text[start..]),
    }
    parts
}

#[cfg(test)]
mod tests {
    use super::split_whitespace;

    #[test]
    fn a_leading_or_trailing_run_of_whitespace_leaves_an_empty_word() {
        assert_eq!(split_whitespace(" a  b\t"), ["", "a", "b", ""]);
        assert_eq!(split_whitespace("a b"), ["a", "b"]);
        assert_eq!(split_whitespace(""), [""]);
    }
}
