use super::unicode_tables::{LETTERS, NUMBERS};

fn alnum(b: u8) -> bool {
    b.is_ascii_alphanumeric()
}

fn ascii_run(s: &str, min: usize, max: usize, ok: impl Fn(u8) -> bool) -> bool {
    (min..=max).contains(&s.len()) && s.bytes().all(ok)
}

pub fn username(s: &str) -> bool {
    ascii_run(s, 2, 30, |b| alnum(b) || b == b'_' || b == b'-')
}

pub fn game_id(s: &str) -> bool {
    ascii_run(s, 8, 12, alnum) || chesscom_game_id(s)
}

pub(crate) fn chesscom_game_id(s: &str) -> bool {
    crate::chesscom::is_game_id(s)
}

pub fn chesscom_username(s: &str) -> bool {
    crate::chesscom::is_username(s)
}

pub fn game_account(s: &str) -> bool {
    username(s) || crate::chesscom::username_of(s).is_some()
}

pub fn puzzle_id(s: &str) -> bool {
    ascii_run(s, 3, 12, alnum)
}

pub fn racer_id(s: &str) -> bool {
    ascii_run(s, 3, 12, alnum)
}

pub fn local_day(s: &str) -> bool {
    crate::trainer::puzzle_progress::day_number(s).is_some()
}

pub fn puzzle_angle(s: &str) -> bool {
    ascii_run(s, 1, 60, |b| alnum(b) || b == b'_' || b == b'-')
}

pub fn lichess_id(s: &str) -> bool {
    ascii_run(s, 8, 8, alnum)
}

pub fn review_key(s: &str) -> bool {
    ascii_run(s, 16, 16, |b| {
        b.is_ascii_digit() || (b'a'..=b'f').contains(&b)
    })
}

pub fn theme_id(s: &str) -> bool {
    ascii_run(s, 1, 32, |b| {
        b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-'
    })
}

pub fn run_detail_key(s: &str) -> bool {
    ascii_run(s, 1, 30, |b| alnum(b) || b == b'_')
}

pub fn run_variant(s: &str) -> bool {
    ascii_run(s, 0, 40, |b| alnum(b) || b == b'_' || b == b'-')
}

pub fn hex_color(s: &str) -> bool {
    let Some(digits) = s.strip_prefix('#') else {
        return false;
    };
    matches!(digits.len(), 3 | 6) && digits.bytes().all(|b| b.is_ascii_hexdigit())
}

pub fn since(s: &str) -> bool {
    if !s.is_ascii() {
        return false;
    }
    let digits = |t: &str| t.bytes().all(|b| b.is_ascii_digit());
    match s.len() {
        4 => digits(s),
        7 => digits(&s[..4]) && s.as_bytes()[4] == b'-' && digits(&s[5..]),
        _ => false,
    }
}

fn castling_letter(b: u8) -> bool {
    matches!(b, b'K' | b'Q' | b'k' | b'q' | b'A'..=b'H' | b'a'..=b'h')
}

pub fn fen(s: &str) -> bool {
    let parts: Vec<&str> = s.split(' ').collect();
    if parts.len() != 4 && parts.len() != 6 {
        return false;
    }
    let ranks: Vec<&str> = parts[0].split('/').collect();
    let rank_ok = |r: &str| {
        !r.is_empty()
            && r.bytes().all(|b| {
                matches!(
                    b,
                    b'1'..=b'8'
                        | b'p'
                        | b'n'
                        | b'b'
                        | b'r'
                        | b'q'
                        | b'k'
                        | b'P'
                        | b'N'
                        | b'B'
                        | b'R'
                        | b'Q'
                        | b'K'
                )
            })
    };
    if ranks.len() != 8 || !ranks.iter().all(|r| rank_ok(r)) {
        return false;
    }
    if !matches!(parts[1], "w" | "b") {
        return false;
    }
    let castling = parts[2];
    let castling_ok = castling == "-"
        || (1..=4).contains(&castling.len()) && castling.bytes().all(castling_letter);
    let ep = parts[3].as_bytes();
    let ep_ok = parts[3] == "-"
        || (ep.len() == 2 && (b'a'..=b'h').contains(&ep[0]) && matches!(ep[1], b'3' | b'6'));
    if !castling_ok || !ep_ok {
        return false;
    }
    parts.len() == 4
        || (1..=3).contains(&parts[4].len())
            && parts[4].bytes().all(|b| b.is_ascii_digit())
            && (1..=4).contains(&parts[5].len())
            && parts[5].bytes().all(|b| b.is_ascii_digit())
}

pub fn uci_move(s: &str) -> bool {
    crate::rules::is_uci_text(s) || crate::rules::is_drop_text(s)
}

