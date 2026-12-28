use rusqlite::types::Value as SqlValue;
use rusqlite::{Connection, OptionalExtension as _, Row, params_from_iter};

use crate::store::sql::Sql as _;
use kchess_contracts::error::{CoreError, Result};
use kchess_contracts::types::{
    GameDbPage, GameDbQueryFields, GameDbResult, GameDbRow, GameDbSide, GameDbSort,
};
use kchess_domain::gamedb::{self, Stored};
use kchess_domain::result::GameResult;

pub(super) fn player_id(db: &Connection, name: &str) -> Result<Option<i64>> {
    db.query_row("SELECT id FROM players WHERE name = ?1", [name], |row| {
        row.get(0)
    })
    .optional()
    .sql()
}

pub(super) fn visible(db: &Connection) -> Result<i64> {
    db.prepare_cached("SELECT COALESCE(MAX(id), 0) FROM imports WHERE finished_at IS NOT NULL")
        .and_then(|mut statement| statement.query_row([], |row| row.get(0)))
        .sql()
}

pub(super) fn worded(db: &Connection) -> Result<bool> {
    db.query_row(
        "SELECT EXISTS (SELECT 1 FROM sqlite_master WHERE type = 'table' AND name = 'player_words')",
        [],
        |row| row.get(0),
    )
    .sql()
}

pub(super) fn names(table: &str, words: &str, worded: bool, args: &mut Vec<SqlValue>) -> String {
    let folded = gamedb::fold_name(words);
    let words: Vec<&str> = folded.split(' ').filter(|word| !word.is_empty()).collect();
    if words.is_empty() {
        return format!("SELECT id FROM {table} WHERE 0");
    }
    if worded {
        let index = if table == "players" {
            "player_words"
        } else {
            "event_words"
        };
        let starting = words.iter().map(|word| {
            args.push(SqlValue::Text((*word).to_string()));
            args.push(SqlValue::Text(format!("{word}{}", char::MAX)));
            let (a, b) = (args.len() - 1, args.len());
            format!("SELECT id FROM {index} WHERE word >= ?{a} AND word < ?{b}")
        });
        return starting.collect::<Vec<_>>().join(" INTERSECT ");
    }
    let clauses: Vec<String> = words
        .iter()
        .map(|word| {
            args.push(SqlValue::Text(format!("{word}%")));
            args.push(SqlValue::Text(format!("% {word}%")));
            let (a, b) = (args.len() - 1, args.len());
            format!("(norm LIKE ?{a} OR norm LIKE ?{b})")
        })
        .collect();
    format!("SELECT id FROM {table} WHERE {}", clauses.join(" AND "))
}

pub(super) fn named(
    query: &GameDbQueryFields,
    worded: bool,
    args: &mut Vec<SqlValue>,
    games: &str,
) -> Vec<String> {
    let mut clauses = Vec::new();
    let side = query.side.unwrap_or(GameDbSide::Either);
    if let Some(player) = &query.player {
        let ids = names("players", player, worded, args);
        clauses.push(match side {
            GameDbSide::White => format!("{games}white IN ({ids})"),
            GameDbSide::Black => format!("{games}black IN ({ids})"),
            GameDbSide::Either => {
                format!("({games}white IN ({ids}) OR {games}black IN ({ids}))")
            }
        });
        if let Some(opponent) = &query.opponent {
            let others = names("players", opponent, worded, args);
            clauses.push(match side {
                GameDbSide::White => format!("{games}black IN ({others})"),
                GameDbSide::Black => format!("{games}white IN ({others})"),
                GameDbSide::Either => format!(
                    "(({games}white IN ({ids}) AND {games}black IN ({others}))
                      OR ({games}black IN ({ids}) AND {games}white IN ({others})))"
                ),
            });
        }
    } else if let Some(opponent) = &query.opponent {
        let others = names("players", opponent, worded, args);
        clauses.push(format!(
            "({games}white IN ({others}) OR {games}black IN ({others}))"
        ));
    }
    if let Some(event) = &query.event {
        let ids = names("events", event, worded, args);
        clauses.push(format!("{games}event IN ({ids})"));
    }
    clauses
}

