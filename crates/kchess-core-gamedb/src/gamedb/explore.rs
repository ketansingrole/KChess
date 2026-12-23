use std::cmp::Reverse;
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Mutex, mpsc};

use rusqlite::types::Value as SqlValue;
use rusqlite::{Connection, OptionalExtension as _, params_from_iter};
use shakmaty::variant::VariantPosition;
use shakmaty::{Bitboard, Board, Color, Move, Position as _, Rank, Role};

use super::tree::{self, Stats, TreeMove};
use super::{deep, schema, search};
use crate::store::sql::Sql as _;
use crate::tasks::lock;
use kchess_contracts::error::{CoreError, Result};
use kchess_contracts::types::{
    ExplorerGame, GameDbPage, GameDbQueryFields, GameDbSide, LookupMove, LookupOptionsFields,
    PositionLookupKind, SavedLookup,
};
use kchess_domain::gamedb;
use kchess_domain::result::GameResult;
use kchess_domain::rules;

const TOP_GAMES: usize = 8;
const BATCH: usize = 1024;
const BROAD_SHARE: f64 = 0.05;
const STRETCHES_PER_CORE: i64 = 4;
const REPLAYED: &str = "g.id, g.fen, g.moves, g.result, g.rating, g.date_key";
const STOPPED: kchess_contracts::said::Said = kchess_contracts::said::THE_LOOKUP_STOPPED;

fn filter_query(database: &str, options: &LookupOptionsFields) -> Option<GameDbQueryFields> {
    let year = |value: &Option<String>| {
        value
            .as_deref()
            .and_then(|text| text.get(..4))
            .and_then(|year| year.parse::<i32>().ok())
    };
    let player = options
        .player
        .as_deref()
        .map(str::trim)
        .filter(|player| !player.is_empty())
        .map(str::to_string);
    let side = player.as_ref().and(options.color).map(|color| match color {
        Color::White => GameDbSide::White,
        Color::Black => GameDbSide::Black,
    });
    let query = GameDbQueryFields {
        database: database.to_string(),
        player,
        side,
        year_from: year(&options.since),
        year_to: year(&options.until),
        min_elo: options.min_elo.filter(|&elo| elo > 0),
        ..GameDbQueryFields::default()
    };
    let filtered = query.player.is_some()
        || query.year_from.is_some()
        || query.year_to.is_some()
        || query.min_elo.is_some();
    filtered.then_some(query)
}

struct Reachable {
    pieces: usize,
    white_home: Bitboard,
    black_home: Bitboard,
    castling: Bitboard,
}

impl Reachable {
    fn of(pos: &VariantPosition) -> Reachable {
        let board = pos.board();
        let pawns = board.by_role(Role::Pawn);
        Reachable {
            pieces: board.occupied().count(),
            white_home: pawns & board.by_color(Color::White) & Bitboard::from_rank(Rank::Second),
            black_home: pawns & board.by_color(Color::Black) & Bitboard::from_rank(Rank::Seventh),
            castling: pos.castles().castling_rights(),
        }
    }

    fn can_follow(&self, pos: &VariantPosition) -> bool {
        let board = pos.board();
        let pawns = board.by_role(Role::Pawn);
        board.occupied().count() >= self.pieces
            && pawns & board.by_color(Color::White) & self.white_home == self.white_home
            && pawns & board.by_color(Color::Black) & self.black_home == self.black_home
            && pos.castles().castling_rights() & self.castling == self.castling
    }
}

struct Target {
    key: u64,
    board: Board,
    turn: Color,
    reachable: Reachable,
    from: usize,
    until: usize,
}

impl Target {
    fn of(pos: &VariantPosition, from: usize, until: usize) -> Target {
        Target {
            key: gamedb::position_key(pos),
            board: pos.board().clone(),
            turn: pos.turn(),
            reachable: Reachable::of(pos),
            from,
            until,
        }
    }

