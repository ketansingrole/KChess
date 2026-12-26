use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicBool, Ordering};

use rusqlite::Connection;
use shakmaty::variant::VariantPosition;
use shakmaty::{Color, Move};

use super::tree::Stats;
use super::{explore, search};
use crate::store::sql::Sql as _;
use kchess_contracts::error::{CoreError, Result};
use kchess_contracts::types::{
    GameDbRepertoireCheck, GameDbRepertoireGames, GameDbRepertoireGap, GameDbRepertoireMove,
    GameDbVerdict, RepertoireStep,
};
use kchess_domain::gamedb;
use kchess_domain::result::GameResult;
use kchess_domain::rules;
use kchess_domain::training::repertoire_check::{self, Counts, Verdict};

pub(crate) const OTHERS: usize = 3;
pub(crate) const MOST_GAPS: usize = 100;
pub(crate) const BUILT_PLIES: usize = 20;
pub(crate) const BUILT_GAMES: u64 = 2;
pub(crate) const BUILT_REPLIES: usize = 4;
pub(crate) const BUILT_SHARE: u64 = 5;
pub(crate) const BUILT_MOVES: usize = 2_000;

fn counts(stats: &Stats) -> Counts {
    Counts {
        games: stats.games(),
        white: u64::from(stats.white),
        draws: u64::from(stats.draws),
        black: u64::from(stats.black),
    }
}

fn verdict(verdict: Verdict) -> GameDbVerdict {
    match verdict {
        Verdict::Played => GameDbVerdict::Played,
        Verdict::Unplayed => GameDbVerdict::Unplayed,
        Verdict::Rare => GameDbVerdict::Rare,
        Verdict::Weaker => GameDbVerdict::Weaker,
    }
}

pub(crate) fn check(
    databases: &[(String, Connection)],
    steps: &[RepertoireStep],
    stop: &AtomicBool,
) -> Result<Vec<GameDbRepertoireCheck>> {
    let mut checks = Vec::with_capacity(steps.len());
    for step in steps {
        if stop.load(Ordering::Relaxed) {
            return Err(CoreError::new(
                kchess_contracts::said::THE_REPERTOIRE_CHECK_STOPPED,
            ));
        }
        let Some(pos) = rules::standard_from_fen(&step.fen) else {
            checks.push(GameDbRepertoireCheck {
                fen: step.fen.clone(),
                ..GameDbRepertoireCheck::default()
            });
            continue;
        };
        let mut played: HashMap<u16, Stats> = HashMap::new();
        for (_, db) in databases {
            for found in explore::moves_from(db, &pos, stop)? {
                played.entry(found.mv).or_default().add(&found.stats);
            }
        }
        let total: u64 = played.values().map(Stats::games).sum();
        let white = shakmaty::Position::turn(&pos) == Color::White;
        let describe = |mv: u16, stats: &Stats| -> Option<GameDbRepertoireMove> {
            let m = gamedb::unpack_move(&pos, mv)?;
            Some(GameDbRepertoireMove {
                uci: rules::make_uci(&m),
                san: rules::san_and_play(&mut pos.clone(), m),
                games: stats.games(),
                white: u64::from(stats.white),
                draws: u64::from(stats.draws),
                black: u64::from(stats.black),
                rating: (stats.elo_n > 0)
                    .then(|| u32::try_from(stats.elo_sum / u64::from(stats.elo_n)).ok())
                    .flatten(),
                verdict: None,
            })
        };
        let yours = legal_packed_moves(&pos, &step.moves);
        let mut others: Vec<(u16, &Stats)> = played
            .iter()
            .filter(|(mv, _)| !yours.contains(mv))
            .map(|(mv, stats)| (*mv, stats))
            .collect();
        others.sort_by_key(|(mv, stats)| (std::cmp::Reverse(stats.games()), *mv));
        let none = Stats::default();
        let mut moves = Vec::new();
        for &mv in &yours {
            let stats = played.get(&mv).unwrap_or(&none);
            let main_alternative = others.first().map(|(_, stats)| counts(stats));
            let judged = repertoire_check::verdict(counts(stats), main_alternative, total, white);
            moves.extend(describe(mv, stats).map(|described| GameDbRepertoireMove {
                verdict: Some(verdict(judged)),
                ..described
            }));
        }
        moves.extend(
            others
                .iter()
                .take(OTHERS)
                .filter_map(|(mv, stats)| describe(*mv, stats)),
        );
        checks.push(GameDbRepertoireCheck {
            fen: step.fen.clone(),
            games: total,
            moves,
        });
    }
    Ok(checks)
}

struct Gap {
    step: usize,
    found: GameDbRepertoireGap,
    last_date_key: i64,
}

