use super::*;

#[derive(Default)]
pub struct Clocks {
    pub(super) games: i64,
    pub(super) trouble: GameRecord,
    pub(super) spare: GameRecord,
    pub(super) phase_moves: [i64; 3],
    pub(super) phase_seconds: [f64; 3],
    pub(super) clock_at: [(i64, f64, f64); 2],
    pub(super) reviewed: i64,
    pub(super) blunders_short: Blunders,
    pub(super) blunders_spare: Blunders,
}

impl Clocks {
    pub fn add(
        &mut self,
        white: bool,
        result: &str,
        time: &TimeUse,
        verdicts: Option<&[MoveVerdict]>,
    ) {
        self.games += 1;
        let mine = |ply: usize| time.white(ply) == white;
        let plies = time.clocks.len();
        let short = (0..plies)
            .filter(|&ply| mine(ply))
            .any(|ply| time.clocks[ply].is_some_and(|clock| clock < time.initial / 10.0));
        if short {
            add(&mut self.trouble, result);
        } else {
            add(&mut self.spare, result);
        }
        for ply in (0..plies).filter(|&ply| mine(ply)) {
            if let Some(spent) = time.spent(ply) {
                let phase = time.phase(ply);
                self.phase_moves[phase] += 1;
                self.phase_seconds[phase] += spent;
            }
        }
        let first_white = time.white(0);
        let ply_of_move =
            |side_white: bool, n: usize| 2 * (n - 1) + usize::from(side_white != first_white);
        for (slot, &n) in self.clock_at.iter_mut().zip(CLOCK_MOVES.iter()) {
            let at = |side_white: bool| {
                time.clocks
                    .get(ply_of_move(side_white, n))
                    .copied()
                    .flatten()
            };
            if let (Some(own), Some(other)) = (at(white), at(!white)) {
                slot.0 += 1;
                slot.1 += 100.0 * own / time.initial;
                slot.2 += 100.0 * other / time.initial;
            }
        }
        if let Some(verdicts) = verdicts {
            self.reviewed += 1;
            for ply in (0..plies.min(verdicts.len())).filter(|&ply| mine(ply)) {
                let Some(short) = time.short_before(ply) else {
                    continue;
                };
                let bucket = if short {
                    &mut self.blunders_short
                } else {
                    &mut self.blunders_spare
                };
                bucket.moves += 1;
                if verdicts[ply].judgment == Some(Judgment::Blunder) {
                    bucket.blunders += 1;
                }
            }
        }
    }

    pub(crate) fn report(&self) -> TimeUseReport {
        let total: f64 = self.phase_seconds.iter().sum();
        let phases = PHASES
            .iter()
            .enumerate()
            .filter(|&(phase, _)| self.phase_moves[phase] > 0)
            .map(|(phase, name)| PhaseTime {
                phase: *name,
                moves: self.phase_moves[phase],
                seconds: self.phase_seconds[phase] / self.phase_moves[phase] as f64,
                share: (total > 0.0).then(|| 100.0 * self.phase_seconds[phase] / total),
            })
            .collect();
        let clock_at = CLOCK_MOVES
            .iter()
            .zip(self.clock_at.iter())
            .filter(|(_, (games, _, _))| *games > 0)
            .map(|(n, (games, own, other))| ClockAt {
                at_move: *n as i64,
                games: *games,
                player: own / *games as f64,
                opponent: other / *games as f64,
            })
            .collect();
        TimeUseReport {
            games: self.games,
            trouble: self.trouble,
            spare: self.spare,
            phases,
            clock_at,
            blunders: (self.reviewed > 0).then_some(BlundersByTime {
                games: self.reviewed,
                short: self.blunders_short,
                spare: self.blunders_spare,
            }),
        }
    }

    pub fn finish(&self) -> Option<TimeUseReport> {
        (self.games > 0).then(|| self.report())
    }

    pub fn full(&self) -> bool {
        self.games >= CLOCK_LIMIT
    }
}