    fn in_time(&self, pos: &VariantPosition, ply: usize) -> bool {
        let captures_needed = pos
            .board()
            .occupied()
            .count()
            .saturating_sub(self.reachable.pieces);
        ply.saturating_add(captures_needed) < self.until
    }

    fn is(&self, pos: &VariantPosition) -> bool {
        pos.turn() == self.turn
            && *pos.board() == self.board
            && gamedb::position_key(pos) == self.key
    }
}

struct Game {
    id: i64,
    fen: Option<String>,
    start: usize,
    end: usize,
    result: Option<i64>,
    rating: Option<i64>,
    date: i64,
}

#[derive(Default)]
struct Batch {
    index: usize,
    games: Vec<Game>,
    moves: Vec<u8>,
}

struct Step {
    pos: VariantPosition,
    reachable: bool,
    hit: bool,
    played: Option<(u8, Move)>,
}

impl Step {
    fn at(pos: VariantPosition, ply: usize, target: &Target) -> Step {
        let reachable = target.reachable.can_follow(&pos) && target.in_time(&pos, ply);
        Step {
            hit: reachable && target.is(&pos),
            reachable,
            pos,
            played: None,
        }
    }
}

fn follow(path: &mut Vec<Step>, code: &[u8], played: &mut Vec<u16>, target: &Target) {
    for (ply, &byte) in code.iter().enumerate() {
        if ply >= target.until {
            return;
        }
        let step = &mut path[ply];
        if !step.reachable {
            return;
        }
        let m = match step.played {
            Some((known, m)) if known == byte => m,
            _ => {
                let Some(m) = gamedb::coded_move(&step.pos, byte) else {
                    return;
                };
                step.played = Some((byte, m));
                path.truncate(ply + 1);
                m
            }
        };
        if path[ply].hit && ply >= target.from {
            played.push(gamedb::pack_move(&m));
        }
        if path.len() == ply + 1 {
            let mut next = path[ply].pos.clone();
            next.play_unchecked(m);
            path.push(Step::at(next, ply + 1, target));
        }
    }
}

trait Tally: Default + Send {
    fn reached(&mut self, game: &Game, played: &[u16]);
    fn join(&mut self, later: Self);
}

impl Tally for HashMap<u16, Stats> {
    fn reached(&mut self, game: &Game, played: &[u16]) {
        let stats = Stats::of(
            game.id,
            GameResult::from_score(game.result),
            game.rating.and_then(|rating| u16::try_from(rating).ok()),
            u32::try_from(game.date).unwrap_or(0),
        );
        for &mv in played {
            self.entry(mv)
                .and_modify(|sum| sum.add(&stats))
                .or_insert(stats);
        }
    }

