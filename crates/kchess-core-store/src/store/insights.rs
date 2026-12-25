mod trends;

use rusqlite::{Connection, params_from_iter, types::Value as Sql};
use serde::Deserialize;
use serde_json::Value;
use std::collections::HashMap;

use shakmaty::san::San;
use shakmaty::variant::VariantPosition;
use shakmaty::{Chess, Color, Move, Position as _};
use shakmaty_syzygy::Tablebase;
use std::sync::Arc;

use super::decode::{Loose, into_object, object};
use super::sql::Sql as _;
use crate::host::{Host, Level};
use crate::tablebase::slips;
use kchess_contracts::error::{CoreError, Result};
use kchess_contracts::said::{self, Said};
use kchess_contracts::types::{
    AccuracyReport, BandRecord, Blunders, BlundersByTime, ByColor, ClockAt, EndgameGoal,
    EndgameRecord, EndgameReport, EndingRecord, GameDbStructure, GameRecord, InsightsFiltersFields,
    InsightsQueryFields, InsightsReport, Judgment, MistakeRates, OpeningRecord, PhaseTime,
    SpeedRecord, StoredReview, Streaks, StructureRecord, StructureReport, TacticRecord,
    TacticsReport, TimeUseReport,
};
use kchess_domain::gamedb::patterns;
use kchess_domain::js;
use kchess_domain::js::truthy;
use kchess_domain::named::Named;
use kchess_domain::perf::Speed;
use kchess_domain::pgn::first_game_before_its_moves;
use kchess_domain::position::starting_position;
use kchess_domain::review::{GameAnalysis, MoveVerdict};
use kchess_domain::tactics::{self, MissedTactic};
use kchess_domain::time_use::{PHASES, TimeUse, time_use};
use kchess_domain::variant::{VARIANTS, Variant};
pub use trends::{Clocks, TrendRows, trend_rows};

const NEG_INF: f64 = f64::NEG_INFINITY;
const INF: f64 = f64::INFINITY;

const RATING_BANDS: [(Said, f64, f64); 5] = [
    (said::BAND_MUCH_WEAKER, NEG_INF, -200.0),
    (said::BAND_WEAKER, -199.0, -50.0),
    (said::BAND_SIMILAR, -49.0, 49.0),
    (said::BAND_STRONGER, 50.0, 199.0),
    (said::BAND_MUCH_STRONGER, 200.0, INF),
];

const LENGTH_BANDS: [(Said, f64, f64); 4] = [
    (said::BAND_UNDER_20_MOVES, 0.0, 39.0),
    (said::BAND_20_TO_39_MOVES, 40.0, 79.0),
    (said::BAND_40_TO_59_MOVES, 80.0, 119.0),
    (said::BAND_60_MOVES_OR_MORE, 120.0, INF),
];

pub const DAY_MS: f64 = 86_400_000.0;
pub const ROW_LIMIT: i64 = 20_000;
pub(crate) const REVIEW_LIMIT: i64 = 2_000;
pub(crate) const CLOCK_LIMIT: i64 = 2_000;
pub(crate) const REPLAY_LIMIT: i64 = 2_000;
const ENDGAME_LINES: usize = 8;
const CLOCK_MOVES: [usize; 2] = [20, 40];

fn add(record: &mut GameRecord, result: &str) {
    record.total += 1;
    match result {
        "win" => record.win += 1,
        "loss" => record.loss += 1,
        _ => record.draw += 1,
    }
}

struct Slots<T> {
    items: Vec<(String, T)>,
    index: std::collections::HashMap<String, usize>,
}

impl<T> Slots<T> {
    fn new() -> Self {
        Slots {
            items: Vec::new(),
            index: std::collections::HashMap::new(),
        }
    }

    fn slot(&mut self, key: &str, make: impl FnOnce() -> T) -> &mut T {
        if let Some(&index) = self.index.get(key) {
            return &mut self.items[index].1;
        }
        let index = self.items.len();
        self.items.push((key.to_string(), make()));
        self.index.insert(key.to_string(), index);
        &mut self.items[index].1
    }

    fn into_items(self) -> Vec<(String, T)> {
        self.items
    }
}