pub(super) fn time_use_report(
    host: &dyn Host,
    db: &Connection,
    query: &InsightsQueryFields,
    now: f64,
) -> Result<Option<TimeUseReport>> {
    let (clauses, params) = clauses(query, "g.", now)?;
    let where_sql = clauses.join(" AND ");
    const CORRESPONDENCE: &str = Speed::Correspondence.as_str();
    let sql = format!(
        "SELECT g.color, g.pgn,
           (CASE WHEN g.winner IS NULL THEN 'draw' WHEN g.winner = g.color THEN 'win' ELSE 'loss' END),
           (SELECT r.data FROM game_reviews gr JOIN reviews r ON r.key = gr.reviewKey
            WHERE gr.gameId = g.id AND r.complete = 1 ORDER BY r.updatedAt DESC LIMIT 1)
         FROM games g
         WHERE {where_sql} AND g.pgn LIKE '%[%clk %' AND g.speed != '{CORRESPONDENCE}'
         ORDER BY g.createdAt DESC LIMIT {CLOCK_LIMIT}"
    );
    let mut statement = db.prepare(&sql).sql()?;
    let rows = statement
        .query_map(params_from_iter(params.iter()), |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, String>(2)?,
                row.get::<_, Option<String>>(3)?,
            ))
        })
        .sql()?;
    let mut clocks = Clocks::default();
    for row in rows {
        let (color, pgn, result, review) = row.sql()?;
        let Some(time) = time_use(&pgn) else {
            continue;
        };
        let analysed = review
            .and_then(|data| serde_json::from_str::<StoredReview>(&data).ok())
            .and_then(|data| match super::super::reviews::analyse_stored(&data) {
                Ok(analysis) => Some(analysis),
                Err(cause) => {
                    host.log(
                        Level::Debug,
                        "insights",
                        &format!("Review left out of time use: {cause}"),
                    );
                    None
                }
            });
        let verdicts = analysed.as_ref().map(|analysis| analysis.moves.as_slice());
        clocks.add(color == "white", &result, &time, verdicts);
    }
    Ok(clocks.finish())
}

#[derive(Default)]
pub(crate) struct Tactics {
    pub(super) games: i64,
    pub(super) kinds: std::collections::BTreeMap<MissedTactic, (i64, GameRecord)>,
}

impl Tactics {
    pub(crate) fn add(
        &mut self,
        review: &StoredReview,
        verdicts: &[MoveVerdict],
        side: Color,
        result: &str,
    ) {
        self.games += 1;
        let mut seen = std::collections::BTreeSet::new();
        for (_, tactic) in tactics::missed_in(review, verdicts, side) {
            let (moves, record) = self.kinds.entry(tactic).or_default();
            *moves += 1;
            if seen.insert(tactic) {
                add(record, result);
            }
        }
    }

    pub(crate) fn report(self) -> Option<TacticsReport> {
        let games = self.games;
        let mut kinds: Vec<TacticRecord> = self
            .kinds
            .into_iter()
            .map(|(tactic, (moves, record))| TacticRecord {
                tactic,
                moves,
                record,
            })
            .collect();
        kinds.sort_by_key(|kind| std::cmp::Reverse(kind.moves));
        (games > 0).then_some(TacticsReport { games, kinds })
    }
}

pub(super) fn tactics_report(
    host: &dyn Host,
    db: &Connection,
    query: &InsightsQueryFields,
    now: f64,
) -> Result<Option<TacticsReport>> {
    let mut tactics = Tactics::default();
    for (review, color, result) in reviewed_games(db, query, now)? {
        let analysed = match serde_json::from_str::<StoredReview>(&review)
            .map_err(|cause| cause.to_string())
            .and_then(|review| {
                kchess_domain::review::analyse(&review)
                    .map(|analysis| (review, analysis))
                    .map_err(String::from)
            }) {
            Ok(analysed) => analysed,
            Err(cause) => {
                host.log(
                    Level::Debug,
                    "insights",
                    &format!("Review left out of tactics: {cause}"),
                );
                continue;
            }
        };
        let (review, analysis) = analysed;
        let side = if color == "white" {
            Color::White
        } else {
            Color::Black
        };
        tactics.add(&review, &analysis.moves, side, &result);
    }
    Ok(tactics.report())
}
