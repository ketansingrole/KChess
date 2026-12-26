use rusqlite::Connection;
use sha2::{Digest as _, Sha256};

use super::sql::Sql as _;
use crate::host::Host;
use kchess_contracts::error::Result;
use kchess_domain::pgn::{Game, PgnNode, make_pgn, played_game_pgn};
use kchess_domain::result::GameResult;

const FINISHED: &str = "CASE WHEN json_valid(body) THEN json_extract(body, '$.finished') END";

const FORMAT: &str = "own-games 2";

pub(crate) fn watch(db: &Connection) -> Result<()> {
    let finished = |row: &str| FINISHED.replace("body", &format!("{row}.body"));
    let bump = "BEGIN UPDATE own_games_changes SET n = n + 1; END;";
    db.execute_batch(&format!(
        "CREATE TEMP TABLE IF NOT EXISTS own_games_changes (n INTEGER NOT NULL);
         DELETE FROM own_games_changes;
         INSERT INTO own_games_changes VALUES (0);
         CREATE TEMP TRIGGER IF NOT EXISTS own_games_added AFTER INSERT ON main.games {bump}
         CREATE TEMP TRIGGER IF NOT EXISTS own_games_changed AFTER UPDATE ON main.games {bump}
         CREATE TEMP TRIGGER IF NOT EXISTS own_games_removed AFTER DELETE ON main.games {bump}
         CREATE TEMP TRIGGER IF NOT EXISTS own_played_added AFTER INSERT ON main.archived_games
           WHEN {new} {bump}
         CREATE TEMP TRIGGER IF NOT EXISTS own_played_changed AFTER UPDATE ON main.archived_games
           WHEN {new} OR {old} {bump}
         CREATE TEMP TRIGGER IF NOT EXISTS own_played_removed AFTER DELETE ON main.archived_games
           WHEN {old} {bump}",
        new = finished("NEW"),
        old = finished("OLD"),
    ))
    .sql()
}

pub(crate) fn take_changes(db: &Connection) -> Result<bool> {
    let changed = db
        .execute("UPDATE own_games_changes SET n = 0 WHERE n != 0", [])
        .sql()?;
    Ok(changed > 0)
}

pub enum OwnGames {
    Empty,
    Unchanged,
    Changed { fingerprint: String, pgn: String },
}

pub fn your_names(db: &Connection) -> Result<Vec<String>> {
    let mut names = vec![kchess_domain::games::computer::PLAYER.to_string()];
    let mut statement = db.prepare("SELECT DISTINCT account FROM games").sql()?;
    let accounts = statement
        .query_map([], |row| row.get::<_, String>(0))
        .sql()?
        .collect::<rusqlite::Result<Vec<String>>>()
        .sql()?;
    for account in accounts {
        names.extend(kchess_domain::chesscom::username_of(&account).map(str::to_string));
        names.push(account);
    }
    Ok(names)
}

pub fn own_games(host: &dyn Host, db: &Connection, stored: Option<&str>) -> Result<OwnGames> {
    let (fingerprint, count) = fingerprint(db)?;
    if count == 0 {
        return Ok(OwnGames::Empty);
    }
    if stored == Some(fingerprint.as_str()) {
        return Ok(OwnGames::Unchanged);
    }
    let mut pgn = String::new();
    let mut add = |text: &str| {
        let text = text.trim();
        if !text.is_empty() {
            pgn.push_str(text);
            pgn.push_str("\n\n");
        }
    };
    let mut statement = db
        .prepare(
            "SELECT account, color, opponent, winner, status, createdAt, playerRating,
               opponentRating, moves, pgn
             FROM games ORDER BY createdAt, account, id",
        )
        .sql()?;
    let mut rows = statement.query([]).sql()?;
    while let Some(row) = rows.next().sql()? {
        let text: Option<String> = row.get(9).sql()?;
        match text.filter(|text| !text.trim().is_empty()) {
            Some(text) => add(&text),
            None => add(&pgn_from_columns(row)?),
        }
    }
    let played_newest_first = super::library_import::read_games(host, db)?;
    for game in played_newest_first
        .iter()
        .rev()
        .filter(|game| game.finished && !game.moves.is_empty())
    {
        if let Some(text) = played_game_pgn(game) {
            add(&text);
        }
    }
    if pgn.is_empty() {
        return Ok(OwnGames::Empty);
    }
    Ok(OwnGames::Changed { fingerprint, pgn })
}