fn in_ranges(ranges: &[(char, char)], c: char) -> bool {
    ranges
        .binary_search_by(|(lo, hi)| {
            if c < *lo {
                std::cmp::Ordering::Greater
            } else if c > *hi {
                std::cmp::Ordering::Less
            } else {
                std::cmp::Ordering::Equal
            }
        })
        .is_ok()
}

pub fn arena_name(s: &str) -> bool {
    s.chars().all(|c| {
        matches!(c, ' ' | ',' | '.' | '\'' | '&' | '(' | ')' | '-')
            || in_ranges(LETTERS, c)
            || in_ranges(NUMBERS, c)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unicode_tables_match_regex_syntax() {
        fn ranges(category: char) -> Vec<(char, char)> {
            use regex_syntax::hir::{Class, HirKind};
            let hir = regex_syntax::Parser::new()
                .parse(&format!(r"\p{{{category}}}"))
                .expect("general category");
            match hir.kind() {
                HirKind::Class(Class::Unicode(set)) => {
                    set.ranges().iter().map(|r| (r.start(), r.end())).collect()
                }
                other => panic!("unexpected {other:?}"),
            }
        }
        let mut text = String::new();
        for (name, category) in [("LETTERS", 'L'), ("NUMBERS", 'N')] {
            if !text.is_empty() {
                text.push('\n');
            }
            text.push_str(&format!(
                "#[rustfmt::skip]\npub(crate) const {name}: &[(char, char)] = &[\n"
            ));
            for (lo, hi) in ranges(category) {
                text.push_str(&format!(
                    "    ('\\u{{{:x}}}', '\\u{{{:x}}}'),\n",
                    lo as u32, hi as u32
                ));
            }
            text.push_str("];\n");
        }
        let path = concat!(env!("CARGO_MANIFEST_DIR"), "/src/misc/unicode_tables.rs");
        if kchess_host::env::var_os("KCHESS_WRITE_UNICODE").is_some() {
            std::fs::write(path, &text).expect("write tables");
        }
        assert_eq!(
            std::fs::read_to_string(path)
                .expect("read tables")
                .replace("\r\n", "\n"),
            text,
            "unicode_tables.rs is stale; rerun with KCHESS_WRITE_UNICODE=1"
        );
    }

    #[test]
    fn fen_shapes() {
        let start = "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1";
        assert!(fen(start));
        assert!(fen("8/8/8/8/8/8/8/8 b - -"));
        assert!(!fen("8/8/8/8/8/8/8 w - -"));
        assert!(!fen("8/8/8/8/8/8/8/8 x - -"));
        assert!(!fen("8/8/8/8/8/8/8/8 w - - 0"));
        assert!(!fen("9/8/8/8/8/8/8/8 w - -"));
        assert!(!fen("8/8/8/8/8/8/8/8 w - e4"));
        assert!(!fen("8/8/8/8/8/8/8/8 w - - 1000 1"));
    }

    #[test]
    fn moves_and_names() {
        assert!(uci_move("e2e4") && uci_move("a7a8q") && uci_move("a7a8k"));
        assert!(!uci_move("e2e9") && !uci_move("e7e8p") && !uci_move("e2e4q1"));
        assert!(uci_move("P@e3") && uci_move("Q@h7"));
        assert!(!uci_move("K@e3") && !uci_move("p@e3") && !uci_move("P@e9"));
        assert!(arena_name("Éclair (2026) & co.") && arena_name(""));
        assert!(!arena_name("bad;name") && !arena_name("emoji 😀"));
        assert!(since("2026") && since("2026-03") && !since("26") && !since("2026-3"));
    }

    #[test]
    fn castling_and_en_passant_fields_of_a_fen() {
        let with = |castling: &str, ep: &str| fen(&format!("8/8/8/8/8/8/8/8 w {castling} {ep}"));
        for castling in ["-", "K", "KQkq", "Kq", "AHah", "bg"] {
            assert!(with(castling, "-"), "{castling}");
        }
        for castling in ["", "X", "KQkqK", "ZZ", "I", "i", "k-", "KQkq1"] {
            assert!(!with(castling, "-"), "{castling:?}");
        }
        for ep in ["-", "e3", "a6", "h3"] {
            assert!(with("-", ep), "{ep}");
        }
        for ep in ["", "e4", "i3", "e", "e33", "E3"] {
            assert!(!with("-", ep), "{ep:?}");
        }
    }

    #[test]
    fn game_ids_and_account_names() {
        assert!(game_id("AbCd1234") && game_id("AbCd1234Ef56"));
        assert!(!game_id("AbCd123") && !game_id("AbCd1234Ef567") && !game_id("AbCd-234"));
        assert!(game_id("cc-l12345") && game_id("cc-d1"));
        assert!(chesscom_game_id("cc-l12345") && !chesscom_game_id("AbCd1234"));
        assert!(chesscom_username("abc") && chesscom_username("a_b-c"));
        assert!(!chesscom_username("ab") && !chesscom_username("a b"));
    }
}
