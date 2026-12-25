use kchess_contracts::types::{
    BroadcastAlert, ClearedMisses, Drill, InsightsQueryFields, JoinedTournament, Judgment, Keyed,
    MissedTactic, MistakeGame, MistakesAdded, Named, PlayedGame, RepertoireMisses,
    RepertoireSchedule, SessionDocument, SessionKind, StoredReview, StudyCommandFields,
    StudyCommandResult, TournamentSystem,
};
use kchess_domain::color::Color;
use rusqlite::{Connection, OptionalExtension, params};
use serde_json::{Value, json};

use super::decode::Loose;
use super::sql::Sql as _;
use crate::host::{Host, Level};
use kchess_contracts::error::{CoreError, ErrorKind, Result};
use kchess_domain::js::utf16_len;
use kchess_domain::library::{MAX_ARCHIVED_GAMES, MAX_MISTAKES};
use kchess_domain::misc::MAX_DOCUMENT;
use kchess_domain::training::repetition;
use kchess_domain::variant::Variant;

pub(crate) const STUDY_LIBRARY_MAX_TEXT: usize = 1_800_000;

pub(crate) const STUDIES: &str = "studies";
pub(crate) const MISTAKES: &str = "mistakes";
pub(crate) const JOINED: &str = "tournaments:joined";
pub(crate) const MISSES: &str = "repertoire:misses";
pub(crate) const BROADCAST_ALERTS: &str = "broadcasts:alerts";
pub(crate) const SCHEDULE: &str = "repertoire:schedule";

const GAMES_FULL: kchess_contracts::said::Said =
    kchess_contracts::said::THIS_GAME_WAS_NOT_SAVED_YOUR_GAMES_HAS_NO_ROOM;

pub fn session(
    host: &dyn Host,
    db: &Connection,
    kind: SessionKind,
) -> Result<Option<SessionDocument>> {
    read_session(host, db, kind)
}

pub fn run_study_command(
    db: &Connection,
    mut command: StudyCommandFields,
    now: f64,
    incremental: bool,
    based_on: Option<&str>,
) -> Result<StudyCommandResult> {
    if let Some(based_on) = based_on {
        let stored = check_based_on(db, &command, based_on)?;
        if let (Some(stored), StudyCommandFields::Save { name, .. }) = (stored, &mut command) {
            *name = stored;
        }
    }
    study_command(db, &command, now, incremental)
}

pub fn remove_archived_game(db: &Connection, id: &str) -> Result<()> {
    db.execute("DELETE FROM archived_games WHERE id = ?1", params![id])
        .sql()?;
    Ok(())
}

pub(crate) const STALE_SESSION: kchess_contracts::said::Said =
    kchess_contracts::said::THIS_GAME_WAS_CONTINUED_ELSEWHERE_OPEN_IT;

pub fn save_session_over(
    host: &dyn Host,
    db: &Connection,
    kind: SessionKind,
    session: &SessionDocument,
    based_on: Option<Option<SessionDocument>>,
) -> Result<()> {
    if let Some(base) = based_on {
        let stored = read_document(host, db, &session_key(kind))?;
        let base_as_stored = base.as_ref().map(stored_form).transpose()?;
        if stored != base_as_stored {
            let expected = base.and_then(|base| base.checked(kind).ok());
            let stored = stored.and_then(|stored| SessionDocument::from_stored(kind, &stored));
            let repeated = stored.as_ref() == Some(session);
            if stored != expected && !repeated {
                return Err(CoreError::new(STALE_SESSION).with_kind(ErrorKind::Conflict));
            }
        }
    }
    save_session(db, kind, session)
}

fn stored_form(session: &SessionDocument) -> Result<Value> {
    session.stored().map_err(|cause| {
        CoreError::caused_by(kchess_contracts::said::COULD_NOT_SAVE_THE_SESSION, cause)
    })
}

pub(crate) fn session_key(kind: SessionKind) -> String {
    format!("session:{}", kind.as_str())
}

pub(crate) fn save_session(
    db: &Connection,
    kind: SessionKind,
    session: &SessionDocument,
) -> Result<()> {
    write_document(
        db,
        &session_key(kind),
        &stored_form(session)?,
        &kchess_contracts::said::THIS_SESSION_IS_TOO_LARGE_TO_SAVE,
    )
    .map(|_| ())
}

fn whole(n: f64) -> serde_json::Number {
    if n.fract() == 0.0 && n.abs() < 9.0e15 {
        (n as i64).into()
    } else {
        serde_json::Number::from_f64(n).unwrap_or_else(|| 0.into())
    }
}

pub(crate) fn keep_last<T>(mut items: Vec<T>, n: usize) -> Vec<T> {
    if items.len() > n {
        items.drain(..items.len() - n);
    }
    items
}

pub(crate) use super::documents::{assert_replaceable, read_document, write_document};
pub(crate) use super::json_codec::js_json;
pub use super::library_import::{cached_library, library, with_library};
pub(crate) use super::library_import::{
    read_joined, read_misses, read_mistakes, read_schedule_lines, read_session,
};
pub(crate) use super::studies::{check_based_on, study_command};

fn one_document_archive_overhead() -> i64 {
    utf16_len(&js_json(&json!({ "version": 1, "games": [] }))) as i64
}

const ARCHIVE_SIZE: &str = "SELECT COUNT(*) AS count, COALESCE(SUM(length(body)), 0) AS bytes
     FROM archived_games INDEXED BY idx_archived_games_size WHERE id != ?1";

pub fn write_game(db: &Connection, game: &PlayedGame) -> Result<()> {
    let id = game.id.as_str();
    let body = js_json(&serde_json::to_value(game).map_err(|cause| {
        CoreError::caused_by(kchess_contracts::said::COULD_NOT_SAVE_THE_GAME, cause)
    })?);
    let (count, bytes): (i64, i64) = db
        .query_row(ARCHIVE_SIZE, params![id], |row| {
            Ok((row.get(0)?, row.get(1)?))
        })
        .sql()?;
    let size = one_document_archive_overhead() + bytes + count + utf16_len(&body) as i64;
    if count + 1 > MAX_ARCHIVED_GAMES as i64 || size > MAX_DOCUMENT as i64 {
        return Err(CoreError::new(GAMES_FULL));
    }
    db.execute(
        "INSERT INTO archived_games (id, body, seq)
         VALUES (?1, ?2, (SELECT COALESCE(MAX(seq), 0) + 1 FROM archived_games))
         ON CONFLICT(id) DO UPDATE SET body = excluded.body, seq = excluded.seq",
        params![id, body],
    )
    .sql()?;
    Ok(())
}

fn mistakes_readable(raw: &Value) -> bool {
    super::documents::version(raw) == Some(1.0) && super::documents::item_count(raw).is_some()
}

fn write_mistakes(db: &Connection, items: Vec<Drill>) -> Result<()> {
    assert_replaceable(db, MISTAKES, Some(1), mistakes_readable)?;
    write_document(
        db,
        MISTAKES,
        &json!({ "version": 1, "items": items }),
        &kchess_contracts::said::TOO_MANY_MISTAKES_ARE_SAVED_TO_KEEP,
    )
    .map(|_| ())
}