fn clauses(query: &InsightsQueryFields, prefix: &str, now: f64) -> Result<(Vec<String>, Vec<Sql>)> {
    let mut clauses = vec![format!("{prefix}account = ?")];
    let mut params = vec![Sql::Text(query.account.clone())];
    if let Some(speed) = query.speed {
        clauses.push(format!("{prefix}speed = ?"));
        params.push(Sql::Text(speed.as_str().to_string()));
    }
    if let Some(rated) = query.rated {
        clauses.push(format!("{prefix}rated = ?"));
        params.push(Sql::Integer(i64::from(rated)));
    }
    if let Some(days) = query.days.filter(|days| *days > 0) {
        clauses.push(format!("{prefix}createdAt >= ?"));
        params.push(Sql::Real(now - days as f64 * DAY_MS));
    }
    match query.variant.map(Variant::as_str) {
        Some(variant) if variant != "standard" => {
            clauses.push(format!("{prefix}perf = ?"));
            params.push(Sql::Text(variant.to_string()));
        }
        _ => {
            let others = &VARIANTS[1..];
            let marks = vec!["?"; others.len()].join(", ");
            clauses.push(format!("{prefix}perf NOT IN ({marks})"));
            params.extend(others.iter().map(|key| Sql::Text((*key).to_string())));
        }
    }
    clauses.push(format!("{prefix}status NOT IN ('created', 'started')"));
    Ok((clauses, params))
}

pub fn report_key(
    db: &Connection,
    query: &InsightsQueryFields,
    tables: Option<&Arc<Tablebase<Chess>>>,
) -> Result<String> {
    let offset: (i64, i64, i64) = db
        .query_row(
            "SELECT strftime('%s', 'now', 'localtime') - strftime('%s', 'now'),
                    strftime('%s', 'now', 'start of year', 'localtime')
                      - strftime('%s', 'now', 'start of year'),
                    strftime('%s', 'now', 'start of year', '+6 months', 'localtime')
                      - strftime('%s', 'now', 'start of year', '+6 months')",
            [],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
        )
        .sql()?;
    let filter = serde_json::to_string(query).map_err(|cause| {
        CoreError::caused_by(kchess_contracts::said::COULD_NOT_READ_THAT_FILTER, cause)
    })?;
    Ok(format!("{filter} {:?} {offset:?}", tables.map(Arc::as_ptr)))
}

pub fn unchanged_until(db: &Connection, query: &InsightsQueryFields, now: f64) -> Result<f64> {
    let Some(days) = query.days.filter(|days| *days > 0) else {
        return Ok(f64::INFINITY);
    };
    let (clauses, params) = clauses(query, "", now)?;
    let oldest: Option<f64> = db
        .query_row(
            &format!(
                "SELECT MIN(createdAt) FROM games WHERE {}",
                clauses.join(" AND ")
            ),
            params_from_iter(params.iter()),
            |row| row.get(0),
        )
        .sql()?;
    Ok(oldest.map_or(f64::INFINITY, |oldest| oldest + days as f64 * DAY_MS))
}

fn played_variants(db: &Connection, query: &InsightsQueryFields) -> Result<Vec<Variant>> {
    let mut statement = db
        .prepare(
            "SELECT DISTINCT perf FROM games
             WHERE account = ? AND status NOT IN ('created', 'started')",
        )
        .sql()?;
    let played: Vec<String> = statement
        .query_map([&query.account], |row| row.get(0))
        .sql()?
        .collect::<std::result::Result<_, _>>()
        .sql()?;
    Ok(VARIANTS[1..]
        .iter()
        .copied()
        .filter(|key| played.iter().any(|perf| perf == key))
        .filter_map(Variant::from_key)
        .collect())
}

pub fn games_by_speed(db: &Connection, account: &str) -> Result<Vec<SpeedRecord>> {
    let every_game = InsightsFiltersFields::default().of(account);
    let (clauses, params) = clauses(&every_game, "", 0.0)?;
    let sql = format!(
        "SELECT speed, COUNT(*) AS total, SUM(winner IS NOT NULL AND winner = color),
           SUM(winner IS NOT NULL AND winner <> color), SUM(winner IS NULL)
         FROM games WHERE {} GROUP BY speed ORDER BY total DESC, speed",
        clauses.join(" AND ")
    );
    let mut statement = db.prepare(&sql).sql()?;
    statement
        .query_map(params_from_iter(params.iter()), |row| {
            Ok(SpeedRecord {
                speed: row.get::<_, String>(0)?.into(),
                record: GameRecord {
                    total: row.get(1)?,
                    win: row.get(2)?,
                    loss: row.get(3)?,
                    draw: row.get(4)?,
                },
            })
        })
        .sql()?
        .collect::<rusqlite::Result<Vec<_>>>()
        .sql()
}