pub(super) fn result(query: &GameDbQueryFields) -> Option<&'static str> {
    query.result.map(|result| match result {
        GameDbResult::White => "g.result = 1",
        GameDbResult::Draw => "g.result = 0",
        GameDbResult::Black => "g.result = -1",
    })
}

pub(super) fn length(query: &GameDbQueryFields, args: &mut Vec<SqlValue>) -> Vec<String> {
    [(query.min_moves, ">="), (query.max_moves, "<=")]
        .into_iter()
        .filter_map(|(moves, test)| {
            args.push(SqlValue::Integer(i64::from(moves?)));
            Some(format!("(g.plies + 1) / 2 {test} ?{}", args.len()))
        })
        .collect()
}

const IMPORT_IS_FINISHED: &str = "g.import_id <= ?1";
const EVERY_IMPORT_IS_FINISHED: &str = "?1 >= 0";

fn finds_games_by_one_index(query: &GameDbQueryFields) -> bool {
    let through_an_index = [
        query.player.is_some(),
        query.opponent.is_some(),
        query.event.is_some(),
        query.eco.is_some(),
        query.min_elo.is_some(),
    ];
    let reads_each_game = query.result.is_some()
        || query.year_from.is_some()
        || query.year_to.is_some()
        || query.min_moves.is_some()
        || query.max_moves.is_some();
    !reads_each_game && through_an_index.into_iter().filter(|given| *given).count() == 1
}

fn holds_unfinished_games(db: &Connection) -> Result<bool> {
    db.query_row(
        "SELECT EXISTS (SELECT 1 FROM games WHERE import_id > ?1)",
        [visible(db)?],
        |row| row.get(0),
    )
    .sql()
}

pub(super) fn without_reading_imports(
    db: &Connection,
    query: &GameDbQueryFields,
    clauses: String,
) -> Result<String> {
    if !finds_games_by_one_index(query) || holds_unfinished_games(db)? {
        return Ok(clauses);
    }
    Ok(clauses.replace(IMPORT_IS_FINISHED, EVERY_IMPORT_IS_FINISHED))
}

pub(super) fn filters(
    query: &GameDbQueryFields,
    visible: i64,
    worded: bool,
) -> (String, Vec<SqlValue>) {
    let mut args = vec![SqlValue::Integer(visible)];
    let mut clauses = vec![IMPORT_IS_FINISHED.to_string()];
    clauses.extend(named(query, worded, &mut args, "g."));
    if let Some(year) = query.year_from {
        args.push(SqlValue::Integer(i64::from(year)));
        clauses.push(format!("g.year >= ?{}", args.len()));
    }
    if let Some(year) = query.year_to {
        args.push(SqlValue::Integer(i64::from(year)));
        clauses.push(format!("g.year <= ?{}", args.len()));
    }
    if let Some(elo) = query.min_elo {
        args.push(SqlValue::Integer(i64::from(elo)));
        let n = args.len();
        clauses.push(format!("g.low_elo >= ?{n}"));
    }
    clauses.extend(result(query).map(str::to_string));
    clauses.extend(length(query, &mut args));
    if let Some(eco) = &query.eco {
        args.push(SqlValue::Text(format!("{eco}%")));
        clauses.push(format!("g.eco LIKE ?{}", args.len()));
    }
    (clauses.join(" AND "), args)
}

pub(super) fn row(row: &Row<'_>) -> rusqlite::Result<GameDbRow> {
    let elo = |value: Option<i64>| value.and_then(|elo| u32::try_from(elo).ok());
    Ok(GameDbRow {
        id: row.get::<_, i64>(0)? as u64,
        white: row.get(1)?,
        black: row.get(2)?,
        white_elo: elo(row.get(3)?),
        black_elo: elo(row.get(4)?),
        result: GameResult::from_score(row.get(5)?),
        event: row.get(6)?,
        site: row.get(7)?,
        date: row.get(8)?,
        round: row.get(9)?,
        eco: row.get(10)?,
        opening: row.get(11)?,
        plies: row.get(12)?,
    })
}