pub fn add_mistakes(
    host: &dyn Host,
    db: &Connection,
    review_key: &str,
    color: Option<Color>,
    now: f64,
) -> Result<MistakesAdded> {
    let mut items = read_mistakes(db)?;
    let review = match super::reviews::read_review(host, db, review_key)? {
        Some(review) if review.complete => review,
        _ => return Ok(MistakesAdded { added: 0, items }),
    };
    let found = drills_from(&review, &mut items, color, None, usize::MAX, now)?;
    let items = keep_last(items, MAX_MISTAKES);
    if found.changed() {
        write_mistakes(db, items.clone())?;
    }
    Ok(MistakesAdded {
        added: found.added,
        items,
    })
}

pub(crate) const TACTIC_DRILLS: usize = 30;

pub fn practise_tactic(
    host: &dyn Host,
    db: &Connection,
    query: &InsightsQueryFields,
    tactic: MissedTactic,
    now: f64,
) -> Result<MistakesAdded> {
    let mut items = read_mistakes(db)?;
    let mut found = Found::default();
    for (data, color, _) in super::insights::reviewed_games(db, query, now)? {
        let room = TACTIC_DRILLS - found.added as usize;
        if room == 0 {
            break;
        }
        let review = match serde_json::from_str::<StoredReview>(&data) {
            Ok(review) => review,
            Err(cause) => {
                host.log(
                    Level::Debug,
                    "library",
                    &format!("Review left out of tactic drills: {cause}"),
                );
                continue;
            }
        };
        let color = kchess_domain::color::from_name(&color);
        match drills_from(&review, &mut items, color, Some(tactic), room, now) {
            Ok(more) => found += more,
            Err(cause) => host.log(
                Level::Debug,
                "library",
                &format!("Review left out of tactic drills: {}", cause.message),
            ),
        }
    }
    let items = keep_last(items, MAX_MISTAKES);
    if found.changed() {
        write_mistakes(db, items.clone())?;
    }
    Ok(MistakesAdded {
        added: found.added,
        items,
    })
}

#[derive(Default)]
struct Found {
    added: u32,
    tactics_learned: u32,
}

impl Found {
    fn changed(&self) -> bool {
        self.added + self.tactics_learned > 0
    }
}

impl std::ops::AddAssign for Found {
    fn add_assign(&mut self, other: Found) {
        self.added += other.added;
        self.tactics_learned += other.tactics_learned;
    }
}

fn drills_from(
    review: &StoredReview,
    items: &mut Vec<Drill>,
    color: Option<Color>,
    tactic: Option<MissedTactic>,
    room: usize,
    now: f64,
) -> Result<Found> {
    let variant = review.variant.as_ref().and_then(Named::known);
    let replay = |fen: &str, moves: &[String]| match variant {
        Some(variant) => kchess_domain::replay::replay_positions_in(variant, fen, moves),
        None => kchess_domain::replay::replay_positions(fen, moves),
    };
    let positions = replay(&review.fen, &review.moves);
    let analysis = super::reviews::analyse_stored(review)?;
    let mut found = Found::default();
    for (index, verdict) in analysis.moves.iter().enumerate() {
        if found.added as usize >= room {
            break;
        }
        let Some(judgment) = verdict.judgment else {
            continue;
        };
        if color.is_some_and(|wanted| verdict.color != wanted) {
            continue;
        }
        if !kchess_domain::tactics::has_answer(review, index) {
            continue;
        }
        let evaluation = review.evals.get(index).and_then(Option::as_ref);
        let best = evaluation.and_then(|e| e.best.as_deref());
        let position = positions.get(index).map(|p| p.fen.clone());
        let (Some(best), Some(evaluation), Some(position)) = (best, evaluation, position) else {
            continue;
        };
        let named = matches!(judgment, Judgment::Mistake | Judgment::Blunder)
            .then(|| kchess_domain::tactics::missed_at(review, index, position.clone()))
            .flatten();
        if tactic.is_some() && named != tactic {
            continue;
        }
        let id = format!("{}:{index}", review.key);
        if let Some(item) = items.iter_mut().find(|item| item.id == id) {
            if item.tactic.is_none() && named.is_some() {
                item.tactic = named;
                found.tactics_learned += 1;
            }
            continue;
        }
        let mut solution: Vec<String> = match &evaluation.pv {
            Some(pv) if pv.first().map(String::as_str) == Some(best) => {
                pv.iter().take(7).cloned().collect()
            }
            _ => vec![best.to_string()],
        };
        let playable = replay(&position, &solution).len();
        solution.truncate(playable.saturating_sub(1));
        if solution.len().is_multiple_of(2) {
            solution.pop();
        }
        if solution.is_empty() {
            continue;
        }
        items.push(Drill {
            id,
            fen: position,
            solution,
            judgment: judgment.into(),
            due_at: whole(now),
            streak: 0.into(),
            attempts: 0.into(),
            variant,
            tactic: named,
        });
        found.added += 1;
    }
    Ok(found)
}

fn game_review_key(game: &PlayedGame) -> Option<String> {
    line_review_key(game.setup.variant, &game.setup.fen, &game.moves)
}

fn line_review_key(variant: Variant, fen: &str, moves: &[String]) -> Option<String> {
    let start = kchess_domain::replay::fen_after_in(variant, fen, moves, 0)?;
    let positions = kchess_domain::replay::replay_positions_count_in(variant, fen, moves);
    if positions < 2 {
        return None;
    }
    Some(kchess_domain::records::review::review_key(
        &start,
        &moves[..positions - 1],
        Some(variant),
    ))
}

const REVIEW_SYNCED_GAME: &str = "SELECT g.id, g.account, g.color, g.opponent, g.createdAt
     FROM game_reviews gr JOIN games g ON g.id = gr.gameId
     WHERE gr.reviewKey = ?1 ORDER BY g.createdAt DESC LIMIT 1";

fn played_games<'a>(
    host: &dyn Host,
    db: &Connection,
    played: &'a mut Option<std::collections::HashMap<String, PlayedGame>>,
) -> Result<&'a std::collections::HashMap<String, PlayedGame>> {
    if played.is_none() {
        let mut games = std::collections::HashMap::new();
        for game in super::library_import::read_games(host, db)? {
            if let Some(key) = game_review_key(&game) {
                games.entry(key).or_insert(game);
            }
        }
        *played = Some(games);
    }
    Ok(played.get_or_insert_default())
}

