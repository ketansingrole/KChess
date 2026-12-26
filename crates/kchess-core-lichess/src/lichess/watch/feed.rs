#![cfg_attr(not(test), deny(clippy::indexing_slicing))]

use serde::Deserialize;
use serde_json::Value;

use super::{BroadcastGame, MAX_BROADCAST_PGN, WatchClock, WatchPlayer};
use crate::lichess::decode::{Loose, Object, Text, present, read};
use crate::lichess::reviews::split_whitespace;
use kchess_contracts::types::LiveGame;
use kchess_domain::color::Color;
use kchess_domain::named::Named;
use kchess_domain::perf::Speed;
use kchess_domain::records::games::GameStatus;
use kchess_domain::result::GameResult;
use kchess_domain::variant::{Setup, Variant};
use kchess_domain::{js, position, rules};

pub(crate) fn display_fen(raw: &str) -> Option<String> {
    let parts: Vec<&str> = split_whitespace(js::trim(raw));
    let board = parts.first().copied().unwrap_or("");
    let turn = parts.get(1).copied().unwrap_or("w");
    let castling = parts.get(2).copied().unwrap_or("-");
    let ep = parts.get(3).copied().unwrap_or("-");
    let placement = strip_trailing_pocket(board);
    let ranks: Vec<&str> = placement.split('/').take(8).collect();
    if ranks.len() != 8 || !ranks.iter().all(|rank| is_rank(rank)) {
        return None;
    }
    let turn = if turn == "b" { "b" } else { "w" };
    let castling = if is_castling(castling) { castling } else { "-" };
    let ep = if is_en_passant(ep) { ep } else { "-" };
    Some(format!(
        "{} {turn} {castling} {ep} 0 1",
        ranks.join("/").replace('~', "")
    ))
}

fn strip_trailing_pocket(board: &str) -> &str {
    if let Some(stripped) = board.strip_suffix(']')
        && let Some(open) = stripped.rfind('[')
        && !stripped[open..].contains(']')
    {
        return &board[..open];
    }
    board
}

fn is_rank(rank: &str) -> bool {
    (1..=16).contains(&rank.len())
        && rank.chars().all(|c| {
            matches!(
                c,
                '1'..='8'
                    | 'p'
                    | 'n'
                    | 'b'
                    | 'r'
                    | 'q'
                    | 'k'
                    | 'P'
                    | 'N'
                    | 'B'
                    | 'R'
                    | 'Q'
                    | 'K'
                    | '~'
            )
        })
}

fn is_castling(text: &str) -> bool {
    text == "-"
        || ((1..=4).contains(&text.len())
            && text
                .chars()
                .all(|c| matches!(c, 'K' | 'Q' | 'k' | 'q' | 'A'..='H' | 'a'..='h')))
}

fn is_en_passant(text: &str) -> bool {
    text == "-" || matches!(text.as_bytes(), [b'a'..=b'h', b'3' | b'6'])
}

pub(super) fn uci_or_none(text: Option<&str>) -> Option<String> {
    let text = text?;
    let square = |file: u8, rank: u8| matches!(file, b'a'..=b'h') && matches!(rank, b'1'..=b'8');
    let kept = match *text.as_bytes() {
        [f1, r1, f2, r2] => {
            (square(f1, r1) && square(f2, r2))
                || (matches!(f1, b'P' | b'N' | b'B' | b'R' | b'Q') && r1 == b'@' && square(f2, r2))
        }
        [f1, r1, f2, r2, promotion] => {
            square(f1, r1)
                && square(f2, r2)
                && matches!(promotion, b'q' | b'r' | b'b' | b'n' | b'k')
        }
        _ => false,
    };
    kept.then(|| text.to_string())
}

pub(super) fn position_key(fen: &str) -> String {
    let mut spaces = 0;
    for (index, byte) in fen.bytes().enumerate() {
        if byte == b' ' {
            spaces += 1;
            if spaces == 2 {
                return fen[..index].to_string();
            }
        }
    }
    fen.to_string()
}

#[derive(Clone, Deserialize)]
struct RawUser {
    #[serde(default)]
    name: Option<Text<40>>,
    #[serde(default)]
    #[allow(dead_code)]
    id: Option<Text<40>>,
    #[serde(default)]
    title: Option<Text<8>>,
}

