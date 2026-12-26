use serde::{Deserialize, Serialize};
use shakmaty::Color;

use crate::squares::{FILES, file_offset, unit_number};

fn at_index(index: f64, len: usize) -> Option<usize> {
    (index.fract() == 0.0 && index >= 0.0 && (index as usize) < len).then_some(index as usize)
}

fn piece_on(board: &str, square: &str) -> Option<char> {
    let units: Vec<u16> = square.encode_utf16().collect();
    let file = file_offset(square);
    let rows: Vec<&str> = board.split('/').collect();
    let row = rows[at_index(8.0 - unit_number(units.get(1)), rows.len())?];
    let mut index: i64 = 0;
    for c in row.chars() {
        if c.is_ascii_digit() {
            index += i64::from(c as u8 - b'0');
        } else {
            let hit = file == Some(index);
            index += 1;
            if hit {
                return Some(c);
            }
        }
        if file.is_some_and(|f| index > f) {
            return None;
        }
    }
    None
}

fn expand_digits(row: &str) -> String {
    let mut out = String::new();
    for c in row.chars() {
        if c.is_ascii_digit() {
            out.extend(std::iter::repeat_n('.', usize::from(c as u8 - b'0')));
        } else {
            out.push(c);
        }
    }
    out
}

fn compress_row(row: &str) -> String {
    let mut out = String::new();
    let mut run = 0usize;
    for c in row.chars() {
        if c == '.' {
            run += 1;
            continue;
        }
        if run > 0 {
            out.push_str(&run.to_string());
            run = 0;
        }
        out.push(c);
    }
    if run > 0 {
        out.push_str(&run.to_string());
    }
    out
}

pub fn with_piece(
    board: &str,
    square: &str,
    piece: Option<(&str, &str)>,
) -> Result<String, crate::refusal::Refusal> {
    let mut rows: Vec<String> = board.split('/').map(expand_digits).collect();
    let units: Vec<u16> = square.encode_utf16().collect();
    let rank = at_index(8.0 - unit_number(units.get(1)), rows.len())
        .ok_or(crate::refusal::Refusal::NoSuchBoardRow)?;
    let letter = match piece {
        None => '.',
        Some((color, role)) => {
            let letter = crate::material::from_name(role)
                .ok_or(crate::refusal::Refusal::UnknownPieceRole)?
                .char();
            if color == "white" {
                letter.to_ascii_uppercase()
            } else {
                letter
            }
        }
    };
    let mut cells: Vec<Option<char>> = rows[rank].chars().map(Some).collect();
    if let Some(file) = file_offset(square).filter(|file| *file >= 0) {
        let file = file as usize;
        if file >= cells.len() {
            cells.resize(file + 1, None);
        }
        cells[file] = Some(letter);
    }
    rows[rank] = cells.iter().flatten().collect();
    Ok(rows
        .iter()
        .map(|row| compress_row(row))
        .collect::<Vec<_>>()
        .join("/"))
}

#[derive(
    Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema,
)]
pub struct CastlingRights {
    #[serde(rename = "K", default)]
    pub white_short: bool,
    #[serde(rename = "Q", default)]
    pub white_long: bool,
    #[serde(rename = "k", default)]
    pub black_short: bool,
    #[serde(rename = "q", default)]
    pub black_long: bool,
}

impl CastlingRights {
    const ALL: CastlingRights = CastlingRights {
        white_short: true,
        white_long: true,
        black_short: true,
        black_long: true,
    };

    pub fn has(self, letter: &str) -> bool {
        match letter {
            "K" => self.white_short,
            "Q" => self.white_long,
            "k" => self.black_short,
            "q" => self.black_long,
            _ => false,
        }
    }

    pub fn set(&mut self, letter: &str, ticked: bool) {
        match letter {
            "K" => self.white_short = ticked,
            "Q" => self.white_long = ticked,
            "k" => self.black_short = ticked,
            "q" => self.black_long = ticked,
            _ => {}
        }
    }

    fn flags(self) -> [bool; 4] {
        [
            self.white_short,
            self.white_long,
            self.black_short,
            self.black_long,
        ]
    }
}

pub fn castling_available(board: &str) -> CastlingRights {
    let side = |rank: char, king: char, rook: char| {
        let at = |file: usize, piece: char| {
            piece_on(board, &format!("{}{rank}", FILES[file])) == Some(piece)
        };
        let Some(king_file) = (1..7).find(|file| at(*file, king)) else {
            return [false, false];
        };
        [
            (king_file + 1..8).any(|file| at(file, rook)),
            (0..king_file).any(|file| at(file, rook)),
        ]
    };
    let [white_short, white_long] = side('1', 'K', 'R');
    let [black_short, black_long] = side('8', 'k', 'r');
    CastlingRights {
        white_short,
        white_long,
        black_short,
        black_long,
    }
}

