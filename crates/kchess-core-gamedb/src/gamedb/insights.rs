use std::sync::atomic::{AtomicBool, Ordering};

use rusqlite::{Connection, params_from_iter, types::Value as Sql};
use shakmaty::variant::VariantPosition;
use shakmaty::{Chess, Color, Move, Position as _};
use shakmaty_syzygy::Tablebase;

use super::{report, search};
use crate::host::{Host, Level};
use crate::store::insights::{Clocks, DAY_MS, Mistakes, ROW_LIMIT, Replays, Row, results};
use crate::store::reviews::analyse_stored;
use crate::store::sql::Sql as _;
use kchess_contracts::error::{CoreError, Result};
use kchess_contracts::types::{InsightsQueryFields, InsightsReport};
use kchess_domain::calendar::days_from_civil;
use kchess_domain::gamedb::{self, Stored};
use kchess_domain::named::Named;
use kchess_domain::result::GameResult;
use kchess_domain::review::pgn_review;
use kchess_domain::time_use::time_use_of;
use kchess_domain::variant::Variant;

const DAY: i64 = DAY_MS as i64;
const EPOCH_WEEKDAY_FROM_SUNDAY: i64 = 4;

struct Kept {
    id: i64,
    played_ms: Option<i64>,
    you: Color,
    has_notes: bool,
}

pub(crate) fn insights(
    host: &dyn Host,
    db: &Connection,
    query: &InsightsQueryFields,
    rated_download: bool,
    now: f64,
    tables: Option<&Tablebase<Chess>>,
    stop: &AtomicBool,
) -> Result<InsightsReport> {
    if query
        .variant
        .is_some_and(|variant| variant != Variant::Standard)
    {
        return results(&query.account, &[]);
    }
    let games = newest_finished_games(db, query, rated_download, now, stop)?;
    let (kept, rows): (Vec<Kept>, Vec<Row>) = games.into_iter().unzip();
    let mut report = results(&query.account, &rows)?;
    let mut replays = Replays::default();
    let mut clocks = Clocks::default();
    let mut mistakes = Mistakes::default();
    for (game, row) in kept.iter().zip(&rows) {
        if stop.load(Ordering::Relaxed) {
            return Err(CoreError::new(kchess_contracts::said::INSIGHTS_STOPPED));
        }
        let replay = !replays.full();
        let notes = game.has_notes && !(clocks.full() && mistakes.full());
        if !replay && !notes {
            if clocks.full() && mistakes.full() {
                break;
            }
            continue;
        }
        let Some(stored) = search::stored(db, game.id as u64)? else {
            continue;
        };
        if replay {
            replays.add(game.you, &row.result, replayed(&stored), tables)?;
        }
        if !notes {
            continue;
        }
        let Some(pgn) = gamedb::game_of(&stored) else {
            continue;
        };
        let analysis = pgn_review(&pgn).and_then(|review| match analyse_stored(&review) {
            Ok(analysis) => Some(analysis),
            Err(cause) => {
                host.log(
                    Level::Debug,
                    "insights",
                    &format!("A player's game's evals left out: {cause}"),
                );
                None
            }
        });
        if let Some(analysis) = &analysis
            && !mistakes.full()
        {
            let side = analysis.side(game.you);
            mistakes.reviewed();
            mistakes.side(
                side.accuracy.as_ref().and_then(serde_json::Number::as_f64),
                side.acpl.as_ref().and_then(serde_json::Number::as_f64),
                [side.inaccuracy, side.mistake, side.blunder].map(f64::from),
            );
        }
        if !clocks.full()
            && let Some(time) = time_use_of(&pgn)
        {
            let verdicts = analysis.as_ref().map(|analysis| analysis.moves.as_slice());
            clocks.add(game.you == Color::White, &row.result, &time, verdicts);
        }
    }
    report.accuracy = mistakes.report();
    report.time_use = clocks.finish();
    (report.endgames, report.structures) = replays.report(tables.is_some());
    Ok(report)
}