pub(super) const COLUMNS: &str =
    "g.id, w.name, b.name, g.white_elo, g.black_elo, g.result, e.name, g.site,
    g.date, g.round, g.eco, g.opening, g.plies";

pub(super) const JOINS: &str = "JOIN players w ON w.id = g.white JOIN players b ON b.id = g.black
    LEFT JOIN events e ON e.id = g.event";

pub(super) fn one_game() -> String {
    format!("SELECT {COLUMNS} FROM games g NOT INDEXED {JOINS} WHERE g.id = ?1 + 0")
}

pub(super) fn rows(db: &Connection, ids: &[i64]) -> Result<Vec<GameDbRow>> {
    let mut select = db.prepare_cached(&one_game()).sql()?;
    let mut rows = Vec::with_capacity(ids.len());
    for id in ids {
        rows.extend(select.query_row([id], row).optional().sql()?);
    }
    Ok(rows)
}

#[derive(Clone, Copy)]
enum OrderKey {
    Date,
    Rating,
    Interest,
}

#[derive(Clone, Copy)]
pub(crate) struct Order {
    key: OrderKey,
    descending: bool,
}

impl Order {
    pub(crate) fn of(sort: Option<GameDbSort>) -> Order {
        let (key, descending) = match sort.unwrap_or(GameDbSort::Newest) {
            GameDbSort::Newest => (OrderKey::Date, true),
            GameDbSort::Oldest => (OrderKey::Date, false),
            GameDbSort::Rating => (OrderKey::Rating, true),
            GameDbSort::Interest => (OrderKey::Interest, true),
        };
        Order { key, descending }
    }

    pub(crate) fn answerable(self, db: &Connection) -> Result<Order> {
        let unscored = matches!(self.key, OrderKey::Interest) && !super::interest::built(db)?;
        Ok(if unscored {
            Order {
                key: OrderKey::Rating,
                ..self
            }
        } else {
            self
        })
    }

    fn reversed(self) -> Order {
        Order {
            descending: !self.descending,
            ..self
        }
    }

    fn source(self, through_scores: bool) -> &'static str {
        match self.key {
            OrderKey::Interest if through_scores => {
                "interest i CROSS JOIN games g ON g.id = i.game"
            }
            OrderKey::Interest => "games g CROSS JOIN interest i ON i.game = g.id",
            OrderKey::Date | OrderKey::Rating => "games g",
        }
    }

    fn may_skip_a_narrower_index(self, query: &GameDbQueryFields) -> bool {
        matches!(self.key, OrderKey::Interest)
            || (query.min_elo.is_some() && !names_players_or_event(query))
    }

    fn fills_before_matches_are_sorted(
        self,
        query: &GameDbQueryFields,
        window: Window,
        matches: u64,
        games: u64,
    ) -> bool {
        let matches_score_low =
            query.result == Some(GameDbResult::Draw) || query.max_moves.is_some();
        let matches_come_last = matches!(self.key, OrderKey::Interest) && matches_score_low;
        self.descending
            && !matches_come_last
            && self.may_skip_a_narrower_index(query)
            && window.fills_early(matches, games)
    }

    fn matches_may_bunch_at_one_end(self, query: &GameDbQueryFields) -> bool {
        match self.key {
            OrderKey::Date => query.min_elo.is_some(),
            OrderKey::Rating => query.min_elo.is_some() || query.year_from.is_some(),
            OrderKey::Interest => false,
        }
    }

    fn sql(self, sorting_matches: bool) -> String {
        let (column, id) = match self.key {
            OrderKey::Date if sorting_matches => ("+g.date_key", "+g.id"),
            OrderKey::Rating if sorting_matches => ("+g.rating", "+g.id"),
            OrderKey::Date => ("g.date_key", "g.id"),
            OrderKey::Rating => ("g.rating", "g.id"),
            OrderKey::Interest => ("i.score", "i.game"),
        };
        let direction = if self.descending { "DESC" } else { "ASC" };
        format!("{column} {direction}, {id} {direction}")
    }

    pub(crate) fn sorted(
        self,
        db: &Connection,
        games: &[super::explore::Reached],
    ) -> Result<Vec<i64>> {
        let mut interest = match self.key {
            OrderKey::Interest => Some(
                db.prepare_cached("SELECT score FROM interest WHERE game = ?1")
                    .sql()?,
            ),
            OrderKey::Date | OrderKey::Rating => None,
        };
        let mut order: Vec<(Option<i64>, i64)> = games
            .iter()
            .map(|game| {
                let value = match (self.key, &mut interest) {
                    (OrderKey::Interest, Some(select)) => select
                        .query_row([game.id], |row| row.get(0))
                        .optional()
                        .sql()?,
                    (OrderKey::Rating, _) => game.rating,
                    _ => Some(game.date),
                };
                Ok((value, game.id))
            })
            .collect::<Result<_>>()?;
        order.sort_unstable();
        if self.descending {
            order.reverse();
        }
        Ok(order.into_iter().map(|(_, id)| id).collect())
    }
}

