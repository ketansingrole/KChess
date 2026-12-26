#![cfg_attr(not(test), deny(clippy::indexing_slicing))]

use crate::{js, rules};

fn number_of(token: Option<&str>) -> f64 {
    token.map_or(f64::NAN, js::string_to_number)
}

#[derive(Debug, Clone, PartialEq)]
pub struct InfoLine {
    pub rank: f64,
    pub depth: f64,
    pub cp: Option<f64>,
    pub mate: Option<f64>,
    pub pv: Vec<String>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Info {
    pub line: InfoLine,
    pub nps: Option<f64>,
}

fn cannot_start_with_info(text: &str) -> bool {
    !text.starts_with("info") && !matches!(text.chars().next(), Some(' ' | '\t' | '\n' | '\r'))
}

pub fn parse_info(text: &str, white_to_move: bool) -> Option<Info> {
    if cannot_start_with_info(text) {
        return None;
    }
    let trimmed = js::trim(text);
    let tokens: Vec<&str> = trimmed
        .split(js::is_space)
        .filter(|token| !token.is_empty())
        .collect();
    if tokens.first() != Some(&"info") {
        return None;
    }
    let mut depth: Option<f64> = None;
    let mut rank = 1.0;
    let mut cp: Option<f64> = None;
    let mut mate: Option<f64> = None;
    let mut nps: Option<f64> = None;
    let mut pv: Option<Vec<&str>> = None;
    let mut rest = tokens.get(1..).unwrap_or_default();
    while let [token, tail @ ..] = rest {
        let value = tail.first().copied();
        let values_after_key = match *token {
            "depth" => {
                depth = Some(number_of(value));
                1
            }
            "multipv" => {
                rank = number_of(value);
                1
            }
            "nps" => {
                nps = Some(number_of(value));
                1
            }
            "score" => {
                let amount = number_of(tail.get(1).copied());
                match value {
                    Some("cp") => cp = Some(amount),
                    Some("mate") => mate = Some(amount),
                    _ => {}
                }
                if matches!(tail.get(2).copied(), Some("lowerbound" | "upperbound")) {
                    return None;
                }
                2
            }
            "pv" => {
                pv = Some(
                    tail.iter()
                        .copied()
                        .filter(|move_| rules::is_uci_move(move_))
                        .collect(),
                );
                break;
            }
            "string" => return None,
            "wdl" => 3,
            _ => 1,
        };
        rest = tail.get(values_after_key..).unwrap_or_default();
    }
    let depth = depth.filter(|d| d.is_finite())?;
    let pv = pv.filter(|moves| !moves.is_empty())?;
    if cp.is_none() && mate.is_none() {
        return None;
    }
    let white = |score: f64| if white_to_move { score } else { -score };
    let (cp, mate) = match mate.filter(|m| m.is_finite()) {
        Some(mate) => (None, Some(white(mate))),
        None => (Some(white(cp.filter(|c| c.is_finite())?)), None),
    };
    Some(Info {
        line: InfoLine {
            rank,
            depth,
            cp,
            mate,
            pv: pv.into_iter().map(str::to_string).collect(),
        },
        nps: nps.filter(|n| n.is_finite()),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_pv_inside_a_string_is_not_read() {
        assert!(parse_info("info depth 9 score cp 50 string x pv e2e4", true).is_none());
    }

    #[test]
    fn wdl_takes_three_values() {
        let line = parse_info("info depth 9 score cp 50 wdl 0 depth 4 pv e2e4", true).unwrap();
        assert_eq!(line.line.depth, 9.0);
    }

    #[test]
    fn variant_lines_keep_their_drops_and_king_promotions() {
        let line = parse_info("info depth 9 score cp 50 pv b1c3 d5e6 P@b4 e7e8k", true).unwrap();
        assert_eq!(line.line.pv, ["b1c3", "d5e6", "P@b4", "e7e8k"]);
        let line = parse_info("info depth 9 score cp 50 pv e2e4 K@e5 p@e4", true).unwrap();
        assert_eq!(line.line.pv, ["e2e4"]);
        let line = parse_info("info depth 9 score cp 5 pv e7e8k zzzzk e7e8qk", true).unwrap();
        assert_eq!(line.line.pv, ["e7e8k"]);
    }

    #[test]
    fn a_mate_turns_to_white() {
        let mate = |white_to_move| {
            parse_info("info depth 5 score mate 3 pv e2e4", white_to_move)
                .unwrap()
                .line
        };
        assert_eq!((mate(true).mate, mate(true).cp), (Some(3.0), None));
        assert_eq!(mate(false).mate, Some(-3.0));
        let cp = parse_info("info depth 5 score cp 20 pv e2e4", true).unwrap();
        assert_eq!(cp.line.cp, Some(20.0));
    }

    #[test]
    fn the_line_rank_and_speed_are_read() {
        let info = parse_info("info multipv 2 nps 1500 depth 5 score cp 20 pv e2e4", true).unwrap();
        assert_eq!(info.line.rank, 2.0);
        assert_eq!(info.nps, Some(1500.0));
        let plain = parse_info("info depth 5 score cp 20 pv e2e4", true).unwrap();
        assert_eq!((plain.line.rank, plain.nps), (1.0, None));
    }

    #[test]
    fn a_key_takes_its_value_and_a_score_may_come_first() {
        let info = parse_info("info currmove depth depth 5 score cp 20 pv e2e4", true).unwrap();
        assert_eq!(info.line.depth, 5.0);
        let info = parse_info("info score cp 20 depth 5 pv e2e4", true).unwrap();
        assert_eq!(info.line.cp, Some(20.0));
        let info = parse_info("info wdl 1 2 depth depth 5 score cp 20 pv e2e4", true).unwrap();
        assert_eq!(info.line.depth, 5.0);
        let info = parse_info("info depth 5 score cp 20 currmove e7e5 pv e2e4", true).unwrap();
        assert_eq!(info.line.pv, ["e2e4"]);
    }

    #[test]
    fn a_bound_score_is_provisional() {
        assert!(parse_info("info depth 5 score cp 20 lowerbound pv e2e4", true).is_none());
        assert!(parse_info("info depth 5 score cp 20 upperbound pv e2e4", true).is_none());
    }
}
