use kchess_domain::aloud::{SaidAction, SaidEnding, said_move};
use kchess_domain::color::Color;
use kchess_domain::games::Outcome;
use kchess_domain::material::name;
use kchess_ui::text;
use shakmaty::{Role, Square};

fn square_words(square: Square) -> String {
    format!("{} {}", square.file().upper_char(), square.rank().char())
}

fn mover_words(role: Role, from: Option<&str>) -> String {
    let piece = (role != Role::Pawn).then(|| text::piece_named(name(role)).as_str());
    let from = from.map(spaced);
    [piece, from.as_deref()]
        .into_iter()
        .flatten()
        .collect::<Vec<_>>()
        .join(" ")
}

fn spaced(from: &str) -> String {
    from.chars().map(String::from).collect::<Vec<_>>().join(" ")
}

pub fn move_words(san: &str) -> Option<String> {
    let said = said_move(san)?;
    let mut parts = Vec::new();
    match said.action {
        SaidAction::CastlesKingside => parts.push(text::audio::CASTLES_KINGSIDE.to_string()),
        SaidAction::CastlesQueenside => parts.push(text::audio::CASTLES_QUEENSIDE.to_string()),
        SaidAction::Drops { role, to } => parts.push(text::audio::piece_dropped_on(
            text::piece_named(name(role)).as_str(),
            square_words(to),
        )),
        SaidAction::Moves {
            role,
            from,
            captures,
            to,
            promotion,
        } => {
            let mover = mover_words(role, from.as_deref());
            let to = square_words(to);
            parts.push(if captures {
                text::audio::piece_takes(mover, to)
            } else if mover.is_empty() {
                to
            } else {
                format!("{mover} {to}")
            });
            if let Some(role) = promotion {
                parts.push(text::audio::promotes_to(
                    text::piece_named(name(role)).as_str(),
                ));
            }
        }
    }
    parts.extend(said.ending.map(|ending| {
        match ending {
            SaidEnding::Check => text::audio::SPOKEN_CHECK,
            SaidEnding::Checkmate => text::audio::SPOKEN_CHECKMATE,
        }
        .to_string()
    }));
    Some(parts.join(", "))
}

pub fn result_words(outcome: Outcome, player: Option<Color>) -> String {
    match (outcome, player) {
        (Outcome::Draw, _) => text::audio::SPOKEN_DRAW,
        (Outcome::Wins(winner), Some(player)) if winner == player => text::audio::SPOKEN_YOU_WON,
        (Outcome::Wins(_), Some(_)) => text::audio::SPOKEN_YOU_LOST,
        (Outcome::Wins(Color::White), None) => text::audio::SPOKEN_WHITE_WON,
        (Outcome::Wins(Color::Black), None) => text::audio::SPOKEN_BLACK_WON,
    }
    .to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_move_is_said_in_words() {
        for (san, words) in [
            ("e4", "E 4"),
            ("axb5", "A takes B 5"),
            ("Nf3", "knight F 3"),
            ("Nxf3+", "knight takes F 3, check"),
            ("Nbd7", "knight B D 7"),
            ("Qh4xe1#", "queen H 4 takes E 1, checkmate"),
            ("O-O", "castles kingside"),
            ("O-O-O+", "castles queenside, check"),
            ("e8=Q", "E 8, promotes to queen"),
            ("N@f3", "knight dropped on F 3"),
        ] {
            assert_eq!(move_words(san).as_deref(), Some(words), "{san}");
        }
        assert_eq!(move_words(""), None);
    }

    #[test]
    fn a_result_is_said_as_the_player_saw_it() {
        let white = Outcome::Wins(Color::White);
        assert_eq!(result_words(white, Some(Color::White)), "You won");
        assert_eq!(result_words(white, Some(Color::Black)), "You lost");
        assert_eq!(result_words(white, None), "White won");
        assert_eq!(result_words(Outcome::Draw, Some(Color::Black)), "Draw");
    }
}
