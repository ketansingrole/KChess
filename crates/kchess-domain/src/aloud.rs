use shakmaty::san::{San, SanPlus, Suffix};
use shakmaty::{CastlingSide, Role, Square};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SaidMove {
    pub action: SaidAction,
    pub ending: Option<SaidEnding>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SaidEnding {
    Check,
    Checkmate,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SaidAction {
    CastlesKingside,
    CastlesQueenside,
    Drops {
        role: Role,
        to: Square,
    },
    Moves {
        role: Role,
        from: Option<String>,
        captures: bool,
        to: Square,
        promotion: Option<Role>,
    },
}

pub fn said_move(san: &str) -> Option<SaidMove> {
    let parsed = SanPlus::from_ascii(san.as_bytes()).ok()?;
    let action = match parsed.san {
        San::Castle(CastlingSide::KingSide) => SaidAction::CastlesKingside,
        San::Castle(CastlingSide::QueenSide) => SaidAction::CastlesQueenside,
        San::Put { role, to } => SaidAction::Drops { role, to },
        San::Normal {
            role,
            file,
            rank,
            capture,
            to,
            promotion,
        } => {
            let from: String = file
                .map(|file| file.upper_char())
                .into_iter()
                .chain(rank.map(|rank| rank.char()))
                .collect();
            SaidAction::Moves {
                role,
                from: (!from.is_empty()).then_some(from),
                captures: capture,
                to,
                promotion,
            }
        }
        San::Null => return None,
    };
    let ending = parsed.suffix.map(|suffix| match suffix {
        Suffix::Check => SaidEnding::Check,
        Suffix::Checkmate => SaidEnding::Checkmate,
    });
    Some(SaidMove { action, ending })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn moves(role: Role, from: Option<&str>, captures: bool, to: Square) -> SaidAction {
        SaidAction::Moves {
            role,
            from: from.map(str::to_string),
            captures,
            to,
            promotion: None,
        }
    }

    #[test]
    fn a_move_is_read_from_its_notation() {
        let action = |san: &str| said_move(san).expect(san).action;
        assert_eq!(action("e4"), moves(Role::Pawn, None, false, Square::E4));
        assert_eq!(
            action("axb5"),
            moves(Role::Pawn, Some("A"), true, Square::B5)
        );
        assert_eq!(
            action("Nbd7"),
            moves(Role::Knight, Some("B"), false, Square::D7)
        );
        assert_eq!(
            action("Qh4xe1"),
            moves(Role::Queen, Some("H4"), true, Square::E1)
        );
        assert_eq!(action("O-O"), SaidAction::CastlesKingside);
        assert_eq!(action("O-O-O"), SaidAction::CastlesQueenside);
        assert_eq!(
            action("N@f3"),
            SaidAction::Drops {
                role: Role::Knight,
                to: Square::F3
            }
        );
        assert!(matches!(
            action("exd8=Q"),
            SaidAction::Moves {
                promotion: Some(Role::Queen),
                ..
            }
        ));
    }

    #[test]
    fn check_and_checkmate_are_told_apart() {
        let ending = |san: &str| said_move(san).expect(san).ending;
        assert_eq!(ending("Nf3"), None);
        assert_eq!(ending("O-O+"), Some(SaidEnding::Check));
        assert_eq!(ending("Qxf7#"), Some(SaidEnding::Checkmate));
    }

    #[test]
    fn what_is_no_move_is_not_said() {
        for text in ["", "--", "hello"] {
            assert_eq!(said_move(text), None, "{text}");
        }
    }
}