fn names_players_or_event(query: &GameDbQueryFields) -> bool {
    query.player.is_some() || query.opponent.is_some() || query.event.is_some()
}

pub(super) fn games_to_look_through(db: &Connection) -> Result<u64> {
    if !holds_unfinished_games(db)? {
        return super::schema::finished_games(db);
    }
    db.query_row("SELECT COALESCE(MAX(id), 0) FROM games", [], |row| {
        row.get(0)
    })
    .sql()
    .map(i64::unsigned_abs)
}

pub(super) fn ids_per_game(db: &Connection) -> Result<i64> {
    let ids: Option<i64> = db
        .query_row(
            "SELECT (SELECT MAX(id) FROM games) - (SELECT MIN(id) FROM games) + 1",
            [],
            |row| row.get(0),
        )
        .sql()?;
    let games = i64::try_from(games_to_look_through(db)?).unwrap_or(i64::MAX);
    Ok((ids.unwrap_or(0) / games.max(1)).max(1))
}

#[derive(Clone, Copy)]
struct Window {
    offset: u64,
    limit: u64,
}

impl Window {
    fn end(self) -> u64 {
        self.offset + self.limit
    }

    fn rows(self, matches: u64) -> u64 {
        self.limit.min(matches.saturating_sub(self.offset))
    }

    fn counted_from_the_end(self, matches: u64) -> Window {
        let rows = self.rows(matches);
        Window {
            offset: matches.saturating_sub(self.offset) - rows,
            limit: self.limit,
        }
    }

    fn reads_every_match(self, matches: u64) -> bool {
        self.end() > matches
    }

    fn may_hold_every_match(self, matches: u64) -> bool {
        matches <= self.limit
    }

    fn fills_early(self, matches: u64, games: u64) -> bool {
        u128::from(self.end()) * u128::from(games) <= u128::from(matches) * u128::from(matches)
    }

    fn likely_filled_by(self, matches: u64, games: u64) -> u64 {
        self.end().saturating_mul(4).saturating_mul(games) / matches
    }

    fn is_in_last_quarter(self, matches: u64) -> bool {
        self.offset > matches / 4 * 3
    }

    fn is_surely_nearer_the_end(self, games: u64) -> bool {
        games.saturating_sub(self.offset) <= self.end()
    }
}

pub(super) struct PageSql {
    pub(super) sql: String,
    pub(super) among_the_first_games: Option<String>,
    pub(super) rows: usize,
    pub(super) from_the_end: bool,
}

fn date_bounds(query: &GameDbQueryFields, args: &mut Vec<SqlValue>) -> Vec<String> {
    [
        (query.year_from.map(i64::from), ">="),
        (query.year_to.map(|year| i64::from(year) + 1), "<"),
    ]
    .into_iter()
    .filter_map(|(year, test)| {
        args.push(SqlValue::Integer(year? * 10_000));
        Some(format!("g.date_key {test} ?{}", args.len()))
    })
    .collect()
}

