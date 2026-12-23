use super::analysis_tree::MOVE_GLYPHS;
use crate::said::{self, Said};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind {
    Position,
    Remark,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Symbol {
    pub nag: u32,
    after_black: u32,
    pub sign: &'static str,
    pub label: Said,
    kind: Kind,
}

const fn position(nag: u32, sign: &'static str, label: Said) -> Symbol {
    Symbol {
        nag,
        after_black: nag,
        sign,
        label,
        kind: Kind::Position,
    }
}

const fn remark(nag: u32, after_black: u32, sign: &'static str, label: Said) -> Symbol {
    Symbol {
        nag,
        after_black,
        sign,
        label,
        kind: Kind::Remark,
    }
}

static SYMBOLS: [Symbol; 18] = [
    position(10, "=", said::EQUAL_POSITION),
    position(13, "∞", said::UNCLEAR_POSITION),
    position(14, "⩲", said::WHITE_IS_SLIGHTLY_BETTER),
    position(15, "⩱", said::BLACK_IS_SLIGHTLY_BETTER),
    position(16, "±", said::WHITE_IS_BETTER),
    position(17, "∓", said::BLACK_IS_BETTER),
    position(18, "+−", said::WHITE_IS_WINNING),
    position(19, "−+", said::BLACK_IS_WINNING),
    remark(7, 7, "□", said::ONLY_MOVE),
    remark(140, 140, "∆", said::WITH_THE_IDEA),
    remark(146, 146, "N", said::NOVELTY),
    remark(40, 41, "→", said::WITH_AN_ATTACK),
    remark(36, 37, "↑", said::WITH_THE_INITIATIVE),
    remark(132, 133, "⇆", said::WITH_COUNTERPLAY),
    remark(44, 45, "=∞", said::WITH_COMPENSATION),
    remark(32, 33, "⟳", said::AHEAD_IN_DEVELOPMENT),
    remark(22, 23, "⨀", said::ZUGZWANG),
    remark(138, 139, "⊕", said::TIME_TROUBLE),
];

impl Symbol {
    fn stands_for(&self, nag: u32) -> bool {
        nag == self.nag || nag == self.after_black
    }

    pub fn is_position(&self) -> bool {
        self.kind == Kind::Position
    }
}

pub fn symbols(white_moved: bool) -> impl Iterator<Item = Symbol> {
    SYMBOLS.iter().cloned().map(move |symbol| Symbol {
        nag: if white_moved {
            symbol.nag
        } else {
            symbol.after_black
        },
        ..symbol
    })
}

pub fn symbols_in(nags: &[u32]) -> Vec<Symbol> {
    SYMBOLS
        .iter()
        .filter(|symbol| nags.iter().any(|nag| symbol.stands_for(*nag)))
        .cloned()
        .collect()
}

pub fn has_symbol(nags: &[u32], nag: u32) -> bool {
    symbols_in(nags).iter().any(|symbol| symbol.stands_for(nag))
}

pub fn toggled(nags: &[u32], nag: u32) -> Vec<u32> {
    let Some(chosen) = SYMBOLS.iter().find(|symbol| symbol.stands_for(nag)) else {
        return nags.to_vec();
    };
    let taken_off = |known: u32| {
        chosen.stands_for(known)
            || chosen.is_position()
                && SYMBOLS
                    .iter()
                    .any(|symbol| symbol.is_position() && symbol.stands_for(known))
    };
    let on = has_symbol(nags, nag);
    let mut next: Vec<u32> = nags
        .iter()
        .copied()
        .filter(|known| !taken_off(*known))
        .collect();
    if !on {
        next.push(nag);
    }
    next
}

pub fn signs(nags: &[u32]) -> String {
    let judged = MOVE_GLYPHS
        .iter()
        .find(|glyph| nags.iter().any(|nag| f64::from(*nag) == glyph.nag))
        .map(|glyph| glyph.glyph);
    let symbols: Vec<&str> = symbols_in(nags).iter().map(|symbol| symbol.sign).collect();
    let known = symbols.join(" ");
    match judged {
        Some(judged) if known.is_empty() => judged.to_string(),
        Some(judged) => format!("{judged} {known}"),
        None => known,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_position_has_one_verdict_and_any_remarks() {
        let nags = toggled(&[1], 14);
        assert_eq!(nags, [1, 14]);
        let nags = toggled(&nags, 16);
        assert_eq!(nags, [1, 16], "one verdict replaces another");
        let nags = toggled(&nags, 140);
        assert_eq!(nags, [1, 16, 140]);
        assert_eq!(toggled(&nags, 16), [1, 140], "chosen again it comes off");
        assert_eq!(signs(&nags), "! ± ∆");
        assert_eq!(signs(&[14]), "⩲");
        assert_eq!(signs(&[]), "");
    }

    #[test]
    fn a_remark_belongs_to_the_side_that_moved() {
        let attack = |white: bool| {
            symbols(white)
                .find(|symbol| symbol.sign == "→")
                .map(|symbol| symbol.nag)
        };
        assert_eq!((attack(true), attack(false)), (Some(40), Some(41)));
        assert!(has_symbol(&[41], 40), "either number shows the same sign");
        assert!(toggled(&[41], 40).is_empty());
    }

    #[test]
    fn an_unknown_number_is_left_alone() {
        assert_eq!(toggled(&[201], 201), [201]);
        assert!(symbols_in(&[201]).is_empty());
    }
}