#[cfg(any(test, feature = "test-support"))]
#[doc(hidden)]
pub fn insights(
    host: &dyn Host,
    db: &Connection,
    query: &InsightsQueryFields,
    now: f64,
) -> Result<InsightsReport> {
    let mut report = counted(host, db, query, now)?;
    (report.time_use, report.tactics) = trend_rows(db, query, now)?.reports(host);
    Ok(report)
}

pub fn counted(
    host: &dyn Host,
    db: &Connection,
    query: &InsightsQueryFields,
    now: f64,
) -> Result<InsightsReport> {
    let (clauses, params) = clauses(query, "", now)?;
    let where_sql = clauses.join(" AND ");
    let sql = format!(
        "SELECT id, color, speed, status, opening, opponentRating, playerRating, createdAt,
          (CASE WHEN winner IS NULL THEN 'draw' WHEN winner = color THEN 'win' ELSE 'loss' END) AS result,
          strftime('%w %H', createdAt / 1000, 'unixepoch', 'localtime') AS dayhour,
          CASE WHEN moves = '' THEN 0 ELSE LENGTH(moves) - LENGTH(REPLACE(moves, ' ', '')) + 1 END AS plies
         FROM games WHERE {where_sql} ORDER BY createdAt DESC LIMIT {ROW_LIMIT}"
    );
    let mut statement = db.prepare(&sql).sql()?;
    let rows = statement
        .query_map(params_from_iter(params.iter()), |row| {
            let dayhour: Option<String> = row.get(9)?;
            let (weekday, hour) = dayhour
                .as_deref()
                .and_then(|text| text.split_once(' '))
                .map_or((-1, -1), |(day, hour)| {
                    (
                        day.parse::<i64>().unwrap_or(-1),
                        hour.parse::<i64>().unwrap_or(-1),
                    )
                });
            Ok(Row {
                color: row.get(1)?,
                speed: Some(row.get::<_, String>(2)?.into()),
                opening: row.get(4)?,
                opponent_rating: row.get(5)?,
                player_rating: row.get(6)?,
                result: row.get(8)?,
                weekday,
                hour,
                plies: row.get(10)?,
                status: row.get(3)?,
            })
        })
        .sql()?;
    let mut rows_out = Vec::new();
    for row in rows {
        rows_out.push(row.sql()?);
    }
    let mut report = results(&query.account, &rows_out)?;
    report.accuracy = accuracy_report(host, db, query, now)?;
    report.variants = played_variants(db, query)?;
    Ok(report)
}

pub fn results(account: &str, rows: &[Row]) -> Result<InsightsReport> {
    let mut tally = Tally::new();
    for row in rows.iter().rev() {
        tally.add(row)?;
    }
    Ok(tally.into_report(account, rows.len() as i64, streaks(rows)))
}

fn streaks(rows: &[Row]) -> Streaks {
    let mut longest_win = 0;
    let mut longest_loss = 0;
    let mut run = 0;
    let mut run_kind = String::new();
    for row in rows.iter().rev() {
        if row.result == run_kind {
            run += 1;
        } else {
            run_kind = row.result.clone();
            run = 1;
        }
        if run_kind == "win" {
            longest_win = longest_win.max(run);
        }
        if run_kind == "loss" {
            longest_loss = longest_loss.max(run);
        }
    }
    let current = match run_kind.as_str() {
        "win" => run,
        "loss" => -run,
        _ => 0,
    };
    Streaks {
        longest_win,
        longest_loss,
        current,
    }
}

struct Tally {
    record: GameRecord,
    by_color: [GameRecord; 2],
    speeds: Slots<GameRecord>,
    openings: Slots<(GameRecord, i64)>,
    weekdays: Vec<GameRecord>,
    hours: Vec<GameRecord>,
    opponents: Vec<GameRecord>,
    lengths: Vec<GameRecord>,
    endings: Slots<GameRecord>,
}