pub fn en_passant_squares(board: &str, turn: Color) -> Vec<String> {
    let (pawn, rank, passed, start) = if turn == Color::White {
        ('p', '5', '6', '7')
    } else {
        ('P', '4', '3', '2')
    };
    FILES
        .iter()
        .filter(|file| {
            piece_on(board, &format!("{file}{rank}")) == Some(pawn)
                && piece_on(board, &format!("{file}{passed}")).is_none()
                && piece_on(board, &format!("{file}{start}")).is_none()
        })
        .map(|file| format!("{file}{passed}"))
        .collect()
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EditorSetup {
    pub board: String,
    pub turn: Color,
    pub castling: CastlingRights,
    pub ep: String,
}

impl EditorSetup {
    pub fn start() -> EditorSetup {
        EditorSetup {
            board: "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR".into(),
            turn: Color::White,
            castling: CastlingRights::ALL,
            ep: String::new(),
        }
    }

    pub fn from_fen(text: &str) -> Option<EditorSetup> {
        let trimmed = text.trim();
        let parsed = crate::position::fen_setup(trimmed)?;
        let fields = crate::rules::split_fen(trimmed);
        let rights = castling_letters(&parsed.board, fields.get(2).copied().unwrap_or("-"));
        let ep = fields
            .get(3)
            .copied()
            .filter(|ep| ep.ends_with(['3', '6']))
            .unwrap_or_default();
        Some(EditorSetup {
            turn: crate::color::from_name(parsed.turn)?,
            board: parsed.board,
            castling: CastlingRights {
                white_short: rights.contains('K'),
                white_long: rights.contains('Q'),
                black_short: rights.contains('k'),
                black_long: rights.contains('q'),
            },
            ep: ep.to_string(),
        })
    }

    pub fn turned_around(&self) -> EditorSetup {
        let board = self
            .board
            .split('/')
            .rev()
            .map(|row| compress_row(&expand_digits(row).chars().rev().collect::<String>()))
            .collect::<Vec<_>>()
            .join("/");
        let in_check = |color: Color| {
            shakmaty::Board::from_ascii_board_fen(board.as_bytes())
                .ok()
                .and_then(|placed| {
                    let king = placed.king_of(color)?;
                    Some(placed.attacks_to(king, !color, placed.occupied()).any())
                })
                .unwrap_or(false)
        };
        let turn = if in_check(!self.turn) {
            !self.turn
        } else {
            self.turn
        };
        EditorSetup {
            board,
            turn,
            castling: CastlingRights::ALL,
            ep: String::new(),
        }
    }

    pub fn fen(&self) -> String {
        let (board, ep) = (self.board.as_str(), self.ep.as_str());
        let rights: String = ["K", "Q", "k", "q"]
            .iter()
            .zip(castling_available(board).flags())
            .zip(self.castling.flags())
            .filter(|((_, allowed), ticked)| *allowed && *ticked)
            .map(|((right, _), _)| *right)
            .collect();
        let placement = if self.turn == Color::White { "w" } else { "b" };
        let ep = if en_passant_squares(board, self.turn).iter().any(|s| s == ep) {
            ep
        } else {
            "-"
        };
        format!(
            "{board} {placement} {} {ep} 0 1",
            if rights.is_empty() { "-" } else { &rights }
        )
    }
}

fn castling_letters(board: &str, rights: &str) -> String {
    let king_file = |rank: usize, king: char| {
        let mut file = 0;
        for c in board.split('/').nth(rank).unwrap_or_default().chars() {
            match c.to_digit(10) {
                Some(skip) => file += skip as usize,
                None if c == king => return Some(file),
                None => file += 1,
            }
        }
        None
    };
    rights
        .chars()
        .filter_map(|c| match c {
            'K' | 'Q' | 'k' | 'q' => Some(c),
            'A'..='H' | 'a'..='h' => {
                let white = c.is_ascii_uppercase();
                let king = king_file(if white { 7 } else { 0 }, if white { 'K' } else { 'k' })?;
                let file = (c.to_ascii_lowercase() as u8 - b'a') as usize;
                let short = file > king;
                Some(match (white, short) {
                    (true, true) => 'K',
                    (true, false) => 'Q',
                    (false, true) => 'k',
                    (false, false) => 'q',
                })
            }
            _ => None,
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_position_turned_around_puts_each_piece_opposite() {
        let read = EditorSetup::from_fen("1k6/8/8/8/8/8/1P6/R3K2R w - - 0 1").unwrap();
        let turned = read.turned_around();
        assert_eq!(turned.board, "R2K3R/6P1/8/8/8/8/8/6k1");
        assert_eq!(turned.fen(), "R2K3R/6P1/8/8/8/8/8/6k1 w - - 0 1");
        assert_eq!(
            turned.turned_around().fen(),
            "1k6/8/8/8/8/8/1P6/R3K2R w KQ - 0 1"
        );
        let check = EditorSetup::from_fen("4K3/8/8/8/8/8/8/R3k3 w - - 0 1").unwrap();
        assert_eq!(
            check.turned_around().fen(),
            "3k3R/8/8/8/8/8/8/3K4 b - - 0 1"
        );
        let checked = EditorSetup::from_fen("4k3/8/8/8/8/8/8/K6r w - - 0 1").unwrap();
        assert_eq!(
            checked.turned_around().fen(),
            "r6K/8/8/8/8/8/8/3k4 w - - 0 1"
        );
    }

    #[test]
    fn a_chess960_positions_castling_is_kept() {
        for pasted in [
            "bbqnnrkr/pppppppp/8/8/8/8/PPPPPPPP/BBQNNRKR w HFhf - 0 1",
            "bbqnnrkr/pppppppp/8/8/8/8/PPPPPPPP/BBQNNRKR w KQkq - 0 1",
        ] {
            let setup = EditorSetup::from_fen(pasted).expect("a position");
            assert_eq!(setup.castling, CastlingRights::ALL, "{pasted}");
            assert_eq!(
                setup.fen(),
                "bbqnnrkr/pppppppp/8/8/8/8/PPPPPPPP/BBQNNRKR w KQkq - 0 1"
            );
        }
        let setup = EditorSetup::from_fen("bbqnnrkr/pppppppp/8/8/8/8/PPPPPPPP/BBQNNRKR w F - 0 1");
        assert_eq!(
            setup.expect("a position").castling,
            CastlingRights {
                white_long: true,
                ..CastlingRights::default()
            }
        );
    }

    #[test]
    fn en_passant_is_kept_where_a_pawn_could_take() {
        let setup = EditorSetup::from_fen("4k3/8/8/3pP3/8/8/8/4K3 w - d6 0 1").expect("a position");
        assert_eq!((setup.turn, setup.ep.as_str()), (Color::White, "d6"));
        assert_eq!(setup.fen(), "4k3/8/8/3pP3/8/8/8/4K3 w - d6 0 1");
        let mut setup = EditorSetup::from_fen("4k3/8/8/8/8/8/8/4K3 b - - 0 1").expect("a position");
        assert_eq!(setup.ep, "");
        setup.ep = "e3".into();
        assert_eq!(setup.fen(), "4k3/8/8/8/8/8/8/4K3 b - - 0 1");
        let mut rights = CastlingRights::default();
        rights.set("q", true);
        rights.set("x", true);
        assert!(rights.has("q") && !rights.has("K"));
        assert_eq!(EditorSetup::from_fen("not a fen"), None);
    }

    #[test]
    fn a_fen_with_underscores_keeps_its_castling_and_en_passant() {
        let start = EditorSetup::from_fen(&crate::rules::INITIAL_FEN.replace(' ', "_"));
        assert_eq!(start, Some(EditorSetup::start()));
        let setup = EditorSetup::from_fen("4k3/8/8/3pP3/8/8/8/4K3_w_-_d6_0_1").expect("a position");
        assert_eq!(setup.ep, "d6");
        let setup = EditorSetup::from_fen("4k3/8/8/3pP3/8/8/8/4K3 w - d5 0 1").expect("a position");
        assert_eq!(setup.ep, "");
    }

    #[test]
    fn a_shredder_letter_is_short_or_long_by_the_side_of_its_king() {
        let board = "4k3/8/8/8/8/8/8/3RK2R";
        assert_eq!(castling_letters(board, "HDhd"), "KQkq");
        let board = "r3k2r/8/8/8/8/8/8/R3K2R";
        assert_eq!(castling_letters(board, "AHah"), "QKqk");
        assert_eq!(castling_letters("4k3/8/8/8/8/8/8/4K3", "E"), "Q");
        assert_eq!(castling_letters("8/8/8/8/8/8/8/8", "H"), "");
    }
}