fn newest_finished_games(
    db: &Connection,
    query: &InsightsQueryFields,
    rated_download: bool,
    now: f64,
    stop: &AtomicBool,
) -> Result<Vec<(Kept, Row)>> {
    let ids = sorted_player_ids(db, &query.account)?;
    if ids.is_empty() {
        return Ok(Vec::new());
    }
    let marks = vec!["?"; ids.len()].join(", ");
    let mut params: Vec<Sql> = ids.iter().map(|id| Sql::Integer(*id)).collect();
    params.extend(ids.iter().map(|id| Sql::Integer(*id)));
    params.push(Sql::Integer(search::visible(db)?));
    let mut statement = db
        .prepare(&format!(
            "SELECT {}, g.id, g.white, g.date_key FROM games g {}
             WHERE (g.white IN ({marks}) OR g.black IN ({marks})) AND g.import_id <= ?
             ORDER BY g.date_key DESC, g.id DESC",
            search::STORED_COLUMNS,
            search::JOINS
        ))
        .sql()?;
    let mut local_weekday_hour = db
        .prepare("SELECT strftime('%w %H', ?1 / 1000, 'unixepoch', 'localtime')")
        .sql()?;
    let since = query
        .days
        .filter(|days| *days > 0)
        .map(|days| now - days as f64 * DAY_MS);
    let mut rows = statement.query(params_from_iter(params.iter())).sql()?;
    let mut games: Vec<(Kept, Row)> = Vec::new();
    let mut last_day = i64::MAX;
    while let Some(row) = rows.next().sql()? {
        if stop.load(Ordering::Relaxed) {
            return Err(CoreError::new(kchess_contracts::said::INSIGHTS_STOPPED));
        }
        let date_key: i64 = row.get(18).sql()?;
        let enough_kept = games.len() as i64 >= ROW_LIMIT;
        if enough_kept && date_key < last_day {
            break;
        }
        let stored = search::stored_row(row).sql()?;
        let id: i64 = row.get(16).sql()?;
        let you = if ids.binary_search(&row.get::<_, i64>(17).sql()?).is_ok() {
            Color::White
        } else {
            Color::Black
        };
        let Some(result) = result_for(stored.outcome, you) else {
            continue;
        };
        let header = |name: &str| gamedb::stored_header(&stored, name);
        let speed = header("TimeControl")
            .as_deref()
            .and_then(kchess_domain::time_control::speed_of);
        if query.speed.is_some_and(|wanted| speed != Some(wanted)) {
            continue;
        }
        if let Some(wanted) = query.rated
            && rated(stored.event.as_deref(), rated_download) != Some(wanted)
        {
            continue;
        }
        let date = header("UTCDate").or_else(|| stored.date.clone());
        let day = date.as_deref().and_then(day_of);
        let timed = day
            .zip(header("UTCTime").as_deref().and_then(seconds_of))
            .map(|(day, seconds)| day * DAY + seconds * 1000);
        let played_ms = timed.or(day.map(|day| day * DAY));
        if let Some(since) = since
            && played_ms.is_none_or(|at| (at as f64) < since)
        {
            continue;
        }
        let (weekday, hour) = weekday_and_hour(&mut local_weekday_hour, timed, day)?;
        let row = row_of(&stored, you, speed, result, (weekday, hour));
        let kept = Kept {
            id,
            played_ms,
            you,
            has_notes: stored.extra.is_some(),
        };
        games.push((kept, row));
        last_day = date_key;
    }
    games.sort_by(|(a, _), (b, _)| b.played_ms.cmp(&a.played_ms).then(b.id.cmp(&a.id)));
    games.truncate(ROW_LIMIT as usize);
    Ok(games)
}

fn row_of(
    stored: &Stored,
    you: Color,
    speed: Option<kchess_domain::perf::Speed>,
    result: &str,
    (weekday, hour): (i64, i64),
) -> Row {
    let elo = |color: Color| match color {
        Color::White => stored.white_elo,
        Color::Black => stored.black_elo,
    };
    let opening = report::opening_name(
        stored.opening.as_deref(),
        stored.eco.as_deref(),
        &report::first_moves(stored.fen.as_deref(), &stored.moves),
    );
    let termination = gamedb::stored_header(stored, "Termination");
    Row {
        color: if you == Color::White {
            "white"
        } else {
            "black"
        }
        .to_string(),
        speed: speed.map(Named::Known),
        status: ending(stored, termination.as_deref()).to_string(),
        opening: (opening != "Other").then_some(opening),
        opponent_rating: elo(!you).map(f64::from),
        player_rating: elo(you).map(f64::from),
        result: result.to_string(),
        weekday,
        hour,
        plies: stored.plies as i64,
    }
}