impl Tally {
    fn new() -> Tally {
        Tally {
            record: GameRecord::default(),
            by_color: [GameRecord::default(), GameRecord::default()],
            speeds: Slots::new(),
            openings: Slots::new(),
            weekdays: (0..7).map(|_| GameRecord::default()).collect(),
            hours: (0..24).map(|_| GameRecord::default()).collect(),
            opponents: RATING_BANDS.iter().map(|_| GameRecord::default()).collect(),
            lengths: LENGTH_BANDS.iter().map(|_| GameRecord::default()).collect(),
            endings: Slots::new(),
        }
    }

    fn add(&mut self, row: &Row) -> Result<()> {
        add(&mut self.record, &row.result);
        let side = match row.color.as_str() {
            "white" => 0,
            "black" => 1,
            _ => {
                return Err(CoreError::new(
                    kchess_contracts::said::a_saved_game_was_played_as_which(row.color.clone()),
                ));
            }
        };
        add(&mut self.by_color[side], &row.result);
        if let Some(speed) = &row.speed {
            add(
                self.speeds.slot(speed.as_str(), GameRecord::default),
                &row.result,
            );
        }
        if let Some(opening) = row.opening.as_deref().filter(|o| !o.is_empty()) {
            let family = js::trim(opening.split(':').next().unwrap_or_default());
            let entry = self.openings.slot(family, || (GameRecord::default(), 0));
            add(&mut entry.0, &row.result);
            if row.color == "white" {
                entry.1 += 1;
            }
        }
        if (0..7).contains(&row.weekday) {
            add(&mut self.weekdays[row.weekday as usize], &row.result);
        }
        if (0..24).contains(&row.hour) {
            add(&mut self.hours[row.hour as usize], &row.result);
        }
        if let (Some(opponent), Some(player)) = (row.opponent_rating, row.player_rating)
            && opponent != 0.0
            && player != 0.0
        {
            let diff = opponent - player;
            if let Some(band) = RATING_BANDS
                .iter()
                .position(|(_, low, high)| diff >= *low && diff <= *high)
            {
                add(&mut self.opponents[band], &row.result);
            }
        }
        if let Some(band) = LENGTH_BANDS
            .iter()
            .position(|(_, low, high)| row.plies as f64 >= *low && row.plies as f64 <= *high)
        {
            add(&mut self.lengths[band], &row.result);
        }
        add(
            self.endings.slot(&row.status, GameRecord::default),
            &row.result,
        );
        Ok(())
    }

    fn into_report(self, account: &str, total: i64, streaks: Streaks) -> InsightsReport {
        let mut by_speed = self.speeds.into_items();
        by_speed.sort_by_key(|a| std::cmp::Reverse(a.1.total));
        let mut by_opening: Vec<(String, (GameRecord, i64))> = self
            .openings
            .into_items()
            .into_iter()
            .filter(|(_, (record, _))| record.total >= 2)
            .collect();
        by_opening.sort_by_key(|a| std::cmp::Reverse((a.1).0.total));
        by_opening.truncate(25);
        let mut by_ending = self.endings.into_items();
        by_ending.sort_by_key(|a| std::cmp::Reverse(a.1.total));

        let band = |(label, _, _): &(Said, f64, f64), record: &GameRecord| BandRecord {
            label: label.clone(),
            record: *record,
        };
        InsightsReport {
            account: account.to_string(),
            total,
            record: self.record,
            by_color: ByColor {
                white: self.by_color[0],
                black: self.by_color[1],
            },
            by_speed: by_speed
                .into_iter()
                .map(|(speed, record)| SpeedRecord {
                    speed: speed.into(),
                    record,
                })
                .collect(),
            by_opening: by_opening
                .into_iter()
                .map(|(name, (record, as_white))| OpeningRecord {
                    name,
                    record,
                    as_white,
                })
                .collect(),
            by_weekday: self.weekdays,
            by_hour: self.hours,
            by_opponent: RATING_BANDS
                .iter()
                .zip(&self.opponents)
                .map(|(b, r)| band(b, r))
                .collect(),
            by_length: LENGTH_BANDS
                .iter()
                .zip(&self.lengths)
                .map(|(b, r)| band(b, r))
                .collect(),
            endings: by_ending
                .into_iter()
                .map(|(status, record)| EndingRecord {
                    status: status.into(),
                    record,
                })
                .collect(),
            streaks,
            accuracy: None,
            time_use: None,
            tactics: None,
            endgames: None,
            structures: None,
            variants: Vec::new(),
        }
    }
}