pub(super) fn page_sql(
    db: &Connection,
    query: &GameDbQueryFields,
    matches: u64,
    clauses: &str,
    args: &mut Vec<SqlValue>,
) -> Result<Option<PageSql>> {
    let mut window = Window {
        offset: u64::from(query.offset),
        limit: u64::from(query.limit),
    };
    let rows = window.rows(matches);
    if rows == 0 {
        return Ok(None);
    }
    let games = games_to_look_through(db)?;
    let mut order = Order::of(query.sort).answerable(db)?;
    let mut in_order = order.fills_before_matches_are_sorted(query, window, matches, games);
    let surely_nearer = window.is_surely_nearer_the_end(games);
    let likely_nearer = !in_order && !order.matches_may_bunch_at_one_end(query);
    let from_the_end = window.is_in_last_quarter(matches)
        && (surely_nearer || likely_nearer || window.reads_every_match(matches));
    if from_the_end {
        order = order.reversed();
        window = window.counted_from_the_end(matches);
        in_order = (surely_nearer && order.may_skip_a_narrower_index(query))
            || order.fills_before_matches_are_sorted(query, window, matches, games);
    }
    let sorts_matches =
        !matches!(order.key, OrderKey::Interest) && window.may_hold_every_match(matches);
    let sorts_past_a_common_rating = match query.min_elo {
        Some(elo) if sorts_matches && !names_players_or_event(query) => rating_is_broad(db, elo)?,
        _ => false,
    };
    let skips_rating_index = in_order || sorts_past_a_common_rating;
    let mut clauses = clauses.to_string();
    if skips_rating_index {
        clauses = clauses.replace("g.low_elo", "+g.low_elo");
    }
    let has_narrower_index =
        names_players_or_event(query) || (query.min_elo.is_some() && !skips_rating_index);
    if matches!(order.key, OrderKey::Date) && !has_narrower_index {
        for bound in date_bounds(query, args) {
            clauses.push_str(" AND ");
            clauses.push_str(&bound);
        }
    }
    let first_games = window.likely_filled_by(matches, games);
    let tries_the_first_games = query.player.is_some()
        && !matches!(order.key, OrderKey::Interest)
        && first_games <= matches / 4;
    let (source, order) = (order.source(in_order), order.sql(sorts_matches));
    for bound in [window.limit, window.offset] {
        args.push(SqlValue::Integer(i64::try_from(bound).unwrap_or(i64::MAX)));
    }
    let (limit, offset) = (args.len() - 1, args.len());
    let page_of = |source: &str| {
        format!(
            "SELECT g.id FROM {source} WHERE {clauses}
             ORDER BY {order} LIMIT ?{limit} OFFSET ?{offset}"
        )
    };
    Ok(Some(PageSql {
        sql: page_of(source),
        among_the_first_games: tries_the_first_games.then(|| {
            page_of(&format!(
                "(SELECT * FROM games g ORDER BY {order} LIMIT {first_games}) g"
            ))
        }),
        rows: usize::try_from(rows).unwrap_or(usize::MAX),
        from_the_end,
    }))
}

pub(crate) fn games(db: &Connection, query: &GameDbQueryFields) -> Result<GameDbPage> {
    let unchanging = db.unchecked_transaction().sql()?;
    let db = &*unchanging;
    let (clauses, mut args) = filters(query, visible(db)?, worded(db)?);
    let clauses = without_reading_imports(db, query, clauses)?;
    let total: i64 = db
        .query_row(
            &count_sql(db, query, &clauses)?,
            params_from_iter(args.iter()),
            |row| row.get(0),
        )
        .sql()?;
    let total = u64::try_from(total).unwrap_or(0);
    let Some(page) = page_sql(db, query, total, &clauses, &mut args)? else {
        return Ok(GameDbPage {
            games: Vec::new(),
            total,
            offset: query.offset,
        });
    };
    let found = |sql: &str| {
        db.prepare(sql)
            .sql()?
            .query_map(params_from_iter(args.iter()), |row| row.get(0))
            .sql()?
            .collect::<rusqlite::Result<Vec<i64>>>()
            .sql()
    };
    let mut ids = match &page.among_the_first_games {
        Some(sql) => found(sql)?,
        None => Vec::new(),
    };
    if ids.len() < page.rows {
        ids = found(&page.sql)?;
    }
    ids.truncate(page.rows);
    if page.from_the_end {
        ids.reverse();
    }
    Ok(GameDbPage {
        games: rows(db, &ids)?,
        total,
        offset: query.offset,
    })
}

