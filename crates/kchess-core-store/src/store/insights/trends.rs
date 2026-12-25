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

struct ClockedGame {
    side: Color,
    pgn: String,
    result: String,
    review: Option<String>,
}

struct Review {
    data: String,
    games: Vec<(Color, String)>,
}

pub struct TrendRows {
    clocked: Vec<ClockedGame>,
    reviews: HashMap<String, Review>,
}

fn side(color: &str) -> Color {
    if color == "white" {
        Color::White
    } else {
        Color::Black
    }
}

pub fn trend_rows(db: &Connection, query: &InsightsQueryFields, now: f64) -> Result<TrendRows> {
    let mut reviews = HashMap::<String, Review>::new();
    for game in reviewed_games(db, query, now)? {
        reviews
            .entry(game.key)
            .or_insert_with(|| Review {
                data: game.data,
                games: Vec::new(),
            })
            .games
            .push((side(&game.color), game.result));
    }
    let clocked = clocked_games(db, query, now)?;
    let mut statement = db.prepare("SELECT data FROM reviews WHERE key = ?").sql()?;
    for key in clocked.iter().filter_map(|game| game.review.as_ref()) {
        if !reviews.contains_key(key) {
            let data = statement.query_row([key], |row| row.get(0)).sql()?;
            let games = Vec::new();
            reviews.insert(key.clone(), Review { data, games });
        }
    }
    Ok(TrendRows { clocked, reviews })
}

fn clocked_games(
    db: &Connection,
    query: &InsightsQueryFields,
    now: f64,
) -> Result<Vec<ClockedGame>> {
    let (clauses, params) = clauses(query, "g.", now)?;
    let where_sql = clauses.join(" AND ");
    const CORRESPONDENCE: &str = Speed::Correspondence.as_str();
    let sql = format!(
        "SELECT g.color, g.pgn,
           (CASE WHEN g.winner IS NULL THEN 'draw' WHEN g.winner = g.color THEN 'win' ELSE 'loss' END),
           (SELECT r.key FROM game_reviews gr JOIN reviews r ON r.key = gr.reviewKey
            WHERE gr.gameId = g.id AND r.complete = 1 ORDER BY r.updatedAt DESC LIMIT 1)
         FROM games g
         WHERE {where_sql} AND g.pgn LIKE '%[%clk %' AND g.speed != '{CORRESPONDENCE}'
         ORDER BY g.createdAt DESC LIMIT {CLOCK_LIMIT}"
    );
    let mut statement = db.prepare(&sql).sql()?;
    let rows = statement
        .query_map(params_from_iter(params.iter()), |row| {
            Ok(ClockedGame {
                side: side(&row.get::<_, String>(0)?),
                pgn: row.get(1)?,
                result: row.get(2)?,
                review: row.get(3)?,
            })
        })
        .sql()?;
    rows.collect::<std::result::Result<_, _>>().sql()
}

impl TrendRows {
    pub fn reports(self, host: &dyn Host) -> (Option<TimeUseReport>, Option<TacticsReport>) {
        let TrendRows {
            clocked,
            mut reviews,
        } = self;
        let mut clocks = Clocks::default();
        let mut tactics = Tactics::default();
        for game in clocked {
            let Some(time) = time_use(&game.pgn) else {
                continue;
            };
            let analysis = game
                .review
                .and_then(|key| reviews.get_mut(&key))
                .and_then(|review| review.analyse(host, &mut tactics));
            let verdicts = analysis.as_ref().map(|analysis| analysis.moves.as_slice());
            clocks.add(game.side == Color::White, &game.result, &time, verdicts);
        }
        for review in reviews
            .values_mut()
            .filter(|review| !review.games.is_empty())
        {
            review.analyse(host, &mut tactics);
        }
        (clocks.finish(), tactics.report())
    }
}

impl Review {
    fn analyse(&mut self, host: &dyn Host, tactics: &mut Tactics) -> Option<GameAnalysis> {
        let games = std::mem::take(&mut self.games);
        let analysed = serde_json::from_str::<StoredReview>(&self.data)
            .map_err(|cause| cause.to_string())
            .and_then(|review| {
                kchess_domain::review::analyse(&review)
                    .map(|analysis| (review, analysis))
                    .map_err(String::from)
            });
        match analysed {
            Ok((review, analysis)) => {
                for (side, result) in games {
                    tactics.add(&review, &analysis.moves, side, &result);
                }
                Some(analysis)
            }
            Err(cause) => {
                host.log(
                    Level::Debug,
                    "insights",
                    &format!("Review left out of time use and tactics: {cause}"),
                );
                None
            }
        }
    }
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