fn fingerprint(db: &Connection) -> Result<(String, u64)> {
    let mut hasher = Sha256::new();
    hasher.update(FORMAT.as_bytes());
    let mut count = 0u64;
    let mut statement = db
        .prepare(
            "SELECT account, id, lastMoveAt, status, length(pgn), length(moves)
             FROM games ORDER BY account, id",
        )
        .sql()?;
    let mut rows = statement.query([]).sql()?;
    while let Some(row) = rows.next().sql()? {
        let line = format!(
            "g\u{1f}{:?}\u{1f}{:?}\u{1f}{:?}\u{1f}{:?}\u{1f}{:?}\u{1f}{:?}\u{1e}",
            row.get::<_, Option<String>>(0).sql()?,
            row.get::<_, Option<String>>(1).sql()?,
            row.get::<_, Option<i64>>(2).sql()?,
            row.get::<_, Option<String>>(3).sql()?,
            row.get::<_, Option<i64>>(4).sql()?,
            row.get::<_, Option<i64>>(5).sql()?,
        );
        hasher.update(line.as_bytes());
        count += 1;
    }
    let mut statement = db
        .prepare(&format!(
            "SELECT id, seq FROM archived_games WHERE {FINISHED} ORDER BY id"
        ))
        .sql()?;
    let mut rows = statement.query([]).sql()?;
    while let Some(row) = rows.next().sql()? {
        let line = format!(
            "p\u{1f}{}\u{1f}{}\u{1e}",
            row.get::<_, String>(0).sql()?,
            row.get::<_, i64>(1).sql()?,
        );
        hasher.update(line.as_bytes());
        count += 1;
    }
    Ok((kchess_delta::hex(&hasher.finalize()), count))
}

fn pgn_from_columns(row: &rusqlite::Row<'_>) -> Result<String> {
    let account: String = row.get(0).sql()?;
    let color: Option<String> = row.get(1).sql()?;
    let opponent: Option<String> = row.get(2).sql()?;
    let winner: Option<String> = row.get(3).sql()?;
    let status: Option<String> = row.get(4).sql()?;
    let created_at: Option<i64> = row.get(5).sql()?;
    let player_rating: Option<i64> = row.get(6).sql()?;
    let opponent_rating: Option<i64> = row.get(7).sql()?;
    let moves: Option<String> = row.get(8).sql()?;
    let Some(moves) = moves.filter(|moves| !moves.trim().is_empty()) else {
        return Ok(String::new());
    };
    let white_player = color.as_deref() != Some("black");
    let opponent = opponent.unwrap_or_default();
    let (white, black) = if white_player {
        (account.as_str(), opponent.as_str())
    } else {
        (opponent.as_str(), account.as_str())
    };
    let (white_elo, black_elo) = if white_player {
        (player_rating, opponent_rating)
    } else {
        (opponent_rating, player_rating)
    };
    let result = match (winner.as_deref(), status.as_deref()) {
        (Some("white"), _) => GameResult::WhiteWins,
        (Some("black"), _) => GameResult::BlackWins,
        (None, Some("draw" | "stalemate")) => GameResult::Draw,
        _ => GameResult::Unknown,
    };
    let mut game = Game::empty();
    game.put_header("White", white.to_string());
    game.put_header("Black", black.to_string());
    game.put_header("Result", result.as_str().to_string());
    if let Some(date) = created_at
        .map(|millis| kchess_domain::pgn::utc_date(millis as f64))
        .filter(|date| date != kchess_domain::pgn::UNKNOWN_DATE)
    {
        game.put_header("Date", date);
    }
    for (name, elo) in [("WhiteElo", white_elo), ("BlackElo", black_elo)] {
        if let Some(elo) = elo {
            game.put_header(name, elo.to_string());
        }
    }
    let mut parent = 0;
    for san in moves.split_whitespace() {
        parent = game.add_move(parent, PgnNode::with(san, None, None, None));
    }
    Ok(make_pgn(&game))
}