    fn join(&mut self, later: Self) {
        for (mv, stats) in later {
            self.entry(mv)
                .and_modify(|sum| sum.add(&stats))
                .or_insert(stats);
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Reached {
    pub id: i64,
    pub result: Option<i64>,
    pub rating: Option<i64>,
    pub date: i64,
}

impl Tally for Vec<Reached> {
    fn reached(&mut self, game: &Game, _: &[u16]) {
        self.push(Reached {
            id: game.id,
            result: game.result,
            rating: game.rating,
            date: game.date,
        });
    }

    fn join(&mut self, later: Self) {
        self.extend(later);
    }
}

fn replay<T: Tally>(batch: &Batch, target: &Target) -> T {
    let line = |game: &Game| &batch.moves[game.start..game.end];
    let mut order: Vec<&Game> = batch.games.iter().collect();
    order.sort_unstable_by(|a, b| (&a.fen, line(a)).cmp(&(&b.fen, line(b))));
    let mut tally = T::default();
    let mut played = Vec::new();
    let mut path: Vec<Step> = Vec::new();
    let mut from: Option<&Option<String>> = None;
    for game in order {
        if from != Some(&game.fen) {
            path.clear();
            from = Some(&game.fen);
        }
        if path.is_empty() {
            let Some(start) = gamedb::start_of(game.fen.as_deref()) else {
                continue;
            };
            path.push(Step::at(start, 0, target));
        }
        played.clear();
        follow(&mut path, line(game), &mut played, target);
        if !played.is_empty() {
            tally.reached(game, &played);
        }
    }
    tally
}

fn read_game(row: &rusqlite::Row<'_>, batch: &mut Batch) -> Result<()> {
    let start = batch.moves.len();
    let moves = row.get_ref(2).sql()?.as_blob();
    batch.moves.extend_from_slice(moves.map_err(|e| {
        CoreError::caused_by(kchess_contracts::said::A_GAMES_MOVES_COULD_NOT_BE_READ, e)
    })?);
    batch.games.push(Game {
        id: row.get(0).sql()?,
        fen: row.get(1).sql()?,
        start,
        end: batch.moves.len(),
        result: row.get(3).sql()?,
        rating: row.get(4).sql()?,
        date: row.get(5).sql()?,
    });
    Ok(())
}

fn broad(db: &Connection, query: Option<&GameDbQueryFields>) -> Result<bool> {
    let Some(query) = query else {
        return Ok(true);
    };
    if query.player.is_some()
        || query.opponent.is_some()
        || query.event.is_some()
        || query.eco.is_some()
    {
        return Ok(false);
    }
    let Some(elo) = query.min_elo else {
        return Ok(true);
    };
    let passing: i64 = db
        .query_row(
            "SELECT COUNT(*) FROM games WHERE low_elo >= ?1",
            [i64::from(elo)],
            |row| row.get(0),
        )
        .sql()?;
    let games: i64 = db
        .query_row("SELECT COUNT(*) FROM games", [], |row| row.get(0))
        .sql()?;
    Ok(passing as f64 > games as f64 * BROAD_SHARE)
}

struct Filters {
    narrow: Option<String>,
    kept: String,
    args: Vec<SqlValue>,
    from: &'static str,
}

impl Filters {
    fn of(
        db: &Connection,
        query: Option<&GameDbQueryFields>,
        ids: Option<&[i64]>,
        broad: bool,
    ) -> Result<Filters> {
        let empty = GameDbQueryFields::default();
        let query = query.unwrap_or(&empty);
        let mut args = vec![SqlValue::Integer(search::visible(db)?)];
        let mut kept = vec![
            "g.import_id <= ?1".to_string(),
            "g.result IS NOT NULL".to_string(),
        ];
        let mut narrow = Vec::new();
        if let Some(ids) = ids {
            let listed: Vec<String> = ids.iter().map(i64::to_string).collect();
            narrow.push(format!("id IN ({})", listed.join(",")));
        }
        narrow.extend(search::named(query, search::worded(db)?, &mut args, ""));
        if let Some(eco) = &query.eco {
            args.push(SqlValue::Text(format!("{eco}%")));
            narrow.push(format!("eco LIKE ?{}", args.len()));
        }
        kept.extend(search::result(query).map(str::to_string));
        kept.extend(search::length(query, &mut args));
        for (year, test) in [(query.year_from, ">="), (query.year_to, "<=")] {
            if let Some(year) = year {
                args.push(SqlValue::Integer(i64::from(year)));
                kept.push(format!("g.year {test} ?{}", args.len()));
            }
        }
        if let Some(elo) = query.min_elo {
            args.push(SqlValue::Integer(i64::from(elo)));
            let n = args.len();
            kept.push(format!("g.low_elo >= ?{n}"));
            if !broad && narrow.is_empty() {
                narrow.push(format!("low_elo >= ?{n}"));
            }
        }
        let indexed: bool = db
            .query_row(
                "SELECT EXISTS (SELECT 1 FROM sqlite_master
                 WHERE type = 'index' AND name = 'games_replay')",
                [],
                |row| row.get(0),
            )
            .sql()?;
        Ok(Filters {
            narrow: (!narrow.is_empty()).then(|| narrow.join(" AND ")),
            kept: kept.join(" AND "),
            args,
            from: match (indexed, broad) {
                (true, _) => "INDEXED BY games_replay",
                (false, true) => "NOT INDEXED",
                (false, false) => "",
            },
        })
    }
}

fn by_index<T: Tally>(
    db: &Connection,
    filters: &Filters,
    target: &Target,
    stop: &AtomicBool,
    workers: usize,
) -> Result<Vec<(usize, T)>> {
    let (send, batches) = mpsc::sync_channel::<Batch>(workers * 2);
    let batches = Mutex::new(batches);
    let (answer, answers) = mpsc::channel();
    std::thread::scope(|scope| {
        let (send, answer) = (send, answer);
        let replayer = || {
            let (batches, answer) = (&batches, answer.clone());
            scope.spawn(move || {
                loop {
                    let next = lock(batches).recv();
                    let Ok(batch) = next else {
                        break;
                    };
                    if stop.load(Ordering::Relaxed) {
                        continue;
                    }
                    if answer
                        .send((batch.index, replay::<T>(&batch, target)))
                        .is_err()
                    {
                        break;
                    }
                }
            });
        };
        let mut started = 0;
        let Filters {
            narrow, kept, from, ..
        } = filters;
        let sql = match narrow {
            Some(narrow) => format!(
                "SELECT {REPLAYED} FROM games g {from}
                 WHERE g.id IN (SELECT id FROM games WHERE {narrow}) AND {kept}"
            ),
            None => format!("SELECT {REPLAYED} FROM games g {from} WHERE {kept}"),
        };
        let mut select = db.prepare(&sql).sql()?;
        let mut rows = select.query(params_from_iter(filters.args.iter())).sql()?;
        let mut batch = Batch::default();
        while let Some(row) = rows.next().sql()? {
            read_game(row, &mut batch)?;
            if batch.games.len() == BATCH {
                if stop.load(Ordering::Relaxed) {
                    return Err(CoreError::aborted(STOPPED));
                }
                let index = batch.index + 1;
                let full = std::mem::replace(
                    &mut batch,
                    Batch {
                        index,
                        ..Batch::default()
                    },
                );
                if started < workers {
                    replayer();
                    started += 1;
                }
                if send.send(full).is_err() {
                    break;
                }
            }
        }
        if started == 0 {
            if batch.games.is_empty() {
                return Ok(Vec::new());
            }
            return Ok(vec![(batch.index, replay::<T>(&batch, target))]);
        }
        if !batch.games.is_empty() {
            send.send(batch).ok();
        }
        drop(send);
        drop(answer);
        Ok(answers.iter().collect())
    })
}

fn readers(cores: usize, games: i64) -> usize {
    let batches = usize::try_from(games).map_or(usize::MAX, |games| games.div_ceil(BATCH));
    cores.min(batches).max(1)
}

fn in_file_order<T: Tally>(
    db: &Connection,
    path: &std::path::Path,
    filters: &Filters,
    target: &Target,
    stop: &AtomicBool,
    workers: usize,
) -> Result<Vec<(usize, T)>> {
    let end = |sql: &str| -> Result<Option<i64>> { db.query_row(sql, [], |row| row.get(0)).sql() };
    let (first, last) = (
        end("SELECT MIN(id) FROM games")?,
        end("SELECT MAX(id) FROM games")?,
    );
    let (Some(first), Some(last)) = (first, last) else {
        return Ok(Vec::new());
    };
    let workers = readers(workers, last - first + 1);
    let stretches = i64::try_from(workers).unwrap_or(1) * STRETCHES_PER_CORE;
    let span = (last - first) / stretches + 1;
    let next = AtomicUsize::new(0);
    let Filters {
        kept, args, from, ..
    } = filters;
    let (low, high) = (args.len() + 1, args.len() + 2);
    let sql = format!(
        "SELECT {REPLAYED} FROM games g {from} WHERE g.id BETWEEN ?{low} AND ?{high} AND {kept}"
    );
    let read = |db: &Connection| -> Result<Vec<(usize, T)>> {
        let mut select = db.prepare(&sql).sql()?;
        let mut counted = Vec::new();
        loop {
            let stretch = next.fetch_add(1, Ordering::Relaxed);
            let start = first + i64::try_from(stretch).unwrap_or(i64::MAX / 2) * span;
            if start > last || stop.load(Ordering::Relaxed) {
                return Ok(counted);
            }
            let mut values = args.clone();
            values.push(SqlValue::Integer(start));
            values.push(SqlValue::Integer(start.saturating_add(span - 1)));
            let mut rows = select.query(params_from_iter(values.iter())).sql()?;
            let mut batch = Batch {
                index: stretch,
                ..Batch::default()
            };
            while let Some(row) = rows.next().sql()? {
                read_game(row, &mut batch)?;
                if batch.games.len().is_multiple_of(BATCH) && stop.load(Ordering::Relaxed) {
                    return Ok(counted);
                }
            }
            counted.push((stretch, replay::<T>(&batch, target)));
        }
    };
    if workers == 1 {
        return read(db);
    }
    std::thread::scope(|scope| {
        let readers: Vec<_> = (0..workers)
            .map(|_| scope.spawn(|| read(&schema::open_read(path)?)))
            .collect();
        let mut counted = Vec::new();
        for reader in readers {
            let part = reader
                .join()
                .map_err(|_| CoreError::new(kchess_contracts::said::THE_LOOKUP_FAILED))??;
            counted.extend(part);
        }
        Ok(counted)
    })
}

fn replayed<T: Tally>(
    db: &Connection,
    query: Option<&GameDbQueryFields>,
    ids: Option<&[i64]>,
    target: &Target,
    stop: &AtomicBool,
) -> Result<T> {
    let workers = kchess_host::env::cores();
    let file = db
        .path()
        .filter(|path| !path.is_empty())
        .map(std::path::PathBuf::from);
    let mut counted = match file {
        Some(file) if ids.is_none() && broad(db, query)? => {
            let filters = Filters::of(db, query, None, true)?;
            in_file_order(db, &file, &filters, target, stop, workers)?
        }
        _ => {
            let filters = Filters::of(db, query, ids, false)?;
            by_index(db, &filters, target, stop, workers)?
        }
    };
    if stop.load(Ordering::Relaxed) {
        return Err(CoreError::aborted(STOPPED));
    }
    counted.sort_unstable_by_key(|(index, _)| *index);
    let mut tally = T::default();
    for (_, part) in counted {
        tally.join(part);
    }
    Ok(tally)
}

fn index_depth(db: &Connection) -> Result<usize> {
    let depth: i64 = db
        .query_row("SELECT index_depth FROM meta WHERE id = 1", [], |row| {
            row.get(0)
        })
        .sql()?;
    Ok(usize::try_from(depth).unwrap_or(0))
}

fn passed(db: &Connection, pos: &VariantPosition) -> Result<Option<Option<Vec<i64>>>> {
    if !deep::built(db)? {
        return Ok(Some(None));
    }
    let ids = deep::games(db, gamedb::structure_key(pos))?;
    Ok((!ids.is_empty()).then_some(Some(ids)))
}

fn found(
    db: &Connection,
    query: Option<&GameDbQueryFields>,
    pos: &VariantPosition,
    stop: &AtomicBool,
) -> Result<Vec<TreeMove>> {
    let depth = index_depth(db)?;
    let tree = tree::moves(db, gamedb::position_key(pos))?;
    let mut moves: HashMap<u16, Stats> = match query {
        None => tree.into_iter().map(|m| (m.mv, m.stats)).collect(),
        Some(_) if tree.is_empty() => HashMap::new(),
        Some(_) => replayed(db, query, None, &Target::of(pos, 0, depth), stop)?,
    };
    if let Some(ids) = passed(db, pos)? {
        let later = Target::of(pos, depth, usize::MAX);
        moves.join(replayed(db, query, ids.as_deref(), &later, stop)?);
    }
    let mut moves: Vec<TreeMove> = moves
        .into_iter()
        .map(|(mv, stats)| TreeMove { mv, stats })
        .collect();
    moves.sort_by_key(|m| (Reverse(m.stats.games()), m.mv));
    Ok(moves)
}

pub(crate) fn moves_from(
    db: &Connection,
    pos: &VariantPosition,
    stop: &AtomicBool,
) -> Result<Vec<TreeMove>> {
    found(db, None, pos, stop)
}

pub(crate) fn reached(
    db: &Connection,
    query: &GameDbQueryFields,
    stop: &AtomicBool,
) -> Result<Vec<Reached>> {
    let games = if query.position.is_some() {
        reached_at(db, query, stop)?
    } else {
        super::scan::candidates(db, query)?
    };
    super::scan::kept(db, query, games, stop)
}

fn reached_at(
    db: &Connection,
    query: &GameDbQueryFields,
    stop: &AtomicBool,
) -> Result<Vec<Reached>> {
    let Some(pos) = query.position.as_deref().and_then(rules::standard_from_fen) else {
        return Err(CoreError::new(
            kchess_contracts::said::THAT_POSITION_IS_NOT_LEGAL,
        ));
    };
    let depth = index_depth(db)?;
    let mut games: Vec<Reached> = if tree::moves(db, gamedb::position_key(&pos))?.is_empty() {
        Vec::new()
    } else {
        replayed(db, Some(query), None, &Target::of(&pos, 0, depth), stop)?
    };
    if let Some(ids) = passed(db, &pos)? {
        let later = Target::of(&pos, depth, usize::MAX);
        games.join(replayed(db, Some(query), ids.as_deref(), &later, stop)?);
    }
    games.sort_unstable_by_key(|game| game.id);
    games.dedup_by_key(|game| game.id);
    Ok(games)
}

#[derive(Default)]
pub(crate) struct Listed(Mutex<Option<(String, std::sync::Arc<Vec<Reached>>)>>);

impl Listed {
    pub(crate) fn forget(&self) {
        lock(&self.0).take();
    }
}

pub(crate) fn ids_at(
    db: &Connection,
    query: &GameDbQueryFields,
    stop: &AtomicBool,
) -> Result<Vec<i64>> {
    let mut ids: Vec<i64> = reached(db, query, stop)?
        .into_iter()
        .map(|game| game.id)
        .collect();
    ids.sort_unstable();
    Ok(ids)
}

pub(crate) fn games_at(
    db: &Connection,
    query: &GameDbQueryFields,
    listed: &Listed,
    stop: &AtomicBool,
) -> Result<GameDbPage> {
    let search = GameDbQueryFields {
        sort: None,
        offset: 0,
        limit: 0,
        ..query.clone()
    };
    let key = format!("{} {search:?}", search::visible(db)?);
    let kept = lock(&listed.0)
        .as_ref()
        .filter(|(at, _)| *at == key)
        .map(|(_, games)| std::sync::Arc::clone(games));
    let games = match kept {
        Some(games) => games,
        None => {
            let games = std::sync::Arc::new(reached(db, &search, stop)?);
            *lock(&listed.0) = Some((key, std::sync::Arc::clone(&games)));
            games
        }
    };
    let mut order: Vec<&Reached> = games.iter().collect();
    let sort = search::Order::of(query.sort);
    order.sort_unstable_by(|a, b| sort.compare((a.date, a.rating, a.id), (b.date, b.rating, b.id)));
    let start = (query.offset as usize).min(order.len());
    let end = start.saturating_add(query.limit as usize).min(order.len());
    let mut select = db.prepare_cached(&search::one_game()).sql()?;
    let mut rows = Vec::with_capacity(end - start);
    for game in &order[start..end] {
        rows.extend(select.query_row([game.id], search::row).optional().sql()?);
    }
    Ok(GameDbPage {
        games: rows,
        total: order.len() as u64,
        offset: query.offset,
    })
}

fn listed(db: &Connection, game: i64, san: String) -> Result<Option<ExplorerGame>> {
    let row = db
        .prepare_cached(&search::one_game())
        .sql()?
        .query_row([game], search::row)
        .optional()
        .sql()?;
    Ok(row.map(|row| ExplorerGame {
        id: game.to_string(),
        white: row.white,
        black: row.black,
        white_rating: row.white_elo.map(f64::from),
        black_rating: row.black_elo.map(f64::from),
        winner: row.result.winner(),
        year: row
            .date
            .as_deref()
            .and_then(|date| gamedb::date_parts(date).0)
            .map(i64::from),
        month: None,
        san: Some(san),
    }))
}

pub(crate) fn lookup(
    db: &Connection,
    database: &str,
    fen: &str,
    options: &LookupOptionsFields,
    now: i64,
    stop: &AtomicBool,
) -> Result<SavedLookup> {
    let Some(pos) = rules::standard_from_fen(fen) else {
        return Err(CoreError::new(
            kchess_contracts::said::THAT_POSITION_IS_NOT_LEGAL,
        ));
    };
    let found = found(db, filter_query(database, options).as_ref(), &pos, stop)?;
    let played: Vec<(Stats, Move, String)> = found
        .into_iter()
        .filter_map(|entry| {
            let m = gamedb::unpack_move(&pos, entry.mv)?;
            let san = rules::san_and_play(&mut pos.clone(), m);
            Some((entry.stats, m, san))
        })
        .collect();
    let mut best: Vec<(&Stats, &String)> = Vec::new();
    for (stats, _, san) in &played {
        if !best
            .iter()
            .any(|(other, _)| other.best_game == stats.best_game)
        {
            best.push((stats, san));
        }
    }
    best.sort_by_key(|(stats, _)| (Reverse(stats.best_elo), stats.best_game));
    let mut games = Vec::new();
    for (stats, san) in best.into_iter().take(TOP_GAMES) {
        games.extend(listed(db, stats.best_game, san.clone())?);
    }
    let total = played.iter().map(|(stats, ..)| stats.games()).sum::<u64>();
    Ok(SavedLookup {
        kind: PositionLookupKind::Database,
        fen: fen.to_string(),
        fetched_at: now,
        total: Some(i64::try_from(total).unwrap_or(i64::MAX)),
        opening: None,
        category: None,
        dtz: None,
        games: Some(games),
        moves: played
            .into_iter()
            .map(|(stats, m, san)| LookupMove {
                uci: rules::make_uci(&m),
                san,
                white: Some(i64::from(stats.white)),
                draws: Some(i64::from(stats.draws)),
                black: Some(i64::from(stats.black)),
                ..LookupMove::default()
            })
            .collect(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_game_that_captured_or_moved_a_home_pawn_cannot_come_back() {
        let open = rules::standard_from_fen(
            "rnbqkbnr/pppp1ppp/8/4p3/4P3/8/PPPP1PPP/RNBQKBNR w KQkq - 0 2",
        )
        .unwrap();
        let reachable = Reachable::of(&open);
        assert!(reachable.can_follow(&rules::default_position(shakmaty::variant::Variant::Chess)));
        assert!(reachable.can_follow(&open));
        let d4 =
            rules::standard_from_fen("rnbqkbnr/pppppppp/8/8/3P4/8/PPP1PPPP/RNBQKBNR b KQkq - 0 1")
                .unwrap();
        assert!(
            !reachable.can_follow(&d4),
            "the d-pawn the position has at home moved"
        );
        let traded = rules::standard_from_fen(
            "rnbqkb1r/pppp1ppp/8/4p3/4P3/8/PPPP1PPP/RNBQKB1R w KQkq - 0 4",
        )
        .unwrap();
        assert!(
            !reachable.can_follow(&traded),
            "a piece the position has was captured"
        );
    }
}
