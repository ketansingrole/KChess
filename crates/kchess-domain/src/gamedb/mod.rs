use shakmaty::variant::{Variant, VariantPosition};
use shakmaty::zobrist::Zobrist64;
use shakmaty::{Color, EnPassantMode, Move, MoveList, Position, Role};

use crate::pgn::{self, Game};
use crate::position;
use crate::result::GameResult;
use crate::rules;

pub mod interest;
pub mod manoeuvre;
pub mod names;
mod notes;
mod numbered;
pub mod patterns;
pub mod remarks;
pub mod similar;
pub mod standings;
pub mod themes;

const EXTRA_NOTES: u8 = 1;
const EXTRA_TEXT: u8 = 2;
const EXTRA_SHORT_NOTES: u8 = 3;

pub(crate) const KEPT_HEADERS: [&str; 11] = [
    "Event", "Site", "Date", "Round", "White", "Black", "Result", "WhiteElo", "BlackElo", "ECO",
    "Opening",
];

pub(crate) const MAX_PLIES: usize = 1200;

pub fn position_key(pos: &VariantPosition) -> u64 {
    pos.zobrist_hash::<Zobrist64>(EnPassantMode::Legal).0
}

pub fn structure_key(pos: &VariantPosition) -> u32 {
    let board = pos.board();
    let pawns = board.by_role(Role::Pawn);
    let mut counts = 0u64;
    for color in [Color::White, Color::Black] {
        for role in [Role::Knight, Role::Bishop, Role::Rook, Role::Queen] {
            let count = (board.by_color(color) & board.by_role(role)).count() as u64;
            counts = counts << 4 | count.min(15);
        }
    }
    let mix = |value: u64, by: u64| {
        let mixed = value.wrapping_mul(by);
        mixed ^ (mixed >> 29)
    };
    let hash = mix(
        (pawns & board.by_color(Color::White)).0,
        0x9E37_79B9_7F4A_7C15,
    ) ^ mix(
        (pawns & board.by_color(Color::Black)).0,
        0xC2B2_AE3D_27D4_EB4F,
    )
    .rotate_left(21)
        ^ mix(counts, 0x1656_67B1_9E37_79F9).rotate_left(42);
    let hash = mix(hash, 0xFF51_AFD7_ED55_8CCD);
    (hash >> 32) as u32
}

pub fn pack_move(m: &Move) -> u16 {
    let from = m.from().map_or(0, |sq| u16::from(u8::from(sq)));
    let to = u16::from(u8::from(m.to()));
    let promotion = m.promotion().map_or(0, |role| role as u16);
    from | (to << 6) | (promotion << 12) | (u16::from(m.is_castle()) << 15)
}

pub fn unpack_move(pos: &VariantPosition, packed: u16) -> Option<Move> {
    pos.legal_moves()
        .into_iter()
        .find(|m| pack_move(m) == packed)
}

fn ordered_moves(pos: &VariantPosition) -> MoveList {
    let mut moves = pos.legal_moves();
    moves.sort_unstable_by_key(order_key);
    moves
}

pub fn coded_move(pos: &VariantPosition, byte: u8) -> Option<Move> {
    numbered::numbered_move(pos, byte)
}

fn order_key(m: &Move) -> (u8, u8, u8) {
    let from = m.from().map_or(64, u8::from);
    let promotion = m.promotion().map_or(0, |role| role as u8);
    (from, u8::from(m.to()), promotion)
}

pub fn encode_line(start: &VariantPosition, moves: &[Move]) -> Option<Vec<u8>> {
    let mut pos = start.clone();
    let mut code = Vec::with_capacity(moves.len());
    for m in moves {
        let index = numbered::number_of(&pos, m)?;
        code.push(u8::try_from(index).ok()?);
        pos.play_unchecked(*m);
    }
    Some(code)
}

pub fn walk_line(
    start: &VariantPosition,
    code: &[u8],
    mut visit: impl FnMut(&VariantPosition, &Move) -> bool,
) -> bool {
    let mut pos = start.clone();
    for &byte in code {
        let Some(m) = coded_move(&pos, byte) else {
            return false;
        };
        if !visit(&pos, &m) {
            return true;
        }
        pos.play_unchecked(m);
    }
    true
}