#[derive(Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct RawPlayer {
    #[serde(default)]
    rating: Option<f64>,
    #[serde(default)]
    ai_level: Option<f64>,
    #[serde(default)]
    user: Option<RawUser>,
    #[serde(default)]
    name: Option<Text<40>>,
}

#[derive(Default, Deserialize)]
#[serde(default)]
pub(super) struct Players {
    pub white: Object<RawPlayer>,
    pub black: Object<RawPlayer>,
}

pub(super) fn player_of(raw: &Object<RawPlayer>) -> WatchPlayer {
    let Some(player) = raw.0.clone() else {
        return WatchPlayer {
            name: "?".into(),
            ..WatchPlayer::default()
        };
    };
    let (user_name, user_title) = player
        .user
        .map_or((None, None), |user| (user.name, user.title));
    let name = user_name
        .or(player.name)
        .map(String::from)
        .unwrap_or_else(|| match player.ai_level {
            Some(level) if level != 0.0 => {
                format!("Stockfish level {}", js::number_to_string(level))
            }
            _ => "Anonymous".into(),
        });
    WatchPlayer {
        name,
        title: user_title.map(String::from),
        rating: player.rating,
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct GameDetails {
    pub rated: Option<bool>,
    pub speed: Option<Named<Speed>>,
    pub clock: Option<WatchClock>,
}

#[derive(Deserialize)]
struct RawClock {
    initial: f64,
    increment: f64,
}

#[derive(Deserialize)]
struct RawDetails {
    #[serde(default, deserialize_with = "present")]
    rated: Option<bool>,
    #[serde(default, deserialize_with = "present")]
    speed: Option<Text<20>>,
    #[serde(default, deserialize_with = "present")]
    clock: Option<RawClock>,
}

pub fn parse_game_details(raw: &Value) -> GameDetails {
    if !raw.is_object() {
        return GameDetails::default();
    }
    read::<RawDetails>(raw).map_or_else(GameDetails::default, |details| GameDetails {
        rated: details.rated,
        speed: details.speed.map(|speed| Named::from(speed.0)),
        clock: details.clock.map(|clock| WatchClock {
            initial: clock.initial,
            increment: clock.increment,
        }),
    })
}

#[derive(Clone, Debug, PartialEq)]
pub struct TvGame {
    pub details: GameDetails,
    pub setup: Option<Setup>,
    pub san: Vec<String>,
    pub status: Option<Named<GameStatus>>,
    pub winner: Option<Color>,
}

#[derive(Deserialize)]
#[serde(rename_all = "lowercase")]
enum Winner {
    White,
    Black,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct RawTvGame {
    #[serde(default, deserialize_with = "present")]
    moves: Option<Text<20_000>>,
    #[serde(default, deserialize_with = "present")]
    initial_fen: Option<Text<120>>,
    #[serde(default, deserialize_with = "present")]
    variant: Option<Text<20>>,
    #[serde(default, deserialize_with = "present")]
    status: Option<Text<30>>,
    #[serde(default, deserialize_with = "present")]
    winner: Option<Winner>,
}

pub fn parse_tv_game(raw: &Value) -> TvGame {
    let details = parse_game_details(raw);
    let Some(game) = Some(raw)
        .filter(|raw| raw.is_object())
        .and_then(read::<RawTvGame>)
    else {
        return TvGame {
            details,
            setup: None,
            san: Vec::new(),
            status: None,
            winner: None,
        };
    };
    let (moves, initial, variant, status) = (
        game.moves.as_deref(),
        game.initial_fen.as_deref(),
        game.variant.as_deref(),
        game.status.as_deref(),
    );
    let winner = game.winner.map(|winner| match winner {
        Winner::White => Color::White,
        Winner::Black => Color::Black,
    });
    let setup = Variant::from_lichess(Some(variant.unwrap_or("standard"))).map(|variant| Setup {
        variant,
        fen: initial.map_or_else(|| variant.default_fen(), str::to_string),
    });
    TvGame {
        details,
        setup,
        san: moves
            .map(|moves| {
                moves
                    .split(' ')
                    .filter(|token| !token.is_empty())
                    .map(str::to_string)
                    .collect()
            })
            .unwrap_or_default(),
        status: status.map(Named::from),
        winner,
    }
}

pub(crate) fn playing(status: &Named<GameStatus>) -> bool {
    status.known().is_some_and(GameStatus::in_progress)
}

#[derive(Deserialize)]
struct RawListed {
    id: Text<12>,
    #[serde(default)]
    players: Object<Players>,
    #[serde(default)]
    variant: Loose<String>,
    #[serde(default)]
    speed: Loose<Named<Speed>>,
}

pub fn live_game(raw: &Value) -> Option<LiveGame> {
    let listed: RawListed = read(raw)?;
    let game = parse_tv_game(raw);
    let players = listed.players.0.unwrap_or_default();
    let position = game.setup.as_ref().and_then(|setup| {
        let start = rules::setup_start(setup.variant, &setup.fen)?;
        let start_fen = rules::make_fen(&start);
        let (_, line) = position::line(start, &game.san, true);
        let (fen, last) = match line.last() {
            Some(last) => (last.fen.clone(), Some(last.uci.clone())),
            None => (start_fen, None),
        };
        Some((display_fen(&fen)?, last))
    });
    let (fen, last_move) = position.map_or((None, None), |(fen, last)| (Some(fen), last));
    Some(LiveGame {
        id: listed.id.into(),
        white: player_of(&players.white),
        black: player_of(&players.black),
        variant: listed
            .variant
            .0
            .map_or(Named::Known(Variant::Standard), Named::from),
        speed: listed.speed.0,
        finished: game.status.as_ref().is_some_and(|status| !playing(status)),
        status: game.status,
        winner: game.winner,
        fen,
        last_move,
    })
}

#[derive(Default, Deserialize)]
#[serde(rename_all = "camelCase")]
struct RawStreamPlayer {
    #[serde(default)]
    user_id: Loose<String>,
    #[serde(default)]
    rating: Loose<f64>,
}

#[derive(Default, Deserialize)]
struct RawStreamPlayers {
    #[serde(default)]
    white: Loose<RawStreamPlayer>,
    #[serde(default)]
    black: Loose<RawStreamPlayer>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct RawStreamed {
    id: Text<12>,
    #[serde(default)]
    status_name: Loose<String>,
    #[serde(default)]
    players: Loose<RawStreamPlayers>,
    #[serde(default)]
    variant: Loose<String>,
    #[serde(default)]
    speed: Loose<Named<Speed>>,
    #[serde(default)]
    winner: Loose<String>,
}

pub(crate) fn streamed_game(raw: &Value) -> Option<LiveGame> {
    let game: RawStreamed = read(raw)?;
    let players = game.players.0.unwrap_or_default();
    let player = |raw: Loose<RawStreamPlayer>| {
        let raw = raw.0.unwrap_or_default();
        WatchPlayer {
            name: raw
                .user_id
                .0
                .filter(|id| !id.is_empty())
                .unwrap_or_else(|| "Anonymous".into()),
            title: None,
            rating: raw.rating.0,
        }
    };
    let status = game.status_name.0.map(Named::from);
    Some(LiveGame {
        id: game.id.into(),
        white: player(players.white),
        black: player(players.black),
        variant: game
            .variant
            .0
            .map_or(Named::Known(Variant::Standard), Named::from),
        speed: game.speed.0,
        finished: status.as_ref().is_some_and(|status| !playing(status)),
        status,
        winner: game
            .winner
            .0
            .as_deref()
            .and_then(kchess_domain::color::from_name),
        fen: None,
        last_move: None,
    })
}

pub fn align_tv_moves(
    setup: &Setup,
    san: &[String],
    feed: &[String],
    live: &[Option<String>],
) -> Option<Vec<String>> {
    let start = rules::setup_start(setup.variant, &setup.fen)?;
    let start_fen = rules::make_fen(&start);
    if feed.is_empty() {
        return None;
    }
    let (_, line) = position::line(start, san, true);
    if line.len() < san.len() {
        return None;
    }
    let exported: Vec<String> = line.iter().map(|played| played.uci.clone()).collect();
    let mut keys = vec![position_key(&start_fen)];
    keys.extend(line.iter().map(|played| position_key(&played.fen)));
    let target = position_key(feed.last()?);
    for (ply, key) in keys.iter().enumerate().rev() {
        let Some(seen) = feed.iter().rposition(|seen| seen == key) else {
            continue;
        };
        let since = live.get(seen..).unwrap_or(&[]);
        let since_moves: Option<Vec<String>> = since.iter().cloned().collect();
        let since_moves = since_moves?;
        let mut moves: Vec<String> = exported.iter().take(ply).cloned().collect();
        moves.extend(since_moves);
        let replayed = replay_uci(setup, &moves)?;
        if replayed.0 != moves.len() {
            return None;
        }
        return (position_key(&replayed.1) == target).then_some(moves);
    }
    None
}

const MOST_BRIDGED: u32 = 3;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TvMoves {
    Lined(Vec<String>),
    Behind(Vec<String>, u32),
    Unknown,
}

pub fn tv_moves(
    setup: &Setup,
    san: &[String],
    feed: &[String],
    raw: &[String],
    live: &[Option<String>],
) -> TvMoves {
    if let Some(moves) = align_tv_moves(setup, san, feed, live) {
        return TvMoves::Lined(moves);
    }
    let Some(start) = rules::setup_start(setup.variant, &setup.fen) else {
        return TvMoves::Unknown;
    };
    let (end, line) = position::line(start, san, true);
    if line.len() < san.len() {
        return TvMoves::Unknown;
    }
    let exported: Vec<String> = line.into_iter().map(|played| played.uci).collect();
    let exported_ply = rules::ply_of(&end);
    let from = live
        .iter()
        .rposition(Option::is_none)
        .map_or(0, |gap| gap + 1);
    let (Some(target), Some(last)) = (raw.get(from), raw.last()) else {
        return TvMoves::Unknown;
    };
    let (Some(target_ply), Some(last_ply)) = (fen_ply(target), fen_ply(last)) else {
        return TvMoves::Unknown;
    };
    if target_ply <= exported_ply {
        return TvMoves::Unknown;
    }
    let plies = target_ply - exported_ply;
    if plies <= MOST_BRIDGED
        && let Some(target_setup) = rules::parse_fen(target)
        && let Some(bridge) = kchess_domain::between::line_between(&end, &target_setup, plies)
    {
        let mut moves = exported.clone();
        moves.extend(bridge);
        moves.extend(live.get(from..).unwrap_or(&[]).iter().flatten().cloned());
        if let (Some((count, fen)), Some(key)) = (replay_uci(setup, &moves), feed.last())
            && count == moves.len()
            && position_key(&fen) == *key
        {
            return TvMoves::Lined(moves);
        }
    }
    TvMoves::Behind(exported, last_ply - exported_ply)
}

pub fn tv_moves_since(
    moves: TvMoves,
    seen: usize,
    raw: &[String],
    live: &[Option<String>],
) -> TvMoves {
    let since = live.get(seen.saturating_sub(1)..).unwrap_or(&[]);
    let plies = |at: Option<&String>| fen_ply(at?);
    let more = plies(raw.last())
        .zip(plies(raw.get(seen.saturating_sub(1))))
        .and_then(|(now, then)| now.checked_sub(then))
        .unwrap_or_else(|| u32::try_from(since.len()).unwrap_or(u32::MAX));
    match moves {
        TvMoves::Lined(mut moves) => match since.iter().cloned().collect::<Option<Vec<_>>>() {
            Some(named) => {
                moves.extend(named);
                TvMoves::Lined(moves)
            }
            None => TvMoves::Behind(moves, more),
        },
        TvMoves::Behind(moves, behind) => TvMoves::Behind(moves, behind.saturating_add(more)),
        TvMoves::Unknown => TvMoves::Unknown,
    }
}

pub(super) fn fen_ply(fen: &str) -> Option<u32> {
    let mut fields = fen.split_whitespace().skip(1);
    let black = match fields.next()? {
        "w" => false,
        "b" => true,
        _ => return None,
    };
    let number: u32 = fields.nth(3)?.parse().ok().filter(|number| *number >= 1)?;
    Some((number - 1) * 2 + u32::from(black))
}

fn replay_uci(setup: &Setup, moves: &[String]) -> Option<(usize, String)> {
    let replay = kchess_domain::replay::replay_setup(setup.variant, &setup.fen, moves)?;
    Some((replay.played.len(), replay.fen))
}

pub fn broadcast_game(pgn: &str) -> Option<BroadcastGame> {
    let text = js::slice_utf16(pgn, MAX_BROADCAST_PGN).to_string();
    let game = position::pgn_mainline(&text, 1001)?;
    let start_fen = game.start?;
    let headers = game.headers;
    let header = |name: &str| {
        headers
            .iter()
            .rev()
            .find(|(key, _)| key == name)
            .map(|(_, value)| value.as_str())
    };
    let moves: Vec<String> = game.moves.iter().map(|entry| entry.uci.clone()).collect();
    let mut white_clock = None;
    let mut black_clock = None;
    for entry in &game.moves {
        let Some(clock) = entry.clock else {
            continue;
        };
        let rounded = Some(js::round(clock));
        if entry.mover == "white" {
            white_clock = rounded;
        } else {
            black_clock = rounded;
        }
    }
    let chapter = last_path_id(header("ChapterURL"))
        .or_else(|| last_path_id(header("GameURL")))
        .unwrap_or_else(|| {
            format!(
                "{}-{}-{}",
                header("White").unwrap_or(""),
                header("Black").unwrap_or(""),
                header("Board").unwrap_or("")
            )
        });
    let result = header("Result").map_or(GameResult::Unknown, GameResult::parse);
    let fen = game
        .moves
        .last()
        .map_or_else(|| start_fen.clone(), |entry| entry.fen.clone());
    let rating = |value: Option<&str>| -> Option<f64> {
        let number = js::string_to_number(value.unwrap_or(""));
        (number.is_finite() && number > 0.0).then_some(number)
    };
    Some(BroadcastGame {
        id: js::slice_utf16(&chapter, 64).to_string(),
        name: js::slice_utf16(header("Event").unwrap_or(""), 120).to_string(),
        white: WatchPlayer {
            name: js::slice_utf16(header("White").unwrap_or("White"), 60).to_string(),
            title: header("WhiteTitle").map(|title| js::slice_utf16(title, 8).to_string()),
            rating: rating(header("WhiteElo")),
        },
        black: WatchPlayer {
            name: js::slice_utf16(header("Black").unwrap_or("Black"), 60).to_string(),
            title: header("BlackTitle").map(|title| js::slice_utf16(title, 8).to_string()),
            rating: rating(header("BlackElo")),
        },
        ongoing: !result.is_decided(),
        result,
        start_fen,
        last_move: moves.last().cloned(),
        moves,
        fen,
        white_clock,
        black_clock,
        pgn: js::slice_utf16(pgn, MAX_BROADCAST_PGN).to_string(),
    })
}

fn last_path_id(url: Option<&str>) -> Option<String> {
    let (_, id) = url?.rsplit_once('/')?;
    crate::lichess::is_lichess_id(id).then(|| id.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keeps_only_the_board_and_side_to_move() {
        assert_eq!(
            display_fen("rnbqkb1r/ppp1pppp/5n2/3p4/3P4/2N5/PPP1PPPP/R1BQKBNR[] w KQkq - 2 3")
                .as_deref(),
            Some("rnbqkb1r/ppp1pppp/5n2/3p4/3P4/2N5/PPP1PPPP/R1BQKBNR w KQkq - 0 1")
        );
        assert_eq!(display_fen("rnbqkbnr/pppppppp b"), None);
        assert_eq!(display_fen("8/8/8/8/8/8/8/8<script> w - - 0 1"), None);
    }

    #[test]
    fn keeps_only_known_move_forms() {
        assert_eq!(uci_or_none(Some("e2e4")).as_deref(), Some("e2e4"));
        assert_eq!(uci_or_none(Some("e7e8q")).as_deref(), Some("e7e8q"));
        assert_eq!(uci_or_none(Some("P@e4")).as_deref(), Some("P@e4"));
        assert_eq!(uci_or_none(Some("e2e4x")), None);
    }
}
