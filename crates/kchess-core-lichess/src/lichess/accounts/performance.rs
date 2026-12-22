use super::*;

pub(super) fn lower_keys<V>(map: BTreeMap<String, V>) -> BTreeMap<String, V> {
    map.into_iter()
        .map(|(name, value)| (name.to_lowercase(), value))
        .collect()
}

#[derive(Debug, Deserialize)]
pub(super) struct PerfResponse {
    pub(super) perf: PerfInfo,
    #[serde(default)]
    pub(super) rank: Option<i64>,
    #[serde(default)]
    pub(super) percentile: Option<f64>,
    pub(super) stat: PerfStat,
}

#[derive(Debug, Deserialize)]
pub(super) struct PerfInfo {
    #[serde(default)]
    pub(super) glicko: Option<Glicko>,
    #[serde(default)]
    pub(super) progress: Option<i64>,
}

#[derive(Debug, Deserialize)]
pub(super) struct Glicko {
    pub(super) rating: f64,
    pub(super) deviation: f64,
    #[serde(default)]
    pub(super) provisional: Option<bool>,
}

#[derive(Debug, Deserialize)]
pub(super) struct PerfStat {
    #[serde(default)]
    pub(super) count: Option<kchess_contracts::types::PerfCount>,
    #[serde(default)]
    pub(super) highest: Option<PerfPoint>,
    #[serde(default)]
    pub(super) lowest: Option<PerfPoint>,
    #[serde(default, rename = "bestWins")]
    pub(super) best_wins: Option<PerfResults>,
    #[serde(default, rename = "worstLosses")]
    pub(super) worst_losses: Option<PerfResults>,
    #[serde(default, rename = "resultStreak")]
    pub(super) result_streak: Option<ResultStreak>,
}

#[derive(Debug, Deserialize)]
pub(super) struct PerfPoint {
    pub(super) int: f64,
    pub(super) at: String,
    #[serde(rename = "gameId")]
    pub(super) game_id: String,
}

#[derive(Debug, Deserialize)]
pub(super) struct PerfResults {
    #[serde(default)]
    pub(super) results: Vec<PerfEntry>,
}

#[derive(Debug, Deserialize)]
pub(super) struct PerfEntry {
    #[serde(default, rename = "opRating")]
    pub(super) op_rating: f64,
    #[serde(default, rename = "opId")]
    pub(super) op_id: Option<OpponentId>,
    pub(super) at: String,
    #[serde(rename = "gameId")]
    pub(super) game_id: String,
}

#[derive(Debug, Deserialize)]
pub(super) struct OpponentId {
    pub(super) name: String,
}

#[derive(Debug, Deserialize)]
pub(super) struct ResultStreak {
    pub(super) win: StreakSide,
    pub(super) loss: StreakSide,
}

#[derive(Debug, Deserialize)]
pub(super) struct StreakSide {
    pub(super) cur: StreakValue,
    pub(super) max: StreakValue,
}

#[derive(Debug, Deserialize)]
pub(super) struct StreakValue {
    pub(super) v: i64,
}

pub(super) fn perf_stats(perf: PerfType, raw: PerfResponse) -> PerfStats {
    let results = |list: Option<PerfResults>| -> Vec<PerfResult> {
        list.map(|list| list.results)
            .unwrap_or_default()
            .into_iter()
            .take(5)
            .map(|entry| PerfResult {
                opponent: entry
                    .op_id
                    .map(|id| id.name)
                    .unwrap_or_else(|| "?".to_string()),
                opponent_rating: entry.op_rating,
                at: entry.at,
                game_id: entry.game_id,
            })
            .collect()
    };
    let mark = |point: Option<PerfPoint>| {
        point.map(|point| PerfMark {
            rating: point.int,
            at: point.at,
            game_id: point.game_id,
        })
    };
    let streak = |side: fn(&ResultStreak) -> (i64, i64)| {
        raw.stat
            .result_streak
            .as_ref()
            .map(side)
            .map(|(current, best)| PerfStreak { current, best })
            .unwrap_or(PerfStreak {
                current: 0,
                best: 0,
            })
    };
    PerfStats {
        perf,
        rating: raw.perf.glicko.as_ref().map(|glicko| glicko.rating),
        deviation: raw.perf.glicko.as_ref().map(|glicko| glicko.deviation),
        provisional: raw
            .perf
            .glicko
            .as_ref()
            .and_then(|glicko| glicko.provisional),
        rank: raw.rank,
        percentile: raw.percentile,
        progress: raw.perf.progress,
        count: raw.stat.count,
        highest: mark(raw.stat.highest),
        lowest: mark(raw.stat.lowest),
        best_wins: results(raw.stat.best_wins),
        worst_losses: results(raw.stat.worst_losses),
        win_streak: streak(|streaks| (streaks.win.cur.v, streaks.win.max.v)),
        loss_streak: streak(|streaks| (streaks.loss.cur.v, streaks.loss.max.v)),
    }
}