pub(crate) fn your_games(
    db: &Connection,
    steps: &[RepertoireStep],
    color: Color,
    names: &[String],
    stop: &AtomicBool,
) -> Result<GameDbRepertoireGames> {
    follow(db, steps, color, names, color, stop)
}

pub(crate) fn player_games(
    db: &Connection,
    steps: &[RepertoireStep],
    color: Color,
    name: &str,
    stop: &AtomicBool,
) -> Result<GameDbRepertoireGames> {
    follow(db, steps, color, &[name.to_string()], !color, stop)
}

fn legal_packed_moves(pos: &VariantPosition, ucis: &[String]) -> Vec<u16> {
    let mut packed: Vec<u16> = Vec::new();
    for uci in ucis {
        let Some(m) = rules::parse_uci(uci).and_then(|m| rules::legal_move(pos, m)) else {
            continue;
        };
        let mv = gamedb::pack_move(&m);
        if !packed.contains(&mv) {
            packed.push(mv);
        }
    }
    packed
}

fn positions(steps: &[RepertoireStep]) -> HashMap<u64, (usize, Vec<u16>)> {
    let mut at: HashMap<u64, (usize, Vec<u16>)> = HashMap::new();
    for (index, step) in steps.iter().enumerate() {
        let Some(pos) = rules::standard_from_fen(&step.fen) else {
            continue;
        };
        let (_, book) = at
            .entry(gamedb::position_key(&pos))
            .or_insert_with(|| (index, Vec::new()));
        for mv in legal_packed_moves(&pos, &step.moves) {
            if !book.contains(&mv) {
                book.push(mv);
            }
        }
    }
    at
}

fn counted_moves(
    at: &HashMap<u64, (usize, Vec<u16>)>,
    mut pos: VariantPosition,
    moves: Vec<Move>,
    side: Color,
    choices: bool,
) -> (Vec<(usize, VariantPosition, Move, bool)>, bool) {
    let mut counted = Vec::new();
    let mut inside = false;
    for m in moves {
        match at.get(&gamedb::position_key(&pos)) {
            Some((step, book)) => {
                inside = true;
                let prepared = book.contains(&gamedb::pack_move(&m));
                let theirs = shakmaty::Position::turn(&pos) == side;
                if (choices && theirs) || (!choices && !prepared) {
                    counted.push((*step, pos.clone(), m, prepared));
                }
                if !prepared {
                    break;
                }
            }
            None if inside => break,
            None => {}
        }
        shakmaty::Position::play_unchecked(&mut pos, m);
    }
    (counted, inside)
}

fn follow(
    db: &Connection,
    steps: &[RepertoireStep],
    color: Color,
    names: &[String],
    side: Color,
    stop: &AtomicBool,
) -> Result<GameDbRepertoireGames> {
    let names: HashSet<String> = names
        .iter()
        .map(|name| name.trim().to_lowercase())
        .collect();
    let choices = side != color;
    let at = positions(steps);
    let mut statement = db
        .prepare(
            "SELECT w.name, b.name, g.fen, g.moves, g.result, g.date, g.date_key FROM games g
             JOIN players w ON w.id = g.white JOIN players b ON b.id = g.black
             WHERE g.import_id <= ?1",
        )
        .sql()?;
    let mut rows = statement.query([search::visible(db)?]).sql()?;
    let (mut games, mut reached) = (0, 0);
    let mut gaps: HashMap<(usize, u16), Gap> = HashMap::new();
    while let Some(row) = rows.next().sql()? {
        if stop.load(Ordering::Relaxed) {
            return Err(CoreError::new(
                kchess_contracts::said::THE_REPERTOIRE_CHECK_STOPPED,
            ));
        }
        let player: String = row.get(if side == Color::White { 0 } else { 1 }).sql()?;
        if !names.contains(&player.trim().to_lowercase()) {
            continue;
        }
        games += 1;
        let fen: Option<String> = row.get(2).sql()?;
        let code: Vec<u8> = row.get(3).sql()?;
        let Some((pos, moves)) = gamedb::start_of(fen.as_deref())
            .and_then(|start| Some((start.clone(), gamedb::decode_line(&start, &code)?)))
        else {
            continue;
        };
        let (counted, inside) = counted_moves(&at, pos, moves, side, choices);
        reached += u64::from(inside);
        if counted.is_empty() {
            continue;
        }
        let outcome = GameResult::from_score(row.get(4).sql()?);
        let (date, key): (Option<String>, i64) = (row.get(5).sql()?, row.get(6).sql()?);
        for (step, from, m, prepared) in counted {
            let gap = gaps
                .entry((step, gamedb::pack_move(&m)))
                .or_insert_with(|| Gap {
                    step,
                    found: GameDbRepertoireGap {
                        step: u32::try_from(step).unwrap_or(u32::MAX),
                        uci: rules::make_uci(&m),
                        san: rules::san_and_play(&mut from.clone(), m),
                        yours: shakmaty::Position::turn(&from) == color,
                        prepared,
                        ..GameDbRepertoireGap::default()
                    },
                    last_date_key: i64::MIN,
                });
            gap.found.games += 1;
            match (outcome, color) {
                (GameResult::WhiteWins, Color::White) | (GameResult::BlackWins, Color::Black) => {
                    gap.found.won += 1
                }
                (GameResult::WhiteWins, Color::Black) | (GameResult::BlackWins, Color::White) => {
                    gap.found.lost += 1
                }
                (GameResult::Draw, _) => gap.found.drawn += 1,
                (GameResult::Unknown, _) => {}
            }
            if key > gap.last_date_key {
                gap.last_date_key = key;
                gap.found.last = date.clone();
            }
        }
    }
    let mut gaps: Vec<Gap> = gaps.into_values().collect();
    gaps.sort_by_key(|gap| {
        (
            gap.found.prepared,
            std::cmp::Reverse(gap.found.games),
            std::cmp::Reverse(gap.last_date_key),
            gap.step,
            gap.found.uci.clone(),
        )
    });
    let gaps = gaps
        .into_iter()
        .take(MOST_GAPS)
        .map(|gap| gap.found)
        .collect();
    Ok(GameDbRepertoireGames {
        games,
        reached,
        gaps,
    })
}