pub fn decode_line(start: &VariantPosition, code: &[u8]) -> Option<Vec<Move>> {
    let mut moves = Vec::with_capacity(code.len());
    walk_line(start, code, |_, m| {
        moves.push(*m);
        true
    })
    .then_some(moves)
}

pub fn fold_name(name: &str) -> String {
    let mut folded = String::with_capacity(name.len());
    for word in name
        .split(|c: char| !c.is_alphanumeric())
        .filter(|word| !word.is_empty())
    {
        if !folded.is_empty() {
            folded.push(' ');
        }
        folded.extend(word.chars().flat_map(char::to_lowercase));
    }
    folded
}

impl GameResult {
    pub fn score(self) -> Option<i8> {
        match self {
            GameResult::WhiteWins => Some(1),
            GameResult::Draw => Some(0),
            GameResult::BlackWins => Some(-1),
            GameResult::Unknown => None,
        }
    }

    pub fn from_score(score: Option<i64>) -> GameResult {
        match score {
            Some(1) => GameResult::WhiteWins,
            Some(0) => GameResult::Draw,
            Some(-1) => GameResult::BlackWins,
            _ => GameResult::Unknown,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Unusable {
    Variant,
    Start,
    Move,
    TooLong,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Stored {
    pub event: Option<String>,
    pub site: Option<String>,
    pub date: Option<String>,
    pub year: Option<i32>,
    pub month: Option<u8>,
    pub round: Option<String>,
    pub white: String,
    pub black: String,
    pub white_elo: Option<u16>,
    pub black_elo: Option<u16>,
    pub outcome: GameResult,
    pub eco: Option<String>,
    pub opening: Option<String>,
    pub fen: Option<String>,
    pub plies: usize,
    pub moves: Vec<u8>,
    pub extra: Option<Vec<u8>>,
}

fn known(game: &Game, name: &str) -> Option<String> {
    game.header(name)
        .map(str::trim)
        .filter(|value| !value.chars().all(|c| matches!(c, '?' | '-' | '.')))
        .map(str::to_string)
}

fn elo(game: &Game, name: &str) -> Option<u16> {
    game.header(name)?
        .trim()
        .parse::<u16>()
        .ok()
        .filter(|&elo| (1..=4000).contains(&elo))
}

pub fn date_parts(date: &str) -> (Option<i32>, Option<u8>) {
    let mut parts = date.split(['.', '-', '/']);
    let year = parts
        .next()
        .and_then(|year| year.parse::<i32>().ok())
        .filter(|year| (1000..=9999).contains(year));
    let month = year.and(
        parts
            .next()
            .and_then(|month| month.parse::<u8>().ok())
            .filter(|month| (1..=12).contains(month)),
    );
    (year, month)
}

fn is_plain(game: &Game) -> bool {
    game.headers
        .iter()
        .all(|(name, _)| KEPT_HEADERS.contains(&name.as_str()))
        && game.comments.is_none()
        && game.nodes.iter().enumerate().all(|(id, node)| {
            node.comments.is_none()
                && node.starting_comments.is_none()
                && node.nags.is_none()
                && game.children(id).nth(1).is_none()
        })
}

pub fn store(game: &Game) -> Result<Stored, Unusable> {
    if rules::pgn_variant(game.header("Variant")) != Some(Variant::Chess) {
        return Err(Unusable::Variant);
    }
    let Some(start) = position::starting_position(game) else {
        return Err(Unusable::Start);
    };
    let mut pos = start.clone();
    let mut moves = Vec::new();
    for node in game.main_line() {
        if moves.len() >= MAX_PLIES {
            return Err(Unusable::TooLong);
        }
        let Some(m) = rules::parse_san(&pos, game.node(node).san.as_str()) else {
            return Err(Unusable::Move);
        };
        pos.play_unchecked(m);
        moves.push(m);
    }
    let code = encode_line(&start, &moves).ok_or(Unusable::Move)?;
    let fen = known(game, "FEN");
    let date = known(game, "Date").or_else(|| known(game, "UTCDate"));
    let (year, month) = date.as_deref().map_or((None, None), date_parts);
    let mut stored = Stored {
        event: known(game, "Event"),
        site: known(game, "Site"),
        year,
        month,
        date,
        round: known(game, "Round"),
        white: known(game, "White").unwrap_or_default(),
        black: known(game, "Black").unwrap_or_default(),
        white_elo: elo(game, "WhiteElo"),
        black_elo: elo(game, "BlackElo"),
        outcome: game
            .header("Result")
            .map_or(GameResult::Unknown, GameResult::parse),
        eco: known(game, "ECO"),
        opening: known(game, "Opening"),
        extra: None,
        fen,
        plies: moves.len(),
        moves: code,
    };
    if stored.fen.is_some() || !is_plain(game) {
        let sans = sans_of(&start, &moves);
        stored.extra = Some(match notes::pack(game, &stored, &sans) {
            Some(packed) => packed,
            None => {
                let mut text = vec![EXTRA_TEXT];
                text.extend_from_slice(pgn::make_pgn(game).as_bytes());
                text
            }
        });
    }
    Ok(stored)
}

fn sans_of(start: &VariantPosition, moves: &[Move]) -> Vec<String> {
    let mut pos = start.clone();
    moves
        .iter()
        .map(|m| rules::san_and_play(&mut pos, *m))
        .collect()
}

fn with_players(text: String, stored: &Stored) -> String {
    let Some(mut game) = pgn::parse_pgn(&text).into_iter().next() else {
        return text;
    };
    let names = ["White", "Black"].map(|side| (side, notes::column(stored, side)));
    if names
        .iter()
        .all(|(side, name)| game.header(side) == name.as_deref())
    {
        return text;
    }
    for (side, name) in names {
        game.put_header(side, name.unwrap_or_default());
    }
    pgn::make_pgn(&game)
}

pub fn start_of(fen: Option<&str>) -> Option<VariantPosition> {
    match fen {
        Some(fen) => rules::standard_from_fen(fen),
        None => Some(rules::default_position(Variant::Chess)),
    }
}

pub fn header_of(extra: Option<&[u8]>, name: &str) -> Option<String> {
    header_in(extra, name, None)
}

pub fn stored_header(stored: &Stored, name: &str) -> Option<String> {
    header_in(stored.extra.as_deref(), name, Some(stored))
}

fn header_in(extra: Option<&[u8]>, name: &str, stored: Option<&Stored>) -> Option<String> {
    match extra?.split_first()? {
        (&(EXTRA_NOTES | EXTRA_SHORT_NOTES), _) => notes::header(extra?, name, stored),
        (&EXTRA_TEXT, text) => {
            let text = std::str::from_utf8(text).ok()?;
            let start = format!("[{name} \"");
            text.lines()
                .map(str::trim)
                .take_while(|line| line.is_empty() || line.starts_with('['))
                .find_map(|line| line.strip_prefix(start.as_str())?.strip_suffix("\"]"))
                .map(str::to_string)
        }
        _ => None,
    }
}

pub fn pgn_of(stored: &Stored) -> Option<String> {
    let extra = stored.extra.as_deref();
    if let Some((&EXTRA_TEXT, text)) = extra.and_then(<[u8]>::split_first) {
        let text = String::from_utf8(text.to_vec()).ok()?;
        return Some(with_players(text, stored));
    }
    Some(pgn::make_pgn(&written(stored)?))
}

pub fn game_of(stored: &Stored) -> Option<Game> {
    let extra = stored.extra.as_deref();
    if let Some((&EXTRA_TEXT, text)) = extra.and_then(<[u8]>::split_first) {
        let text = String::from_utf8(text.to_vec()).ok()?;
        return pgn::parse_pgn(&with_players(text, stored))
            .into_iter()
            .next();
    }
    written(stored)
}

fn written(stored: &Stored) -> Option<Game> {
    let extra = stored.extra.as_deref();
    let start = start_of(stored.fen.as_deref())?;
    let sans = sans_of(&start, &decode_line(&start, &stored.moves)?);
    let game = match extra {
        Some(notes) => notes::unpack(notes, stored, &sans)?,
        None => {
            let mut game = Game::empty();
            for name in KEPT_HEADERS {
                if let Some(value) = notes::column(stored, name) {
                    game.put_header(name, value);
                }
            }
            let mut parent = 0;
            for san in &sans {
                parent = game.add_move(parent, pgn::PgnNode::with(san, None, None, None));
            }
            game
        }
    };
    Some(game)
}

#[cfg(test)]
mod tests {
    use super::*;
    use kchess_testkit::random;

    fn game(text: &str) -> Game {
        pgn::parse_pgn(text).remove(0)
    }

    #[test]
    fn the_start_positions_key_is_polyglots() {
        let start = rules::default_position(Variant::Chess);
        assert_eq!(position_key(&start), 0x463b96181691fc9c);
    }

    #[test]
    fn transpositions_share_a_key_and_a_dead_en_passant_square_is_ignored() {
        let after = |sans: &[&str]| {
            let mut pos = rules::default_position(Variant::Chess);
            for san in sans {
                let m = rules::parse_san(&pos, san).unwrap();
                pos.play_unchecked(m);
            }
            position_key(&pos)
        };
        assert_eq!(
            after(&["e4", "e5", "Nf3", "Nc6"]),
            after(&["Nf3", "Nc6", "e4", "e5"])
        );
        assert_eq!(after(&["Nf3", "Nf6", "e4"]), after(&["e4", "Nf6", "Nf3"]));
        assert_ne!(after(&["e4"]), after(&["e3"]));
    }

    #[test]
    fn packed_moves_unpack_in_their_position() {
        let pos =
            rules::standard_from_fen("r3k2r/pPpp1ppp/8/8/8/8/PPPP1PPP/R3K2R w KQkq - 0 1").unwrap();
        for m in pos.legal_moves() {
            assert_eq!(unpack_move(&pos, pack_move(&m)), Some(m));
        }
    }

    #[test]
    fn a_damaged_code_is_refused_not_misread() {
        let start = rules::default_position(Variant::Chess);
        assert_eq!(decode_line(&start, &[255]), None);
        assert_eq!(decode_line(&start, &[]), Some(Vec::new()));
    }

    #[test]
    fn a_plain_game_is_stored_without_its_text_and_written_again() {
        let text = "[Event \"Tata Steel\"]\n[Site \"Wijk aan Zee\"]\n[Date \"2024.01.20\"]\n\
            [Round \"7\"]\n[White \"Carlsen, Magnus\"]\n[Black \"Gukesh D\"]\n[Result \"1-0\"]\n\
            [WhiteElo \"2830\"]\n[BlackElo \"2725\"]\n[ECO \"C65\"]\n\n\
            1. e4 e5 2. Nf3 Nc6 3. Bb5 Nf6 4. O-O 1-0\n";
        let stored = store(&game(text)).unwrap();
        assert_eq!(stored.extra, None);
        assert_eq!((stored.year, stored.month), (Some(2024), Some(1)));
        assert_eq!(stored.white_elo, Some(2830));
        assert_eq!(stored.outcome, GameResult::WhiteWins);
        assert_eq!(stored.plies, 7);
        assert_eq!(pgn_of(&stored).unwrap(), pgn::make_pgn(&game(text)));
    }

    #[test]
    fn a_header_the_columns_do_not_hold_is_read_from_notes_or_text() {
        let packed = store(&game(BROADCAST)).unwrap();
        assert_eq!(
            packed.extra.as_deref().unwrap().first(),
            Some(&EXTRA_SHORT_NOTES)
        );
        assert_eq!(
            header_of(packed.extra.as_deref(), "TimeControl").as_deref(),
            Some("90+30")
        );
        assert_eq!(header_of(packed.extra.as_deref(), "Annotator"), None);
        let text = "[White \"A\"]\n[Black \"B\"]\n[Result \"*\"]\n[TimeControl \"180+2\"]\n\n\
            1. e4 (1. d4) e5 *\n";
        let kept = store(&game(text)).unwrap();
        assert_eq!(kept.extra.as_deref().unwrap().first(), Some(&EXTRA_TEXT));
        assert_eq!(
            header_of(kept.extra.as_deref(), "TimeControl").as_deref(),
            Some("180+2")
        );
        assert_eq!(header_of(None, "TimeControl"), None);
    }

    #[test]
    fn a_header_after_one_sharing_a_columns_start_is_found() {
        let text = "[Event \"Rated blitz game\"]\n[Date \"2026.11.01\"]\n[White \"A\"]\n\
            [Black \"B\"]\n[Result \"1-0\"]\n[UTCDate \"2026.11.01\"]\n[UTCTime \"10:00:00\"]\n\
            [TimeControl \"180+2\"]\n\n1. e4 { [%clk 0:03:00] } 1-0\n";
        let stored = store(&game(text)).unwrap();
        assert_eq!(
            stored.extra.as_deref().unwrap().first(),
            Some(&EXTRA_SHORT_NOTES)
        );
        let extra = stored.extra.as_deref();
        assert_eq!(header_of(extra, "TimeControl").as_deref(), Some("180+2"));
        assert_eq!(header_of(extra, "UTCTime").as_deref(), Some("10:00:00"));
        assert_eq!(header_of(extra, "UTCDate"), None, "it needs the columns");
        assert_eq!(
            stored_header(&stored, "UTCDate").as_deref(),
            Some("2026.11.01")
        );
        assert_eq!(
            stored_header(&stored, "TimeControl").as_deref(),
            Some("180+2")
        );
    }

    #[test]
    fn a_game_dated_only_by_its_utc_date_has_that_date() {
        for day in ["", "[Date \"????.??.??\"]\n"] {
            let text = format!(
                "[Event \"Rated Blitz game\"]\n{day}[White \"A\"]\n[Black \"B\"]\n[Result \"1-0\"]\n\
                 [UTCDate \"2014.06.30\"]\n[UTCTime \"22:00:11\"]\n\n1. e4 1-0\n"
            );
            let original = game(&text);
            let stored = store(&original).unwrap();
            assert_eq!(stored.date.as_deref(), Some("2014.06.30"));
            assert_eq!((stored.year, stored.month), (Some(2014), Some(6)));
            assert_eq!(
                stored.extra.as_deref().unwrap().first(),
                Some(&EXTRA_SHORT_NOTES)
            );
            assert_eq!(pgn_of(&stored).unwrap(), pgn::make_pgn(&original));
        }
    }

    #[test]
    fn a_game_with_variations_keeps_its_text() {
        let text = "[White \"A\"]\n[Black \"B\"]\n[Result \"*\"]\n[Annotator \"Me\"]\n\n\
            1. e4 { best by test } e5 (1... c5 2. Nf3) 2. Nf3 $1 *\n";
        let stored = store(&game(text)).unwrap();
        let extra = stored.extra.as_deref().unwrap();
        assert_eq!(extra.first(), Some(&EXTRA_TEXT));
        assert_eq!(pgn_of(&stored).unwrap(), pgn::make_pgn(&game(text)));
        assert_eq!(stored.plies, 3);
    }

    const BROADCAST: &str = "[Event \"South Island Chess Championships 2026\"]\n\
        [Site \"https://lichess.org/broadcast/2026-nz-south-island-championship/round-4/6W8sy3kg/gET308sb\"]\n\
        [Date \"2026.09.29\"]\n[Round \"04\"]\n[White \"Wang, Justin Zhide\"]\n\
        [Black \"Mohammadi, Arvin\"]\n[Result \"1/2-1/2\"]\n[WhiteElo \"2103\"]\n\
        [WhiteTitle \"CM\"]\n[WhiteFideId \"4312830\"]\n[BlackElo \"1996\"]\n\
        [BlackFideId \"12528617\"]\n[TimeControl \"90+30\"]\n[Board \"1\"]\n\
        [Variant \"Standard\"]\n[ECO \"B23\"]\n[Opening \"Sicilian Defense: Closed\"]\n\
        [UTCDate \"2026.09.29\"]\n[UTCTime \"00:34:40\"]\n\
        [BroadcastName \"2026 NZ South Island Championship\"]\n\
        [BroadcastURL \"https://lichess.org/broadcast/2026-nz-south-island-championship/round-4/6W8sy3kg\"]\n\
        [GameURL \"https://lichess.org/broadcast/2026-nz-south-island-championship/round-4/6W8sy3kg/gET308sb\"]\n\n\
        1. e4 { [%eval 0.18] [%clk 1:30:58] } 1... c5 { [%eval 0.32] [%clk 1:30:35] } \
        2. Nc3 { [%eval 0.19] [%clk 1:31:18] } 2... a6 { [%eval 0.32] [%clk 1:30:33] } \
        3. g3 { [%eval -0.18] [%clk 0:00:05.3] } 3... b5 { [%eval #-3] [%clk 1:30:57] } \
        4. Bg2 { [%eval 0.27] } { Inaccuracy. Qe5 was best. } { [%clk 1:32:08] } \
        4... Bb7?! $13 { [%eval -0.0] [%clk 1:31:21] } 5. Nge2 { [%clk 1:32:35] [%eval 0.25] } \
        { A comment of its own } 5... e6 { [%clk 1:30:30] } 1/2-1/2\n";

    const BROADCAST_AS_FIRST_PACKED: &str = "0116010002000300040005000600070008000c0102434d0e01073433313238333009000f0108\
        313235323836313710010539302b3330110101311201085374616e646172640a000b0013040a0014\
        010830303a33343a343015012132303236204e5a20536f7574682049736c616e64204368616d7069\
        6f6e7368697016035000170359000011a40290d502118404d8d30211b402a0011184040f119c0285\
        d602031129c001020302b4030019496e61636375726163792e205165352077617320626573742e03\
        98d9020502060d1b5b256576616c202d302e305d205b25636c6b20313a33313a32315d020204d801\
        940300144120636f6d6d656e74206f6620697473206f776e31d701";

    #[test]
    fn notes_an_earlier_release_packed_read_back_exactly() {
        let original = game(BROADCAST);
        let mut stored = store(&original).unwrap();
        let earlier: Vec<u8> = (0..BROADCAST_AS_FIRST_PACKED.len())
            .step_by(2)
            .map(|at| u8::from_str_radix(&BROADCAST_AS_FIRST_PACKED[at..at + 2], 16).unwrap())
            .collect();
        assert_eq!(earlier.first(), Some(&EXTRA_NOTES));
        assert!(stored.extra.as_deref().unwrap().len() < earlier.len());
        stored.extra = Some(earlier);
        assert_eq!(pgn_of(&stored).unwrap(), pgn::make_pgn(&original));
        assert_eq!(
            stored_header(&stored, "TimeControl").as_deref(),
            Some("90+30")
        );
    }

    #[test]
    fn moves_without_notes_take_no_room() {
        let headers = "[Event \"Rated Blitz game\"]\n[White \"A\"]\n[Black \"B\"]\n\
            [Result \"1-0\"]\n[UTCDate \"2014.06.30\"]\n[TimeControl \"180+0\"]\n\n";
        let short = store(&game(&format!(
            "{headers}1. e4 {{ [%clk 0:03:00] }} e5 1-0\n"
        )))
        .unwrap();
        let text =
            format!("{headers}1. e4 {{ [%clk 0:03:00] }} e5 2. Nf3 Nc6 3. Bb5 a6 4. Ba4 1-0\n");
        let long = store(&game(&text)).unwrap();
        assert_eq!(long.extra, short.extra);
        assert_eq!(pgn_of(&long).unwrap(), pgn::make_pgn(&game(&text)));
    }

    #[test]
    fn a_broadcast_game_is_kept_in_its_notes_exactly() {
        let original = game(BROADCAST);
        let stored = store(&original).unwrap();
        let extra = stored.extra.as_deref().unwrap();
        assert_eq!(extra.first(), Some(&EXTRA_SHORT_NOTES));
        let text = pgn::make_pgn(&original);
        assert_eq!(pgn_of(&stored).unwrap(), text);
        assert!(
            extra.len() * 4 < text.len(),
            "{} of {}",
            extra.len(),
            text.len()
        );
    }

    #[test]
    fn a_set_up_game_with_comments_is_kept_in_its_notes() {
        let text = "[SetUp \"1\"]\n[FEN \"4k3/8/8/8/8/8/4P3/4K3 b - - 0 7\"]\n\n\
            { Black to move } 7... Kd7 { [%clk 0:01:00] } 8. e4 $1 *\n";
        let stored = store(&game(text)).unwrap();
        assert_eq!(
            stored.extra.as_deref().unwrap().first(),
            Some(&EXTRA_SHORT_NOTES)
        );
        assert_eq!(pgn_of(&stored).unwrap(), pgn::make_pgn(&game(text)));
    }

    #[test]
    fn a_damaged_note_is_refused_not_misread() {
        let mut stored = store(&game(BROADCAST)).unwrap();
        let extra = stored.extra.as_mut().unwrap();
        extra.truncate(extra.len() / 2);
        assert_eq!(pgn_of(&stored), None);
        stored.extra = Some(vec![EXTRA_SHORT_NOTES, 200, 200, 200]);
        assert_eq!(pgn_of(&stored), None);
        stored.extra = Some(vec![9]);
        assert_eq!(pgn_of(&stored), None);
    }

    #[test]
    fn random_annotated_games_read_back_exactly() {
        random::check(300, |rng| {
            let mut pos = rules::default_position(Variant::Chess);
            let mut text = String::from("[White \"A\"]\n[Black \"B\"]\n[Result \"*\"]\n");
            if rng.below(2) == 0 {
                text.push_str("[GameURL \"https://example.org/game/abcdef\"]\n");
                text.push_str("[Site \"https://example.org/game/abcdef/x\"]\n");
            }
            text.push('\n');
            if rng.below(4) == 0 {
                text.push_str("{ before } ");
            }
            for ply in 0..rng.below(80) {
                let legal = pos.legal_moves();
                let Some(m) = rng.pick(&legal).copied() else {
                    break;
                };
                if ply % 2 == 0 {
                    text.push_str(&format!("{}. ", ply / 2 + 1));
                }
                text.push_str(&rules::san_and_play(&mut pos, m));
                if rng.below(6) == 0 {
                    text.push_str(&format!(" ${}", rng.below(140)));
                }
                let eval = match rng.below(5) {
                    0 => format!("#{}", rng.below(20) as i64 - 10),
                    1 => format!("{}", rng.below(30) as i64 - 15),
                    _ => format!("{}.{:02}", rng.below(9) as i64 - 4, rng.below(100)),
                };
                let clock = format!(
                    "{}:{:02}:{:02}{}",
                    rng.below(3),
                    rng.below(60),
                    rng.below(60),
                    if rng.below(4) == 0 { ".7" } else { "" }
                );
                match rng.below(7) {
                    0 => text.push_str(&format!(" {{ [%eval {eval}] [%clk {clock}] }}")),
                    1 => text.push_str(&format!(" {{ [%clk {clock}] }}")),
                    2 => text.push_str(&format!(" {{ [%eval {eval}] }}")),
                    3 => text.push_str(&format!(" {{ [%clk {clock}] [%eval {eval}] }}")),
                    4 => text.push_str(&format!(" {{ [%eval {eval}] }} {{ Note {ply} }}")),
                    _ => {}
                }
                text.push(' ');
            }
            text.push_str("*\n");
            let original = game(&text);
            let stored = store(&original).unwrap();
            assert_eq!(pgn_of(&stored).unwrap(), pgn::make_pgn(&original), "{text}");
        });
    }

    #[test]
    fn a_set_up_start_is_kept_with_its_fen() {
        let fen = "4k3/8/8/8/8/8/4P3/4K3 w - - 0 1";
        let text = format!("[SetUp \"1\"]\n[FEN \"{fen}\"]\n\n1. e4 Kd7 *\n");
        let stored = store(&game(&text)).unwrap();
        assert_eq!(stored.fen.as_deref(), Some(fen));
        let start = start_of(stored.fen.as_deref()).unwrap();
        assert_eq!(decode_line(&start, &stored.moves).unwrap().len(), 2);
    }

    #[test]
    fn unusable_games_say_why() {
        assert_eq!(
            store(&game("[Variant \"Atomic\"]\n\n1. e4 *\n")).unwrap_err(),
            Unusable::Variant
        );
        assert_eq!(
            store(&game("1. e4 e5 2. Ke3 *\n")).unwrap_err(),
            Unusable::Move
        );
        assert_eq!(
            store(&game("[FEN \"8/8/8/8/8/8/8/8 w - - 0 1\"]\n\n*\n")).unwrap_err(),
            Unusable::Start
        );
    }

    #[test]
    fn unknown_headers_are_not_kept_as_values() {
        let stored = store(&game(
            "[Event \"?\"]\n[Date \"????.??.??\"]\n[WhiteElo \"-\"]\n\n*\n",
        ))
        .unwrap();
        assert_eq!(
            (stored.event, stored.date, stored.white_elo),
            (None, None, None)
        );
    }
}