pub fn mistake_games(host: &dyn Host, db: &Connection) -> Result<Vec<MistakeGame>> {
    let mut keys: Vec<String> = Vec::new();
    let mut seen = std::collections::HashSet::new();
    for item in read_mistakes(db)? {
        let Some((key, _)) = item.id.rsplit_once(':') else {
            continue;
        };
        if seen.insert(key.to_string()) {
            keys.push(key.to_string());
        }
    }
    if keys.is_empty() {
        return Ok(Vec::new());
    }
    let mut played: Option<std::collections::HashMap<String, PlayedGame>> = None;
    let mut lichess = db.prepare(REVIEW_SYNCED_GAME).sql()?;
    let mut games = Vec::new();
    for key in keys {
        let Some(review) = super::reviews::read_review_line(host, db, &key)? else {
            continue;
        };
        let mut entry = MistakeGame {
            fen: review.fen,
            moves: review.moves,
            key,
            white: None,
            black: None,
            player: None,
            game_id: None,
            account: None,
            played_at: 0.0,
        };
        #[allow(clippy::cast_precision_loss)]
        let mut at = review.updated_at as f64;
        let synced = lichess
            .query_row(params![entry.key], |row| {
                Ok((
                    row.get::<_, String>(0)?,
                    row.get::<_, String>(1)?,
                    row.get::<_, String>(2)?,
                    row.get::<_, String>(3)?,
                    row.get::<_, i64>(4)?,
                ))
            })
            .optional()
            .sql()?;
        if let Some((id, account, color, opponent, created)) = synced {
            let player = kchess_domain::color::from_name(&color).unwrap_or(Color::Black);
            let (white, black) = if player == Color::White {
                (&account, &opponent)
            } else {
                (&opponent, &account)
            };
            entry.white = Some(white.clone());
            entry.black = Some(black.clone());
            entry.player = Some(player);
            entry.game_id = Some(id);
            entry.account = Some(account);
            #[allow(clippy::cast_precision_loss)]
            {
                at = created as f64;
            }
        } else if let Some(game) = played_games(host, db, &mut played)?.get(&entry.key) {
            let (white, black) = (game.white.as_str(), game.black.as_str());
            entry.white = Some(white.to_string());
            entry.black = Some(black.to_string());
            entry.player = game.player_side();
            at = game.started_at;
        }
        entry.played_at = at;
        games.push(entry);
    }
    games.sort_by(|a, b| b.played_at.total_cmp(&a.played_at));
    Ok(games)
}

pub fn answer_mistake(db: &Connection, id: &str, solved: bool, now: f64) -> Result<Vec<Drill>> {
    let mut items = read_mistakes(db)?;
    let Some(item) = items.iter_mut().find(|entry| entry.id == id) else {
        return Ok(items);
    };
    let attempts = item.attempts() + 1.0;
    let streak = if solved { item.streak() + 1.0 } else { 0.0 };
    let wait = if solved {
        2f64.powf(streak - 1.0).min(30.0) * 86_400_000.0
    } else {
        10.0 * 60_000.0
    };
    item.attempts = whole(attempts);
    item.streak = whole(streak);
    item.due_at = whole(now + wait);
    write_mistakes(db, items.clone())?;
    Ok(items)
}

fn write_joined(db: &Connection, entries: Vec<JoinedTournament>) -> Result<()> {
    assert_replaceable(db, JOINED, None, Value::is_array)?;
    write_document(
        db,
        JOINED,
        &json!(entries),
        &kchess_contracts::said::TOO_MANY_JOINED_TOURNAMENTS,
    )
    .map(|_| ())
}

pub fn joined_tournaments(
    host: &dyn Host,
    db: &Connection,
    now: f64,
) -> Result<Vec<JoinedTournament>> {
    let mut entries = read_joined(host, db)?;
    entries.retain(|entry| entry.until > now);
    Ok(entries)
}

pub fn remember_tournament(
    host: &dyn Host,
    db: &Connection,
    entry: &JoinedTournament,
    now: f64,
) -> Result<()> {
    let mut entries = read_joined(host, db)?;
    entries.retain(|e| {
        e.until > now
            && !(e.system == entry.system && e.id == entry.id && e.joined_by(&entry.account))
    });
    entries.push(entry.clone());
    write_joined(db, entries)
}

pub fn forget_tournament(
    host: &dyn Host,
    db: &Connection,
    system: TournamentSystem,
    id: &str,
    account: Option<&str>,
) -> Result<()> {
    let mut kept = read_joined(host, db)?;
    kept.retain(|e| {
        !(e.system == system && e.id == id && account.is_none_or(|name| e.joined_by(name)))
    });
    write_joined(db, kept)
}

pub fn forget_tournaments_of(host: &dyn Host, db: &Connection, accounts: &[String]) -> Result<()> {
    let entries = read_joined(host, db)?;
    let total = entries.len();
    let kept: Vec<JoinedTournament> = entries
        .into_iter()
        .filter(|e| !accounts.iter().any(|name| e.joined_by(name)))
        .collect();
    if kept.len() != total {
        let removed = total - kept.len();
        write_joined(db, kept)?;
        host.log(
            Level::Debug,
            "library",
            &format!("Forgot joined tournaments of signed-out accounts: count={removed}"),
        );
    }
    Ok(())
}

pub const MAX_BROADCAST_ALERTS: usize = 100;

pub fn broadcast_alerts(host: &dyn Host, db: &Connection) -> Result<Vec<BroadcastAlert>> {
    let entries: Vec<Loose<BroadcastAlert>> = read_document(host, db, BROADCAST_ALERTS)?
        .and_then(|raw| serde_json::from_value(raw).ok())
        .unwrap_or_default();
    Ok(entries
        .into_iter()
        .filter_map(|entry| entry.0)
        .filter(BroadcastAlert::readable)
        .take(MAX_BROADCAST_ALERTS)
        .collect())
}

pub fn write_broadcast_alerts(db: &Connection, alerts: &[BroadcastAlert]) -> Result<()> {
    assert_replaceable(db, BROADCAST_ALERTS, None, Value::is_array)?;
    write_document(
        db,
        BROADCAST_ALERTS,
        &json!(alerts),
        &kchess_contracts::said::TOO_MANY_BROADCAST_ALERTS,
    )
    .map(|_| ())
}

pub fn change_broadcast_alerts(
    host: &dyn Host,
    db: &Connection,
    change: impl FnOnce(&mut Vec<BroadcastAlert>) -> Result<()>,
) -> Result<Vec<BroadcastAlert>> {
    let mut alerts = broadcast_alerts(host, db)?;
    change(&mut alerts)?;
    write_broadcast_alerts(db, &alerts)?;
    Ok(alerts)
}

fn write_misses(db: &Connection, misses: &RepertoireMisses) -> Result<()> {
    assert_replaceable(db, MISSES, None, Value::is_object)?;
    let document = serde_json::to_value(misses).map_err(|cause| {
        CoreError::caused_by(
            kchess_contracts::said::COULD_NOT_SAVE_THE_REPERTOIRE_NOTES,
            cause,
        )
    })?;
    write_document(
        db,
        MISSES,
        &document,
        &kchess_contracts::said::TOO_MANY_REPERTOIRE_NOTES_ARE_SAVED,
    )
    .map(|_| ())
}

fn add_count(now: Option<&serde_json::Number>, count: f64) -> serde_json::Number {
    whole(now.and_then(serde_json::Number::as_f64).unwrap_or(0.0) + count)
}