fn sorted_player_ids(db: &Connection, account: &str) -> Result<Vec<i64>> {
    let mut ids: Vec<i64> = db
        .prepare("SELECT id FROM players WHERE lower(trim(name)) = ?1")
        .sql()?
        .query_map([account.trim().to_lowercase()], |row| row.get(0))
        .sql()?
        .collect::<rusqlite::Result<_>>()
        .sql()?;
    ids.sort_unstable();
    Ok(ids)
}

fn weekday_and_hour(
    local: &mut rusqlite::Statement<'_>,
    timed: Option<i64>,
    day: Option<i64>,
) -> Result<(i64, i64)> {
    Ok(match (timed, day) {
        (Some(at), _) => {
            let text: Option<String> = local.query_row([at as f64], |row| row.get(0)).sql()?;
            text.as_deref()
                .and_then(|text| text.split_once(' '))
                .map_or((-1, -1), |(day, hour)| {
                    (
                        day.parse::<i64>().unwrap_or(-1),
                        hour.parse::<i64>().unwrap_or(-1),
                    )
                })
        }
        (None, Some(day)) => ((day + EPOCH_WEEKDAY_FROM_SUNDAY).rem_euclid(7), -1),
        (None, None) => (-1, -1),
    })
}

fn result_for(outcome: GameResult, you: Color) -> Option<&'static str> {
    Some(match (outcome, you) {
        (GameResult::Draw, _) => "draw",
        (GameResult::WhiteWins, Color::White) | (GameResult::BlackWins, Color::Black) => "win",
        (GameResult::WhiteWins, Color::Black) | (GameResult::BlackWins, Color::White) => "loss",
        (GameResult::Unknown, _) => return None,
    })
}

fn rated(event: Option<&str>, rated_download: bool) -> Option<bool> {
    let event = event.unwrap_or_default().to_lowercase();
    if event.starts_with("rated ") || rated_download {
        Some(true)
    } else if event.starts_with("casual ") {
        Some(false)
    } else {
        None
    }
}

fn day_of(date: &str) -> Option<i64> {
    let mut parts = date
        .trim()
        .split(['.', '-', '/'])
        .map(|part| part.parse::<i64>().ok());
    let (year, month, day) = (parts.next()??, parts.next()??, parts.next()??);
    if !(1000..=9999).contains(&year) || !(1..=12).contains(&month) || !(1..=31).contains(&day) {
        return None;
    }
    days_from_civil(year, month, day)
}

fn seconds_of(time: &str) -> Option<i64> {
    let mut parts = time.trim().split(':').map(|part| part.parse::<i64>().ok());
    let (hours, minutes, seconds) = (parts.next()??, parts.next()??, parts.next()??);
    if !(0..24).contains(&hours) || !(0..60).contains(&minutes) || !(0..=60).contains(&seconds) {
        return None;
    }
    Some((hours * 60 + minutes) * 60 + seconds)
}

fn ending(stored: &Stored, termination: Option<&str>) -> &'static str {
    let last = gamedb::start_of(stored.fen.as_deref()).and_then(|start| {
        let moves = gamedb::decode_line(&start, &stored.moves)?;
        let mut pos = start;
        for played in moves {
            pos.play_unchecked(played);
        }
        Some(pos)
    });
    if last.as_ref().is_some_and(VariantPosition::is_checkmate) {
        return "mate";
    }
    if last.as_ref().is_some_and(VariantPosition::is_stalemate) {
        return "stalemate";
    }
    let termination = termination.unwrap_or_default().to_lowercase();
    let decisive = stored.outcome != GameResult::Draw;
    if termination.contains("abandon") {
        "timeout"
    } else if termination.contains("infraction") {
        "cheat"
    } else if decisive && termination.contains("time") {
        "outoftime"
    } else if decisive {
        "resign"
    } else {
        "draw"
    }
}