#[cfg(any(test, feature = "test-support"))]
#[doc(hidden)]
pub fn replayed_games(
    db: &Connection,
    query: &InsightsQueryFields,
    now: f64,
    tables: Option<&Tablebase<Chess>>,
) -> Result<(Option<EndgameReport>, Option<StructureReport>)> {
    replay(replay_rows(db, query, now)?.as_deref(), tables)
}

pub struct ReplayRow {
    you: Color,
    result: String,
    pgn: Option<String>,
    sans: String,
}

pub fn replay_rows(
    db: &Connection,
    query: &InsightsQueryFields,
    now: f64,
) -> Result<Option<Vec<ReplayRow>>> {
    if query
        .variant
        .is_some_and(|variant| variant != Variant::Standard)
    {
        return Ok(None);
    }
    let (clauses, params) = clauses(query, "", now)?;
    let where_sql = clauses.join(" AND ");
    let sql = format!(
        "SELECT color, moves, pgn,
           (CASE WHEN winner IS NULL THEN 'draw' WHEN winner = color THEN 'win' ELSE 'loss' END)
         FROM games WHERE {where_sql} ORDER BY createdAt DESC LIMIT {REPLAY_LIMIT}"
    );
    let mut statement = db.prepare(&sql).sql()?;
    let mut rows = statement.query(params_from_iter(params.iter())).sql()?;
    let mut read = Vec::new();
    while let Some(row) = rows.next().sql()? {
        let color: String = row.get(0).sql()?;
        read.push(ReplayRow {
            you: if color == "white" {
                Color::White
            } else {
                Color::Black
            },
            result: row.get(3).sql()?,
            pgn: row.get(2).sql()?,
            sans: row.get(1).sql()?,
        });
    }
    Ok(Some(read))
}

pub fn replay(
    rows: Option<&[ReplayRow]>,
    tables: Option<&Tablebase<Chess>>,
) -> Result<(Option<EndgameReport>, Option<StructureReport>)> {
    let Some(rows) = rows else {
        return Ok((None, None));
    };
    let mut replays = Replays::default();
    for row in rows {
        let replayed = replayed(row.pgn.as_deref(), &row.sans);
        replays.add(row.you, &row.result, replayed, tables)?;
    }
    Ok(replays.report(tables.is_some()))
}

#[derive(Default)]
pub struct Replays {
    games: i64,
    won: Slots<EndgameRecord>,
    drawn: Slots<EndgameRecord>,
    yours: Slots<StructureRecord>,
    theirs: Slots<StructureRecord>,
}

impl<T> Default for Slots<T> {
    fn default() -> Self {
        Slots::new()
    }
}

impl Replays {
    pub fn add(
        &mut self,
        you: Color,
        result: &str,
        replayed: Option<(Chess, Vec<Move>)>,
        tables: Option<&Tablebase<Chess>>,
    ) -> Result<()> {
        self.games += 1;
        let Some((start, moves)) = replayed else {
            return Ok(());
        };
        for (structure, owner) in patterns::structures_held(&start, &moves) {
            let slots = if owner == you {
                &mut self.yours
            } else {
                &mut self.theirs
            };
            let structure = GameDbStructure::from(structure);
            let entry = slots.slot(&format!("{structure:?}"), || StructureRecord {
                structure,
                record: GameRecord::default(),
            });
            add(&mut entry.record, result);
        }
        let Some(tables) = tables else {
            return Ok(());
        };
        let scanned = slips::scan(start, &moves, you, tables)?;
        let Some((decided, material)) = scanned.reached else {
            return Ok(());
        };
        let (slots, goal) = match decided {
            2 => (&mut self.won, EndgameGoal::Win),
            0 => (&mut self.drawn, EndgameGoal::Draw),
            _ => return Ok(()),
        };
        let entry = slots.slot(&material, || EndgameRecord {
            material: material.clone(),
            record: GameRecord::default(),
            let_go: Vec::new(),
        });
        add(&mut entry.record, result);
        if let Some(slip) = scanned.slip.filter(|slip| slip.goal == goal) {
            entry.let_go.push(slip.fen());
        }
        Ok(())
    }