pub fn record_repertoire_miss(
    host: &dyn Host,
    db: &Connection,
    key: &str,
    fen: &str,
) -> Result<RepertoireMisses> {
    let mut misses = read_misses(host, db)?;
    let table = misses.entry(key);
    table.insert(fen.to_string(), add_count(table.get(fen), 1.0));
    write_misses(db, &misses)?;
    Ok(misses)
}

pub fn clear_repertoire_misses(
    host: &dyn Host,
    db: &Connection,
    key: &str,
) -> Result<ClearedMisses> {
    let mut misses = read_misses(host, db)?;
    let mut removed = Keyed::default();
    misses.0.retain_mut(|(table, counts)| {
        if table == key {
            removed.0.append(&mut counts.0);
            false
        } else {
            true
        }
    });
    write_misses(db, &misses)?;
    Ok(ClearedMisses { misses, removed })
}

pub fn restore_repertoire_misses(
    host: &dyn Host,
    db: &Connection,
    key: &str,
    restored: &Keyed<f64>,
) -> Result<RepertoireMisses> {
    let mut misses = read_misses(host, db)?;
    let table = misses.entry(key);
    for (fen, count) in restored.iter() {
        table.insert(fen.to_string(), add_count(table.get(fen), *count));
    }
    write_misses(db, &misses)?;
    Ok(misses)
}