pub(crate) fn ids(db: &Connection, query: &GameDbQueryFields) -> Result<Vec<i64>> {
    let (clauses, args) = filters(query, visible(db)?, worded(db)?);
    let mut select = db
        .prepare(&format!(
            "SELECT g.id FROM games g WHERE {clauses} ORDER BY g.id"
        ))
        .sql()?;
    select
        .query_map(params_from_iter(args.iter()), |row| row.get(0))
        .sql()?
        .collect::<rusqlite::Result<Vec<i64>>>()
        .sql()
}

fn rating_is_broad(db: &Connection, elo: u32) -> Result<bool> {
    let few = games_to_look_through(db)? as f64 * super::explore::BROAD_SHARE;
    db.query_row(
        "SELECT EXISTS (SELECT 1 FROM games WHERE low_elo >= ?1 LIMIT 1 OFFSET ?2)",
        rusqlite::params![elo, few as i64],
        |row| row.get(0),
    )
    .sql()
}

pub(super) fn count_sql(
    db: &Connection,
    query: &GameDbQueryFields,
    clauses: &str,
) -> Result<String> {
    let replay_index_covers = !names_players_or_event(query)
        && query.eco.is_none()
        && query.min_moves.is_none()
        && query.max_moves.is_none();
    let through_replay_index = match query.min_elo {
        Some(elo) if replay_index_covers && clauses.contains(IMPORT_IS_FINISHED) => {
            rating_is_broad(db, elo)? && super::schema::replay_indexed(db)?
        }
        _ => false,
    };
    let from = if through_replay_index {
        "games g INDEXED BY games_replay"
    } else {
        "games g"
    };
    Ok(format!("SELECT COUNT(*) FROM {from} WHERE {clauses}"))
}

pub(crate) const STORED_COLUMNS: &str = "w.name, b.name, e.name, g.site, g.date, g.year, g.round,
    g.white_elo, g.black_elo, g.result, g.eco, g.opening, g.fen, g.plies, g.moves, g.extra";

pub(crate) fn stored_row(row: &Row) -> rusqlite::Result<Stored> {
    let elo = |value: Option<i64>| value.and_then(|elo| u16::try_from(elo).ok());
    let date: Option<String> = row.get(4)?;
    Ok(Stored {
        white: row.get(0)?,
        black: row.get(1)?,
        event: row.get(2)?,
        site: row.get(3)?,
        month: date.as_deref().and_then(|d| gamedb::date_parts(d).1),
        date,
        year: row.get(5)?,
        round: row.get(6)?,
        white_elo: elo(row.get(7)?),
        black_elo: elo(row.get(8)?),
        outcome: GameResult::from_score(row.get(9)?),
        eco: row.get(10)?,
        opening: row.get(11)?,
        fen: row.get(12)?,
        plies: usize::try_from(row.get::<_, i64>(13)?).unwrap_or(0),
        moves: row.get(14)?,
        extra: row.get(15)?,
    })
}

pub(super) fn stored_game() -> String {
    format!(
        "SELECT {STORED_COLUMNS} FROM games g {JOINS}
         WHERE g.id = ?1 + 0 AND g.import_id <= ?2 + 0"
    )
}

pub(crate) fn stored(db: &Connection, id: u64) -> Result<Option<Stored>> {
    let visible = visible(db)?;
    db.prepare_cached(&stored_game())
        .and_then(|mut statement| {
            statement
                .query_row(rusqlite::params![id as i64, visible], stored_row)
                .optional()
        })
        .sql()
}

pub(crate) fn pgn(db: &Connection, id: u64) -> Result<String> {
    let Some(stored) = stored(db, id)? else {
        return Err(CoreError::new(
            kchess_contracts::said::THAT_GAME_IS_NOT_IN_THIS_DATABASE,
        ));
    };
    gamedb::pgn_of(&stored)
        .ok_or_else(|| CoreError::new(kchess_contracts::said::THIS_GAME_COULD_NOT_BE_READ))
}