    pub fn full(&self) -> bool {
        self.games >= REPLAY_LIMIT
    }

    pub fn report(self, tables: bool) -> (Option<EndgameReport>, Option<StructureReport>) {
        let endgame_lines = |slots: Slots<EndgameRecord>| {
            let mut lines: Vec<EndgameRecord> = slots
                .into_items()
                .into_iter()
                .map(|(_, line)| line)
                .collect();
            lines.sort_by_key(|line| std::cmp::Reverse(line.record.total));
            lines.truncate(ENDGAME_LINES);
            lines
        };
        let structure_lines = |slots: Slots<StructureRecord>| {
            let mut lines: Vec<StructureRecord> = slots
                .into_items()
                .into_iter()
                .map(|(_, line)| line)
                .collect();
            lines.sort_by_key(|line| std::cmp::Reverse(line.record.total));
            lines
        };
        let endgames = EndgameReport {
            tables,
            games: if tables { self.games } else { 0 },
            won: endgame_lines(self.won),
            drawn: endgame_lines(self.drawn),
        };
        let structures = StructureReport {
            games: self.games,
            yours: structure_lines(self.yours),
            theirs: structure_lines(self.theirs),
        };
        (Some(endgames), Some(structures))
    }
}

fn replayed(pgn: Option<&str>, sans: &str) -> Option<(Chess, Vec<Move>)> {
    let start = match pgn.and_then(first_game_before_its_moves) {
        Some(game) => starting_position(&game)?,
        None => VariantPosition::Chess(Chess::default()),
    };
    let VariantPosition::Chess(mut pos) = start else {
        return None;
    };
    let start = pos.clone();
    let mut moves = Vec::new();
    for san in sans.split_whitespace() {
        let played = San::from_ascii(san.as_bytes()).ok()?.to_move(&pos).ok()?;
        pos.play_unchecked(played);
        moves.push(played);
    }
    Some((start, moves))
}

pub struct Row {
    pub color: String,
    pub speed: Option<Named<Speed>>,
    pub status: String,
    pub opening: Option<String>,
    pub opponent_rating: Option<f64>,
    pub player_rating: Option<f64>,
    pub result: String,
    pub weekday: i64,
    pub hour: i64,
    pub plies: i64,
}

fn accuracy_report(
    host: &dyn Host,
    db: &Connection,
    query: &InsightsQueryFields,
    now: f64,
) -> Result<Option<AccuracyReport>> {
    let (clauses, params) = clauses(query, "g.", now)?;
    let where_sql = clauses.join(" AND ");
    let sql = format!(
        "SELECT g.color AS color, r.summary AS summary FROM games g JOIN reviews r ON r.key = (
           SELECT r2.key FROM game_reviews gr JOIN reviews r2 ON r2.key = gr.reviewKey
           WHERE gr.gameId = g.id AND r2.complete = 1 ORDER BY r2.updatedAt DESC LIMIT 1)
         WHERE {where_sql} AND r.complete = 1
         ORDER BY g.createdAt DESC LIMIT {REVIEW_LIMIT}"
    );
    let mut statement = db.prepare(&sql).sql()?;
    let rows = statement
        .query_map(params_from_iter(params.iter()), |row| {
            Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
        })
        .sql()?;
    let mut reviewed = Vec::new();
    for row in rows {
        reviewed.push(row.sql()?);
    }
    let mut mistakes = Mistakes::default();
    for (color, text) in &reviewed {
        mistakes.reviewed();
        let summary = match serde_json::from_str::<Value>(text) {
            Ok(Value::Null) => {
                host.log(Level::Debug, "insights", "Review summary is empty");
                continue;
            }
            Ok(summary) => summary,
            Err(cause) => {
                host.log(
                    Level::Debug,
                    "insights",
                    &format!("Review summary has invalid JSON: {cause}"),
                );
                continue;
            }
        };
        let sides: SummarySides = into_object(summary).unwrap_or_default();
        let Some(SummarySide(Some(side))) = sides.get(color.as_str()) else {
            continue;
        };
        mistakes.side(side.accuracy.0, side.acpl.0, side.counts());
    }
    Ok(mistakes.report())
}

type SummarySides = HashMap<String, SummarySide>;

struct SummarySide(Option<SideFigures>);