pub fn review_repertoire_line(
    host: &dyn Host,
    db: &Connection,
    key: &str,
    line: &str,
    correct: bool,
    now: f64,
) -> Result<RepertoireSchedule> {
    let mut lines = read_schedule_lines(host, db)?;
    repetition::record(&mut lines, key, line, correct, now)
        .map_err(|refused| CoreError::new(kchess_domain::said::Said::from(refused)))?;
    assert_replaceable(db, SCHEDULE, Some(repetition::SCHEDULE_VERSION), |_| true)?;
    write_document(
        db,
        SCHEDULE,
        &repetition::encode_schedule(&lines),
        &kchess_contracts::said::TOO_MANY_REPERTOIRE_LINES_ARE_SCHEDULED,
    )?;
    Ok(lines)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::documents::{DAMAGED_STUDIES, read_document_text};
    use crate::store::library_import;
    use crate::store::library_import::read_studies;

    use crate::test_host::QUIET;

    #[test]
    fn a_game_past_a_full_your_games_is_refused_with_how_to_make_room() {
        let db = Connection::open_in_memory().expect("database");
        crate::store::migrations::migrate(&db).expect("schema");
        let game = |n: usize| {
            kchess_domain::library::decode_archived_game(&json!({
                "id": format!("game-{n}"), "source": "computer", "startedAt": n,
                "updatedAt": n, "white": "You", "black": "Stockfish", "result": "*",
                "reason": "Unfinished", "timeControl": "-", "finished": false,
                "setup": { "variant": "standard",
                    "fen": "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1" },
                "moves": ["e2e4"],
            }))
            .expect("a played game")
        };
        for n in 0..MAX_ARCHIVED_GAMES {
            write_game(&db, &game(n)).expect("room for it");
        }
        let refused =
            write_game(&db, &game(MAX_ARCHIVED_GAMES)).expect_err("Your games has no room left");
        assert!(
            refused.message.contains("was not saved"),
            "{}",
            refused.message
        );
        assert!(
            refused.message.contains("delete them in Your games"),
            "{}",
            refused.message
        );
        write_game(&db, &game(0)).expect("replacing a kept game needs no room");
    }

    fn json_of<T: serde::Serialize>(value: T) -> Value {
        serde_json::to_value(value).expect("json")
    }

    fn typed(command: &Value) -> StudyCommandFields {
        serde_json::from_value::<kchess_contracts::types::StudyCommand>(command.clone())
            .expect("study command")
            .into_inner()
    }

    fn study_command(
        db: &Connection,
        command: &Value,
        now: f64,
        incremental: bool,
    ) -> Result<Value> {
        super::study_command(db, &typed(command), now, incremental).map(json_of)
    }

    fn check_based_on(db: &Connection, command: &Value, based_on: &str) -> Result<Option<String>> {
        super::check_based_on(db, &typed(command), based_on)
    }

    fn run_study_command(
        db: &Connection,
        command: Value,
        now: f64,
        incremental: bool,
        based_on: Option<&str>,
    ) -> Result<Value> {
        super::run_study_command(db, typed(&command), now, incremental, based_on).map(json_of)
    }

    fn snapshot_of(host: &dyn Host, db: &Connection, now: f64) -> Result<Value> {
        library_import::library(host, db, now).map(json_of)
    }

    fn add_mistakes(
        host: &dyn Host,
        db: &Connection,
        review_key: &str,
        color: Option<&str>,
        now: f64,
    ) -> Result<Value> {
        let color = color.map(|name| kchess_domain::color::from_name(name).expect("a side"));
        super::add_mistakes(host, db, review_key, color, now).map(json_of)
    }

    fn answer_mistake(db: &Connection, id: &str, solved: bool, now: f64) -> Result<Value> {
        super::answer_mistake(db, id, solved, now).map(json_of)
    }

    fn joined_tournaments(host: &dyn Host, db: &Connection, now: f64) -> Result<Value> {
        super::joined_tournaments(host, db, now).map(json_of)
    }

    fn record_repertoire_miss(
        host: &dyn Host,
        db: &Connection,
        key: &str,
        fen: &str,
    ) -> Result<Value> {
        super::record_repertoire_miss(host, db, key, fen).map(json_of)
    }

    fn review_repertoire_line(
        host: &dyn Host,
        db: &Connection,
        key: &str,
        line: &str,
        correct: bool,
        now: f64,
    ) -> Result<Value> {
        super::review_repertoire_line(host, db, key, line, correct, now).map(json_of)
    }

    fn key_of_every_position_described(fen: &str, moves: &[String]) -> Option<String> {
        let positions = kchess_domain::replay::replay_positions(fen, moves);
        let start = positions.first()?;
        (positions.len() > 1).then(|| {
            let played = &moves[..positions.len() - 1];
            kchess_domain::records::review::review_key(&start.fen, played, None)
        })
    }

    const UNPLAYABLE_EN_PASSANT: &str =
        "rnbqkbnr/pppp1ppp/8/4p3/4P3/8/PPPP1PPP/RNBQKBNR w KQkq e6 0 2";
    const EN_PASSANT_DROPPED: &str = "rnbqkbnr/pppp1ppp/8/4p3/4P3/8/PPPP1PPP/RNBQKBNR w KQkq - 0 2";

    #[test]
    fn a_line_keeps_the_review_key_of_its_described_positions() {
        let chess960 = "bqnbnrkr/pppppppp/8/8/8/8/PPPPPPPP/BQNBNRKR w HFhf - 0 1";
        let castling = "r3k2r/8/8/8/8/8/8/R3K2R w KQkq - 200 1";
        let crazyhouse = "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR[Qn] w KQkq - 0 1";
        let three_check = "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 3+3 0 1";
        let horde = "rnbqkbnr/pppppppp/8/1PP2PP1/PPPPPPPP/PPPPPPPP/PPPPPPPP/PPPPPPPP w kq - 0 1";
        let cases: [(&str, &[&str], bool); 14] = [
            (START, &["e2e4", "e7e5", "g1f3"], true),
            (START, &["e2e4"], true),
            (START, &[], false),
            (START, &["e2e4", "e7e5", "e1e3", "d2d4"], true),
            (START, &["e2e4", " e7e5"], true),
            (START, &["e2e5"], false),
            ("not a position", &["e2e4"], false),
            (UNPLAYABLE_EN_PASSANT, &["g1f3", "b8c6"], true),
            (chess960, &["c1b3", "c8b6", "g1f1"], true),
            (castling, &["e1h1", "e8c8"], true),
            (crazyhouse, &["e2e4", "N@e5"], true),
            (three_check, &["e2e4", "e7e5"], true),
            (horde, &["e4e5"], false),
            (START, &["f2f3", "e7e5", "g2g4", "d8h4"], true),
        ];
        for (fen, moves, keyed) in cases {
            let moves: Vec<String> = moves.iter().map(ToString::to_string).collect();
            let key = line_review_key(Variant::Standard, fen, &moves);
            assert_eq!(
                key,
                key_of_every_position_described(fen, &moves),
                "{fen} {moves:?}"
            );
            assert_eq!(key.is_some(), keyed, "{fen} {moves:?}");
        }
    }

    #[test]
    fn a_drill_names_the_players_of_a_game_from_a_start_stored_as_typed() {
        let db = study_db();
        let moves = ["d1h5", "b8c6", "f1c4", "g8f6", "h5f7"];
        let game = kchess_domain::library::decode_archived_game(&json!({
            "id": "game-1", "source": "computer", "startedAt": 5, "updatedAt": 6,
            "white": "You", "black": "Stockfish", "result": "1-0", "reason": "Checkmate",
            "timeControl": "-", "finished": true,
            "setup": { "variant": "standard", "fen": UNPLAYABLE_EN_PASSANT }, "moves": moves,
        }))
        .expect("a played game");
        write_game(&db, &game).expect("saved");
        let key = kchess_domain::records::review::review_key(EN_PASSANT_DROPPED, &moves, None);
        let mut evals = vec![json!({ "cp": 30, "depth": 20, "best": "a2a3" }); 3];
        evals
            .push(json!({ "cp": 30, "depth": 20, "best": "g7g6", "pv": ["g7g6", "h5f3", "g8f6"] }));
        evals.push(json!({ "mate": 1, "depth": 20, "best": "h5f7", "pv": ["h5f7"] }));
        evals.push(json!({ "mate": 0, "depth": 20 }));
        let review = json!({
            "key": key, "fen": EN_PASSANT_DROPPED, "moves": moves, "source": "local",
            "complete": true, "depth": 20, "updatedAt": 7, "evals": evals,
        });
        let review = serde_json::from_value(review).expect("a stored review");
        super::super::reviews::write_review(&QUIET, &db, review).expect("review");
        add_mistakes(&QUIET, &db, &key, None, 8.0).expect("drills");
        let games = mistake_games(&QUIET, &db).expect("games");
        assert_eq!(games.len(), 1);
        assert_eq!(games[0].white.as_deref(), Some("You"));
        assert_eq!(games[0].black.as_deref(), Some("Stockfish"));
        assert_eq!(games[0].played_at, 5.0);
    }

    #[test]
    fn tournament_memberships_belong_to_their_account() {
        let db = Connection::open_in_memory().expect("database");
        super::super::migrations::migrate(&db).expect("migrate");
        let now = 1_700_000_000_000.0;
        let remember = |account: &str| {
            let entry = json!({ "system": "arena", "id": "live", "account": account, "name": "Live", "until": now + 60_000.0 });
            remember_tournament(&QUIET, &db, &serde_json::from_value(entry).unwrap(), now).unwrap();
        };
        let forget = |account: Option<&str>| {
            forget_tournament(&QUIET, &db, TournamentSystem::Arena, "live", account).unwrap();
        };
        let accounts = || -> Vec<String> {
            joined_tournaments(&QUIET, &db, now)
                .unwrap()
                .as_array()
                .unwrap()
                .iter()
                .map(|item| item["account"].as_str().unwrap().to_string())
                .collect()
        };
        remember("Alice");
        remember("Bob");
        remember("bob");
        assert_eq!(accounts(), ["Alice", "bob"]);
        forget(Some("BOB"));
        assert_eq!(accounts(), ["Alice"]);
        forget(Some("Carol"));
        assert_eq!(accounts(), ["Alice"]);
        remember("Bob");
        forget(None);
        assert!(accounts().is_empty());
    }

    #[test]
    fn a_session_save_over_one_changed_since_is_refused() {
        use kchess_domain::games::local::LocalGame;
        let db = study_db();
        let session = |moves: &[&str]| {
            let mut game = LocalGame::resume(None, 0.).expect("a new game");
            for (at, uci) in moves.iter().enumerate() {
                game.play(uci, at as f64 + 1.);
            }
            SessionDocument::Local(game.session(9.))
        };
        let save = |session: SessionDocument, based_on: Option<Option<SessionDocument>>| {
            save_session_over(&QUIET, &db, SessionKind::Local, &session, based_on)
        };
        let stored = || read_session(&QUIET, &db, SessionKind::Local).expect("read");
        let first = session(&["e2e4"]);
        save(first.clone(), Some(None)).expect("over none");
        let stale = save(session(&["d2d4"]), Some(None)).expect_err("one was saved since");
        assert_eq!(stale.said, STALE_SESSION);
        assert_eq!(stale.kind, Some(ErrorKind::Conflict));
        assert_eq!(stored(), Some(first.clone()));

        let second = session(&["e2e4", "e7e5"]);
        save(second.clone(), Some(Some(first.clone()))).expect("over the first");
        save(session(&["c2c4"]), Some(Some(first.clone()))).expect_err("over the first again");
        assert_eq!(stored(), Some(second.clone()));
        save(second.clone(), Some(Some(first))).expect("the same save sent twice");
        assert_eq!(stored(), Some(second));

        let replaced = session(&["g1f3"]);
        save(replaced.clone(), None).expect("without a base, replaced");
        assert_eq!(stored(), Some(replaced));
    }

    #[test]
    fn a_save_over_a_session_an_earlier_release_stored_compares_it_as_read() {
        let db = study_db();
        let earlier = json!({
            "version": 1, "setup": { "variant": "standard", "fen": START }, "moves": ["e2e4"],
            "times": { "white": -5, "black": "x" }, "result": { "reason": "r".repeat(90) },
            "note": "kept by an earlier release",
        });
        write_document(
            &db,
            "session:local",
            &earlier,
            &kchess_contracts::said::Said::data(""),
        )
        .expect("an earlier session");
        let read = read_session(&QUIET, &db, SessionKind::Local).expect("read");
        let Some(SessionDocument::Local(local)) = read.clone() else {
            panic!("a local session");
        };
        assert_eq!(
            local.times.map(|times| (times.white, times.black)),
            Some((0.0, 0.0))
        );
        let continued = SessionDocument::Local(kchess_contracts::types::LocalSession {
            moves: vec!["e2e4".into(), "e7e5".into()],
            ..local.clone()
        });
        save_session_over(&QUIET, &db, SessionKind::Local, &continued, Some(read))
            .expect("over the session as read");
        let unnormalized = SessionDocument::Local(kchess_contracts::types::LocalSession {
            result: local
                .result
                .map(|end| kchess_domain::records::games::GameEnd {
                    reason: kchess_contracts::said::Said::data("r".repeat(90)),
                    ..end
                }),
            ..match &continued {
                SessionDocument::Local(local) => local.clone(),
                _ => unreachable!(),
            }
        });
        save_session_over(
            &QUIET,
            &db,
            SessionKind::Local,
            &continued,
            Some(Some(unnormalized)),
        )
        .expect("over the session as sent, which it keeps normalized");
    }

    fn study_db() -> Connection {
        let db = Connection::open_in_memory().expect("database");
        super::super::migrations::migrate(&db).expect("migrate");
        db
    }

    #[test]
    fn damaged_study_documents_are_preserved_and_cannot_be_overwritten() {
        for body in [
            "{broken",
            r#"{"version":2,"items":"nope"}"#,
            r#"{"version":99,"items":[]}"#,
            r#"{"version":2,"items":[{"id":"bad","name":"Bad","pgn":"1. e5 *","updatedAt":1}]}"#,
        ] {
            let db = study_db();
            db.execute("INSERT INTO documents VALUES ('studies', ?1, 1)", [body])
                .expect("seed");
            assert!(read_studies(&db).is_err());
            let session = json!({"version":1,"pgn":"1. d4 *","path":"","orientation":"white","study":"","chapter":""});
            write_document(
                &db,
                "session:analysis",
                &session,
                &kchess_contracts::said::Said::data(""),
            )
            .expect("save session");
            let snapshot = snapshot_of(&QUIET, &db, 1.0).expect("other documents remain readable");
            assert_eq!(snapshot["studyError"], json!(DAMAGED_STUDIES));
            assert_eq!(snapshot["sessions"]["analysis"]["pgn"], json!("1. d4 *"));
            assert!(
                study_command(
                    &db,
                    &json!({ "op":"save", "name":"New", "pgn":"1. e4 *" }),
                    1.0,
                    true
                )
                .is_err()
            );
            assert_eq!(
                read_document_text(&db, STUDIES).expect("read").as_deref(),
                Some(body)
            );
            let count: i64 = db
                .query_row("SELECT COUNT(*) FROM studies", [], |row| row.get(0))
                .expect("count");
            assert_eq!(count, 0);
        }
    }

    #[test]
    fn study_migration_preserves_chapters_and_rolls_back_failed_inserts() {
        let db = study_db();
        let body = js_json(
            &json!({"version":2,"items":[{"id":"s","name":"Study","pgn":"1. e4 *","updatedAt":1,
            "chapters":[{"id":"c","name":"Chapter","pgn":"1. e4 {Keep} e5 (1... c5 $1) *"}]}]}),
        );
        db.execute("INSERT INTO documents VALUES ('studies', ?1, 1)", [&body])
            .expect("seed");
        db.execute_batch("CREATE TRIGGER refuse_study BEFORE INSERT ON studies BEGIN SELECT RAISE(ABORT, 'disk failure'); END;").expect("trigger");
        assert!(read_studies(&db).is_err());
        assert_eq!(read_document_text(&db, STUDIES).expect("read"), Some(body));
        db.execute_batch("DROP TRIGGER refuse_study").expect("drop");
        let studies = read_studies(&db).expect("migrate");
        assert!(studies[0].chapters[0].pgn.contains("c5 $1"));
        assert_eq!(read_studies(&db).expect("repeat"), studies);
    }

    #[test]
    fn a_save_based_on_an_older_chapter_is_refused() {
        let db = study_db();
        let save = |pgn: &str| json!({"op":"save", "id":"a", "name":"A", "pgn":pgn});
        study_command(&db, &save("1. e4 *"), 1.0, true).expect("create");
        let removed = check_based_on(
            &db,
            &json!({"op":"save", "id":"removed", "name":"N", "pgn":"1. e4 *"}),
            "1. e4 *",
        )
        .expect_err("removed");
        assert_eq!(removed.said, super::super::studies::STALE_STUDY);
        assert_eq!(
            removed.kind,
            Some(kchess_contracts::error::ErrorKind::Conflict)
        );
        check_based_on(&db, &save("1. d4 *"), "1. e4 *").expect("based on the current chapter");
        study_command(&db, &save("1. d4 *"), 1.0, true).expect("first window saves");
        check_based_on(&db, &save("1. d4 *"), "1. e4 *").expect("the same save sent twice");
        let stale = check_based_on(&db, &save("1. e4 e5 *"), "1. e4 *").expect_err("second window");
        assert_eq!(stale.said, super::super::studies::STALE_STUDY);
        assert_eq!(
            stale.kind,
            Some(kchess_contracts::error::ErrorKind::Conflict)
        );
        check_based_on(&db, &save("1. c4 *"), "1. d4 *").expect("after reloading");
        study_command(
            &db,
            &json!({"op":"rename", "id":"a", "name":"B"}),
            2.0,
            true,
        )
        .expect("rename");
        check_based_on(&db, &save("1. c4 *"), "1. d4 *").expect("a rename changes no moves");
    }

    #[test]
    fn a_restore_is_checked_against_what_the_window_showed() {
        let db = study_db();
        let created = study_command(
            &db,
            &json!({"op":"saveChapters", "id":"a", "name":"A", "chapters":[
                {"name":"One", "pgn":"1. e4 *"}, {"name":"Two", "pgn":"1. d4 *"}]}),
            1.0,
            true,
        )
        .expect("create");
        let two = created["studies"][0]["chapters"][1].clone();
        study_command(
            &db,
            &json!({"op":"removeChapter", "id":"a", "chapterId":two["id"]}),
            2.0,
            true,
        )
        .expect("remove the chapter");
        let restore_chapter = json!({"op":"restoreChapter", "id":"a", "chapter":two, "index":1});
        assert_eq!(
            check_based_on(&db, &restore_chapter, "1. e4 *").expect("based on the first chapter"),
            Some("A".to_string())
        );
        assert_eq!(
            check_based_on(&db, &restore_chapter, "1. d4 *")
                .expect_err("not what the window showed")
                .said,
            super::super::studies::STALE_STUDY
        );

        let removed =
            study_command(&db, &json!({"op":"remove", "id":"a"}), 3.0, true).expect("remove");
        let restore = json!({"op":"restore", "study":removed["removed"]});
        assert_eq!(
            check_based_on(&db, &restore, "1. c4 *").expect("a restored study"),
            None
        );
    }

    #[test]
    fn a_based_on_chapter_save_keeps_another_windows_rename_and_removal() {
        let db = rusqlite::Connection::open_in_memory().unwrap();
        crate::store::migrations::migrate(&db).unwrap();
        let call = |command: Value, now: f64, based_on: Option<&str>| {
            run_study_command(&db, command, now, true, based_on)
        };
        let created = call(
            json!({"op":"save", "name":"Original", "pgn":"1. e4 *"}),
            1.0,
            None,
        )
        .unwrap();
        let id = created["id"].as_str().unwrap().to_string();
        let chapter = created["studies"][0]["chapters"][0]["id"]
            .as_str()
            .unwrap()
            .to_string();
        call(
            json!({"op":"rename", "id":id, "name":"Remote rename"}),
            2.0,
            None,
        )
        .unwrap();
        let save = |pgn: &str, based_on: &str| {
            call(
                json!({"op":"save", "name":"Original", "pgn":pgn, "id":id, "chapterId":chapter}),
                3.0,
                Some(based_on),
            )
        };
        save("1. e4 e5 *", "1. e4 *").expect("autosave");
        let studies = read_studies(&db).unwrap();
        assert_eq!(studies[0].name, "Remote rename");
        assert_eq!(studies[0].chapters[0].pgn, "1. e4 e5 *");
        call(json!({"op":"remove", "id":id}), 4.0, None).unwrap();
        let removed = save("1. e4 e5 2. Nf3 *", "1. e4 e5 *").expect_err("removed");
        assert_eq!(removed.said, super::super::studies::STALE_STUDY);
        assert!(read_studies(&db).unwrap().is_empty());
    }

    #[test]
    fn incremental_study_edits_write_and_return_only_the_changed_document() {
        let db = study_db();
        for id in ["a", "b", "c"] {
            study_command(
                &db,
                &json!({"op":"save", "id":id, "name":id, "pgn":"1. e4 *"}),
                1.0,
                true,
            )
            .expect("save");
        }
        db.execute_batch("CREATE TRIGGER unchanged_body BEFORE UPDATE OF body ON studies WHEN OLD.id != 'a' BEGIN SELECT RAISE(ABORT, 'unrelated study rewritten'); END;").expect("trigger");
        let result = study_command(
            &db,
            &json!({"op":"save", "id":"a", "name":"A", "pgn":"1. d4 {Notes} d5 (1... Nf6 $1) *"}),
            2.0,
            true,
        )
        .expect("edit");
        assert_eq!(result["order"], json!(["a", "c", "b"]));
        assert_eq!(result["studies"].as_array().expect("studies").len(), 1);
        assert_eq!(result["studies"][0]["id"], json!("a"));
        assert_eq!(read_studies(&db).expect("snapshot").len(), 3);
        let removed =
            study_command(&db, &json!({"op":"remove", "id":"a"}), 3.0, true).expect("remove");
        assert_eq!(removed["order"], json!(["c", "b"]));
        assert_eq!(removed["studies"], json!([]));
        assert_eq!(removed["removed"]["id"], json!("a"));
        let restored = study_command(
            &db,
            &json!({"op":"restore", "study":removed["removed"]}),
            4.0,
            true,
        )
        .expect("restore");
        assert_eq!(restored["order"], json!(["a", "c", "b"]));
    }

    #[test]
    fn failed_study_updates_keep_the_previous_body_and_order() {
        let db = study_db();
        study_command(
            &db,
            &json!({"op":"save","id":"a","name":"A","pgn":"1. e4 *"}),
            1.0,
            true,
        )
        .expect("save");
        let before = read_studies(&db).expect("snapshot");
        db.execute_batch("CREATE TRIGGER refuse_study BEFORE UPDATE ON studies BEGIN SELECT RAISE(ABORT, 'disk failure'); END;").expect("trigger");
        assert!(
            study_command(
                &db,
                &json!({"op":"rename","id":"a","name":"New"}),
                2.0,
                true
            )
            .is_err()
        );
        assert_eq!(read_studies(&db).expect("snapshot"), before);
    }

    const START: &str = "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1";
    const BLUNDER: [&str; 7] = ["e2e4", "e7e5", "d1h5", "b8c6", "f1c4", "g8f6", "h5f7"];

    fn drills_db() -> Connection {
        let db = Connection::open_in_memory().expect("database");
        crate::store::migrations::migrate(&db).expect("migrate");
        db
    }

    fn store_blunder_review(db: &Connection, source: &str, depth: u32) -> String {
        store_review_of_blunder(db, source, depth, true, "g7g6")
    }

    fn store_review_of_blunder(
        db: &Connection,
        source: &str,
        depth: u32,
        complete: bool,
        line: &str,
    ) -> String {
        let key = json!(kchess_domain::records::review::review_key(
            START, &BLUNDER, None
        ));
        let mut evals: Vec<Value> = (0..5)
            .map(|_| json!({ "cp": 30, "depth": depth, "best": "a2a3" }))
            .collect();
        evals.push(
            json!({ "cp": 30, "depth": depth, "best": "g7g6", "pv": [line, "h5f3", "g8f6"] }),
        );
        evals.push(json!({ "mate": 1, "depth": depth, "best": "h5f7", "pv": ["h5f7"] }));
        evals.push(json!({ "mate": 0, "depth": depth }));
        crate::store::reviews::write_review(
            &QUIET,
            db,
            serde_json::from_value(json!({
                "key": key, "fen": START, "moves": BLUNDER, "source": source,
                "complete": complete, "depth": depth, "updatedAt": 7, "evals": evals,
            }))
            .expect("a stored review"),
        )
        .expect("write review");
        key.as_str().expect("key").to_string()
    }

    #[test]
    fn a_variant_games_mistake_becomes_a_drill_in_its_variant() {
        let db = drills_db();
        let fen = "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR[] w KQkq - 0 1";
        let moves = ["e2e4", "d7d5", "e4d5", "d8d5", "g1f3"].map(String::from);
        let key = json!(kchess_domain::records::review::review_key(
            fen,
            &moves,
            Some(Variant::Crazyhouse)
        ));
        let mut evals: Vec<Value> = (0..4)
            .map(|_| json!({ "cp": 30, "depth": 20, "best": "a2a3" }))
            .collect();
        evals.push(json!({ "cp": 30, "depth": 20, "best": "P@e4", "pv": ["P@e4"] }));
        evals.push(json!({ "cp": -500, "depth": 20 }));
        crate::store::reviews::write_review(
            &QUIET,
            &db,
            serde_json::from_value(json!({
                "key": key, "fen": fen, "moves": moves, "source": "local", "variant": "crazyhouse",
                "complete": true, "depth": 20, "updatedAt": 7, "evals": evals,
            }))
            .expect("a stored review"),
        )
        .expect("write review");
        let added =
            add_mistakes(&QUIET, &db, key.as_str().unwrap(), Some("white"), 1.0).expect("add");
        assert_eq!(added["added"], json!(1), "{added}");
        let drill = &added["items"][0];
        assert_eq!(drill["solution"], json!(["P@e4"]));
        assert_eq!(drill["variant"], json!("crazyhouse"));
        assert!(
            drill["fen"].as_str().is_some_and(|fen| fen.contains('[')),
            "{drill}"
        );
        let answered =
            answer_mistake(&db, drill["id"].as_str().unwrap(), true, 2.0).expect("answer");
        assert_eq!(answered[0]["variant"], json!("crazyhouse"), "{answered}");
        let played = kchess_domain::library::decode_archived_game(&json!({
            "id": "here", "source": "computer", "startedAt": 5, "updatedAt": 6,
            "white": "You", "black": "Stockfish", "result": "*", "reason": "", "finished": false,
            "setup": { "variant": "crazyhouse", "fen": fen }, "moves": moves, "timeControl": "-",
        }))
        .expect("a played game");
        write_game(&db, &played).expect("save");
        let games = mistake_games(&QUIET, &db).expect("the drills' games");
        assert_eq!(games[0].white.as_deref(), Some("You"));
        assert_eq!(games[0].played_at, 5.0);
    }

    #[test]
    fn a_tablebase_blunder_becomes_a_drill() {
        let db = drills_db();
        let fen = "8/8/8/8/8/8/1k6/R3K3 w - - 0 1";
        let moves = ["a1a2", "b2a2"].map(String::from);
        let key = json!(kchess_domain::records::review::review_key(
            fen, &moves, None
        ));
        let evals = json!([
            { "cp": 1000, "best": "a1a8", "pv": ["a1a8"], "tablebase": true },
            { "cp": 0, "best": "b2a2", "pv": ["b2a2"], "tablebase": true },
            { "cp": 0 },
        ]);
        crate::store::reviews::write_review(
            &QUIET,
            &db,
            serde_json::from_value(json!({
                "key": key, "fen": fen, "moves": moves, "source": "local",
                "complete": true, "depth": 18, "updatedAt": 7, "evals": evals,
            }))
            .expect("a stored review"),
        )
        .expect("write review");
        let added =
            add_mistakes(&QUIET, &db, key.as_str().unwrap(), Some("white"), 1.0).expect("add");
        assert_eq!(added["added"], json!(1), "{added}");
        assert_eq!(added["items"][0]["solution"], json!(["a1a8"]));
        assert_eq!(added["items"][0]["judgment"], json!("blunder"));
    }

    #[test]
    fn a_damaged_or_newer_document_is_kept_instead_of_replaced() {
        use crate::store::documents::DAMAGED_DOCUMENT;
        let now = 1_800_000_000_000.0;
        let seed = |db: &Connection, key: &str, body: &str| {
            db.execute(
                "INSERT INTO documents (key, body, updatedAt) VALUES (?1, ?2, 0)
                 ON CONFLICT(key) DO UPDATE SET body = excluded.body",
                params![key, body],
            )
            .expect("seed");
        };
        type Write = fn(&Connection, &str) -> Result<Value>;
        let cases: Vec<(&str, &str, &str, Write)> = vec![
            (
                SCHEDULE,
                r#"{"version":3,"lines":{"study:white":{"e2e4":{"due":0}}}}"#,
                "reviewRepertoireLine",
                |db, _| {
                    review_repertoire_line(
                        &QUIET,
                        db,
                        "study:white",
                        "d2d4",
                        true,
                        1_800_000_000_000.0,
                    )
                },
            ),
            (
                MISTAKES,
                r#"{"version":1,"items":[{"id":"a"#,
                "addMistakes",
                |db, review| add_mistakes(&QUIET, db, review, Some("black"), 1.0),
            ),
            (
                MISTAKES,
                r#"{"version":2,"items":[]}"#,
                "addMistakes",
                |db, review| add_mistakes(&QUIET, db, review, Some("black"), 1.0),
            ),
            (
                JOINED,
                r#"[{"system":"arena""#,
                "forgetTournament",
                |db, _| {
                    forget_tournament(&QUIET, db, TournamentSystem::Arena, "x", None)
                        .map(|()| Value::Null)
                },
            ),
            (
                MISSES,
                r#"{"study:white":"#,
                "recordRepertoireMiss",
                |db, _| record_repertoire_miss(&QUIET, db, "study:white", "fen"),
            ),
        ];
        for (key, body, method, write) in cases {
            let db = drills_db();
            let review = store_blunder_review(&db, "local", 20);
            seed(&db, key, body);
            let error = write(&db, &review).expect_err(method);
            assert_eq!(error.said, DAMAGED_DOCUMENT, "{method}");
            let kept = read_document_text(&db, key).expect("read").expect("kept");
            assert_eq!(kept, body, "{method} replaced {key}");
            snapshot_of(&QUIET, &db, now).expect("library");
        }
    }

    #[test]
    fn a_profile_from_before_the_schedule_has_every_line_new() {
        let db = drills_db();
        db.execute(
            "INSERT INTO documents (key, body, updatedAt) VALUES (?1, ?2, 0)",
            params![MISSES, r#"{"study:white":{"fen1":2}}"#],
        )
        .expect("seed");
        let now = 1_800_000_000_000.0;
        let library = snapshot_of(&QUIET, &db, now).expect("library");
        assert_eq!(library["repertoireSchedule"], json!({}));
        assert_eq!(
            library["repertoireMisses"],
            json!({ "study:white": { "fen1": 2 } })
        );

        db.execute(
            "INSERT INTO documents (key, body, updatedAt) VALUES (?1, ?2, 0)",
            params![SCHEDULE, r#"{"study:white":{"e2e4":{"due":0}}}"#],
        )
        .expect("seed");
        let library = snapshot_of(&QUIET, &db, now).expect("library");
        assert_eq!(library["repertoireSchedule"], json!({}));

        let review = |line: &str, correct: bool, at: f64| {
            review_repertoire_line(&QUIET, &db, "study:white", line, correct, at)
        };
        let schedule = review("e2e4 e7e5", true, now).expect("review");
        assert_eq!(schedule["study:white"]["e2e4 e7e5"]["reps"], json!(1));
        assert_eq!(
            schedule["study:white"]["e2e4 e7e5"]["due"],
            json!(now + 2. * repetition::DAY_MS)
        );
        let schedule = review("d2d4", false, now).expect("review");
        assert_eq!(schedule["study:white"]["d2d4"]["due"], json!(now));
        let library = snapshot_of(&QUIET, &db, now).expect("library");
        assert_eq!(library["repertoireSchedule"], schedule);
        assert_eq!(
            library["repertoireMisses"],
            json!({ "study:white": { "fen1": 2 } })
        );
        let stored = read_document_text(&db, SCHEDULE)
            .expect("read")
            .expect("stored");
        assert!(stored.starts_with(r#"{"version":2,"lines":"#), "{stored}");

        assert!(review("not moves", true, now).is_err());
        let after = snapshot_of(&QUIET, &db, now).expect("library");
        assert_eq!(after["repertoireSchedule"], schedule);
    }
}