#[derive(Default)]
struct Counted {
    games: u64,
    next: HashMap<u16, Counted>,
}

pub(crate) fn build(
    db: &Connection,
    color: Color,
    names: &[String],
    stop: &AtomicBool,
) -> Result<(u64, kchess_domain::tree::TreeNode)> {
    let names: HashSet<String> = names
        .iter()
        .map(|name| name.trim().to_lowercase())
        .collect();
    let start = rules::default_position(shakmaty::variant::Variant::Chess);
    let standard_start_key = gamedb::position_key(&start);
    let mut statement = db
        .prepare(
            "SELECT w.name, b.name, g.fen, g.moves FROM games g
             JOIN players w ON w.id = g.white JOIN players b ON b.id = g.black
             WHERE g.import_id <= ?1",
        )
        .sql()?;
    let mut rows = statement.query([search::visible(db)?]).sql()?;
    let mut games = 0;
    let mut root = Counted::default();
    while let Some(row) = rows.next().sql()? {
        if stop.load(Ordering::Relaxed) {
            return Err(CoreError::new(
                kchess_contracts::said::MAKING_THE_REPERTOIRE_STOPPED,
            ));
        }
        let player: String = row.get(if color == Color::White { 0 } else { 1 }).sql()?;
        if !names.contains(&player.trim().to_lowercase()) {
            continue;
        }
        let fen: Option<String> = row.get(2).sql()?;
        let code: Vec<u8> = row.get(3).sql()?;
        let Some((_, moves)) = gamedb::start_of(fen.as_deref())
            .filter(|from| gamedb::position_key(from) == standard_start_key)
            .and_then(|from| Some(((), gamedb::decode_line(&from, &code)?)))
        else {
            continue;
        };
        games += 1;
        let mut at = &mut root;
        at.games += 1;
        for m in moves.iter().take(BUILT_PLIES) {
            at = at.next.entry(gamedb::pack_move(m)).or_default();
            at.games += 1;
        }
    }
    let mut tree = kchess_domain::tree::TreeNode::new(None);
    let mut moves = 0;
    grow(&mut tree, "", &start, &root, color, &mut moves);
    Ok((games, tree))
}

fn grow(
    tree: &mut kchess_domain::tree::TreeNode,
    path: &str,
    pos: &shakmaty::variant::VariantPosition,
    counted: &Counted,
    color: Color,
    moves: &mut usize,
) {
    let mut next: Vec<(u16, &Counted)> = counted
        .next
        .iter()
        .filter(|(_, after)| after.games >= BUILT_GAMES)
        .map(|(mv, after)| (*mv, after))
        .collect();
    next.sort_by_key(|(mv, after)| (std::cmp::Reverse(after.games), *mv));
    if shakmaty::Position::turn(pos) == color {
        next.truncate(1);
    } else {
        next.retain(|(_, after)| after.games * 100 >= counted.games * BUILT_SHARE);
        next.truncate(BUILT_REPLIES);
    }
    for (mv, after) in next {
        if *moves >= BUILT_MOVES {
            return;
        }
        let Some(m) = gamedb::unpack_move(pos, mv) else {
            continue;
        };
        let Some(child) = tree.add_move(path, &rules::make_uci(&m)) else {
            continue;
        };
        *moves += 1;
        let mut played = pos.clone();
        shakmaty::Position::play_unchecked(&mut played, m);
        grow(tree, &child, &played, after, color, moves);
    }
}