impl<'de> Deserialize<'de> for SummarySide {
    fn deserialize<D: serde::Deserializer<'de>>(
        deserializer: D,
    ) -> std::result::Result<Self, D::Error> {
        let side = Value::deserialize(deserializer)?;
        Ok(SummarySide(
            truthy(Some(&side)).then(|| object(&side).unwrap_or_default()),
        ))
    }
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct SideFigures {
    accuracy: Loose<f64>,
    acpl: Loose<f64>,
    inaccuracy: Option<Value>,
    mistake: Option<Value>,
    blunder: Option<Value>,
}

impl SideFigures {
    fn counts(&self) -> [f64; 3] {
        [&self.inaccuracy, &self.mistake, &self.blunder].map(|count| count_of(count.as_ref()))
    }
}

#[derive(Default)]
pub struct Mistakes {
    games: i64,
    accuracy_sum: f64,
    accuracy_games: u32,
    acpl_sum: f64,
    acpl_games: u32,
    counts: [f64; 3],
}

impl Mistakes {
    pub fn reviewed(&mut self) {
        self.games += 1;
    }

    pub fn side(&mut self, accuracy: Option<f64>, acpl: Option<f64>, counts: [f64; 3]) {
        if let Some(accuracy) = accuracy {
            self.accuracy_sum += accuracy;
            self.accuracy_games += 1;
        }
        if let Some(acpl) = acpl {
            self.acpl_sum += acpl;
            self.acpl_games += 1;
        }
        for (sum, count) in self.counts.iter_mut().zip(counts) {
            *sum += count;
        }
    }

    pub fn report(&self) -> Option<AccuracyReport> {
        if self.games == 0 {
            return None;
        }
        let games = self.games as f64;
        let [inaccuracy, mistake, blunder] = self.counts;
        Some(AccuracyReport {
            games: self.games,
            average: (self.accuracy_games > 0)
                .then(|| self.accuracy_sum / f64::from(self.accuracy_games)),
            acpl: (self.acpl_games > 0).then(|| self.acpl_sum / f64::from(self.acpl_games)),
            per_game: MistakeRates {
                inaccuracy: inaccuracy / games,
                mistake: mistake / games,
                blunder: blunder / games,
            },
        })
    }

    pub fn full(&self) -> bool {
        self.games >= REVIEW_LIMIT
    }
}

pub(crate) struct ReviewedGame {
    pub(crate) key: String,
    pub(crate) data: String,
    pub(crate) color: String,
    pub(crate) result: String,
}

pub(crate) fn reviewed_games(
    db: &Connection,
    query: &InsightsQueryFields,
    now: f64,
) -> Result<Vec<ReviewedGame>> {
    let (clauses, params) = clauses(query, "g.", now)?;
    let where_sql = clauses.join(" AND ");
    let sql = format!(
        "SELECT r.key, r.data, g.color,
           (CASE WHEN g.winner IS NULL THEN 'draw' WHEN g.winner = g.color THEN 'win' ELSE 'loss' END)
         FROM games g JOIN reviews r ON r.key = (
           SELECT r2.key FROM game_reviews gr JOIN reviews r2 ON r2.key = gr.reviewKey
           WHERE gr.gameId = g.id AND r2.complete = 1 ORDER BY r2.updatedAt DESC LIMIT 1)
         WHERE {where_sql} AND r.complete = 1
         ORDER BY g.createdAt DESC LIMIT {REVIEW_LIMIT}"
    );
    let mut statement = db.prepare(&sql).sql()?;
    let rows = statement
        .query_map(params_from_iter(params.iter()), |row| {
            Ok(ReviewedGame {
                key: row.get(0)?,
                data: row.get(1)?,
                color: row.get(2)?,
                result: row.get(3)?,
            })
        })
        .sql()?;
    let mut games = Vec::new();
    for row in rows {
        games.push(row.sql()?);
    }
    Ok(games)
}

fn count_of(value: Option<&Value>) -> f64 {
    match value {
        None | Some(Value::Null) => 0.0,
        other => js::to_number(other),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_empty_fen_tag_replays_from_the_usual_start() {
        let pgn = "[Event \"x\"]\n[FEN \"\"]\n\n1. e4 e5 *";
        let (start, moves) = replayed(Some(pgn), "e4 e5").expect("replayed");
        assert_eq!(start.board(), Chess::default().board());
        assert_eq!(moves.len(), 2);
    }
}