fn replayed(stored: &Stored) -> Option<(Chess, Vec<Move>)> {
    let start = gamedb::start_of(stored.fen.as_deref())?;
    let moves = gamedb::decode_line(&start, &stored.moves)?;
    match start {
        VariantPosition::Chess(pos) => Some((pos, moves)),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use std::path::Path;
    use std::sync::Arc;

    use super::*;
    use crate::gamedb::{GameDbService, schema, write_database};
    use crate::host::Config;
    use crate::test_host::TestHost;
    use kchess_contracts::types::{
        GameRecord, GameSite, InsightsFilters, InsightsFiltersFields, PlayerGames,
        PlayerGamesFields,
    };

    const SCOUT: &str = "[Event \"Rated blitz game\"]\n[Site \"https://lichess.org/aaaaaaaa\"]\n\
        [Date \"2026.11.01\"]\n[White \"Rival\"]\n[Black \"Scout\"]\n[Result \"1-0\"]\n\
        [UTCDate \"2026.11.01\"]\n[UTCTime \"10:00:00\"]\n[WhiteElo \"1900\"]\n\
        [BlackElo \"2000\"]\n[TimeControl \"180+2\"]\n[Termination \"Normal\"]\n\
        [Opening \"King's Pawn Game: Wayward Queen Attack\"]\n\n\
        1. e4 { [%eval 0.3] [%clk 0:03:00] } 1... e5 { [%eval 0.3] [%clk 0:03:00] } \
        2. Qh5 { [%eval 0.0] [%clk 0:02:58] } 2... Nc6 { [%eval 0.1] [%clk 0:02:55] } \
        3. Bc4 { [%eval 0.2] [%clk 0:02:50] } 3... Nf6 { [%eval #1] [%clk 0:00:10] } \
        4. Qxf7# { [%clk 0:02:45] } 1-0\n\n\
        [Event \"Casual rapid game\"]\n[Date \"2026.11.02\"]\n[White \"Scout\"]\n\
        [Black \"Rival2\"]\n[Result \"1-0\"]\n[UTCDate \"2026.11.02\"]\n[UTCTime \"12:00:00\"]\n\
        [WhiteElo \"2000\"]\n[BlackElo \"2250\"]\n[TimeControl \"600+0\"]\n\
        [Termination \"Normal\"]\n\n\
        1. d4 { [%clk 0:10:00] } 1... d5 { [%clk 0:10:00] } 2. c4 { [%clk 0:09:50] } \
        2... e6 { [%clk 0:09:40] } 3. Nc3 { [%clk 0:09:30] } 3... Nf6 { [%clk 0:09:00] } 1-0\n\n\
        [Event \"Live Chess\"]\n[Site \"Chess.com\"]\n[Date \"2026.11.03\"]\n\
        [White \"Rival3\"]\n[Black \"scout\"]\n[Result \"1/2-1/2\"]\n[UTCDate \"2026.11.03\"]\n\
        [UTCTime \"09:00:00\"]\n[WhiteElo \"2010\"]\n[BlackElo \"2000\"]\n\
        [TimeControl \"180\"]\n[Termination \"Game drawn by agreement\"]\n\
        [Opening \"King's Pawn Game\"]\n\n\
        1. e4 {[%clk 0:02:59.9]} 1... c5 {[%clk 0:02:58.1]} 2. Nf3 {[%clk 0:02:55]} \
        2... d6 {[%clk 0:02:50]} 1/2-1/2\n\n\
        [Event \"?\"]\n[Date \"2026.10.30\"]\n[White \"Rival4\"]\n[Black \"Scout\"]\n\
        [Result \"0-1\"]\n\n1. f3 e5 2. g4 d5 0-1\n\n\
        [White \"Other\"]\n[Black \"Rival\"]\n[Result \"1-0\"]\n\n1. e4 1-0\n\n\
        [White \"Scout\"]\n[Black \"Rival\"]\n[Result \"*\"]\n\n1. e4 *\n";

    const NOW_2026_11_03_NOON_UTC: f64 = 1_793_707_200_000.0;

    fn games(win: i64, draw: i64, loss: i64) -> GameRecord {
        GameRecord {
            total: win + draw + loss,
            win,
            draw,
            loss,
        }
    }

    fn report_of(profile: &Path, id: &str, filters: InsightsFilters) -> InsightsReport {
        let db = schema::open_read(&profile.join("databases").join(format!("{id}.kdb"))).unwrap();
        let host = TestHost::quiet();
        insights(
            &*host,
            &db,
            &filters.of("Scout"),
            false,
            NOW_2026_11_03_NOON_UTC,
            None,
            &AtomicBool::new(false),
        )
        .unwrap()
    }

    fn scout_report() -> InsightsReport {
        let profile = tempfile::tempdir().unwrap();
        let id = write_database(profile.path(), "Scout", SCOUT).unwrap();
        report_of(profile.path(), &id, InsightsFilters::default())
    }

    #[test]
    fn a_players_games_are_their_insights() {
        let report = scout_report();
        assert_eq!(report.account, "Scout");
        assert_eq!(report.total, 4);
        assert_eq!(report.record, games(2, 1, 1));
        assert_eq!(report.by_color.white, games(1, 0, 0));
        assert_eq!(report.by_color.black, games(1, 1, 1));
        let speeds: Vec<(&str, GameRecord)> = report
            .by_speed
            .iter()
            .map(|entry| (entry.speed.as_str(), entry.record))
            .collect();
        assert_eq!(
            speeds,
            [("blitz", games(0, 1, 1)), ("rapid", games(1, 0, 0))],
            "the game without a time control has no speed"
        );
        let band = |label: &str| {
            report
                .by_opponent
                .iter()
                .find(|band| band.label.english().starts_with(label))
                .map(|band| band.record)
        };
        assert_eq!(band("Weaker"), Some(games(0, 0, 1)));
        assert_eq!(band("Similar"), Some(games(0, 1, 0)));
        assert_eq!(band("Much stronger"), Some(games(1, 0, 0)));
        assert_eq!(report.by_length[0].record, games(2, 1, 1));
        let endings: Vec<(&str, i64)> = report
            .endings
            .iter()
            .map(|entry| (entry.status.as_str(), entry.record.total))
            .collect();
        assert_eq!(endings, [("resign", 2), ("mate", 1), ("draw", 1)]);
        assert_eq!(
            (report.streaks.longest_win, report.streaks.longest_loss),
            (1, 1)
        );
        assert_eq!(report.streaks.current, 0);
        let friday_30_october_2026 = 5;
        assert_eq!(report.by_weekday[friday_30_october_2026].win, 1);
        let hours: i64 = report.by_hour.iter().map(|hour| hour.total).sum();
        assert_eq!(hours, 3);
        assert_eq!(report.by_opening.len(), 1);
        assert_eq!(report.by_opening[0].name, "King's Pawn Game");
        assert_eq!(report.by_opening[0].record, games(0, 1, 1));
        assert!(report.variants.is_empty());
    }

    #[test]
    fn a_players_replayed_games_are_their_insights() {
        let report = scout_report();
        let accuracy = report.accuracy.expect("the analysed game's accuracy");
        assert_eq!(accuracy.games, 1);
        assert_eq!(accuracy.per_game.blunder, 1.0);
        assert!(accuracy.average.is_some() && accuracy.acpl.is_some());

        let time = report.time_use.expect("time use from the clocks");
        assert_eq!(time.games, 3, "both sites' clocked games");
        assert_eq!(time.trouble, games(0, 0, 1), "10 s left after the blunder");
        assert_eq!(time.spare, games(1, 1, 0));
        let blunders = time.blunders.expect("the analysed game's blunders");
        assert_eq!(blunders.games, 1);
        assert_eq!((blunders.spare.moves, blunders.spare.blunders), (3, 1));

        let endgames = report.endgames.expect("endgames, undecided without tables");
        assert!(!endgames.tables);
        assert_eq!(
            report.structures.map(|structures| structures.games),
            Some(4)
        );
    }

    #[tokio::test]
    async fn a_downloaded_players_insights_come_from_their_database() {
        let (profile, empty) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
        let host = TestHost::new();
        let service = GameDbService::new(&Config::new(profile.path().to_path_buf()), host);
        let tables = crate::tablebase::Tablebases::new(
            TestHost::quiet(),
            Arc::new(crate::usage::Unmetered),
            empty.path().join("missing"),
            String::new(),
            Vec::new(),
        );
        let request = PlayerGames::new(PlayerGamesFields {
            site: GameSite::Lichess,
            username: "Scout".to_string(),
            months: None,
            speeds: None,
            rated: true,
        })
        .unwrap();
        let installed = service
            .player_install(request, |mut sink| async move {
                sink.pgn(SCOUT)?;
                Ok(sink)
            })
            .await
            .unwrap();
        let rated = InsightsFilters::new(InsightsFiltersFields {
            rated: Some(true),
            ..InsightsFiltersFields::default()
        })
        .unwrap();
        let report = service
            .insights(installed.database.id, rated, tables.clone())
            .await
            .unwrap();
        assert_eq!(report.account, "Scout");
        assert_eq!(report.total, 4, "every game of a rated download is rated");
        let blunders = report.accuracy.map(|accuracy| accuracy.per_game.blunder);
        assert_eq!(blunders, Some(1.0));

        let other = write_database(profile.path(), "Others", SCOUT).unwrap();
        let refused = service
            .insights(other, InsightsFilters::default(), tables)
            .await
            .unwrap_err();
        assert_eq!(refused.message, "Choose a player's games.");
    }
}
