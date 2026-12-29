use std::collections::BTreeMap;
use std::fmt;

use serde::{Deserialize, Serialize};
use shakmaty::{Color, Piece, Role};

use crate::misc::patterns;

pub const OWN_COLOURS: &str = "own-colours";
pub const OWN_PICTURE: &str = "own-picture";

const PICTURE_PREFIX: &str = "own-";
const PICTURE_DIGITS: usize = 24;

pub fn picture_id(sha256_hex: &str) -> String {
    format!(
        "{PICTURE_PREFIX}{}",
        sha256_hex.chars().take(PICTURE_DIGITS).collect::<String>()
    )
}

pub fn is_picture(id: &str) -> bool {
    id.strip_prefix(PICTURE_PREFIX).is_some_and(|digits| {
        digits.len() == PICTURE_DIGITS
            && digits
                .bytes()
                .all(|digit| matches!(digit, b'0'..=b'9' | b'a'..=b'f'))
    })
}

crate::union!(#[doc = "What tells apart the two rows of pieces a player chooses: their colour, or whose they are."] PiecesBy {
    Color = "color",
    Side = "side",
});

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Whose {
    White,
    Black,
    Yours,
    Opponents,
}

impl Whose {
    pub fn rows(by: PiecesBy) -> [Whose; 2] {
        match by {
            PiecesBy::Color => [Whose::White, Whose::Black],
            PiecesBy::Side => [Whose::Yours, Whose::Opponents],
        }
    }

    pub fn of(by: PiecesBy, piece: Color, yours: Color) -> Whose {
        match by {
            PiecesBy::Color => piece.fold_wb(Whose::White, Whose::Black),
            PiecesBy::Side if piece == yours => Whose::Yours,
            PiecesBy::Side => Whose::Opponents,
        }
    }

    pub fn shown_as(self) -> Color {
        match self {
            Whose::White | Whose::Yours => Color::White,
            Whose::Black | Whose::Opponents => Color::Black,
        }
    }

    const fn letter(self) -> char {
        match self {
            Whose::White => 'w',
            Whose::Black => 'b',
            Whose::Yours => 'y',
            Whose::Opponents => 'o',
        }
    }

    fn from_letter(letter: char) -> Option<Whose> {
        [Whose::White, Whose::Black, Whose::Yours, Whose::Opponents]
            .into_iter()
            .find(|whose| whose.letter() == letter)
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(into = "String", try_from = "String")]
pub struct PieceChoices(BTreeMap<(Whose, Role), String>);

impl schemars::JsonSchema for PieceChoices {
    fn schema_name() -> std::borrow::Cow<'static, str> {
        "PieceChoices".into()
    }

    fn json_schema(generator: &mut schemars::SchemaGenerator) -> schemars::Schema {
        String::json_schema(generator)
    }
}

impl PieceChoices {
    pub fn chosen(&self, whose: Whose, role: Role) -> Option<&str> {
        self.0.get(&(whose, role)).map(String::as_str)
    }

    pub fn for_piece(&self, by: PiecesBy, piece: Piece, yours: Color) -> Option<&str> {
        self.chosen(Whose::of(by, piece.color, yours), piece.role)
    }

    pub fn choose(&mut self, whose: Whose, role: Role, choice: Option<String>) {
        match choice {
            Some(choice) => self.0.insert((whose, role), choice),
            None => self.0.remove(&(whose, role)),
        };
    }

    pub fn pictures(&self) -> impl Iterator<Item = &str> {
        self.0
            .values()
            .map(String::as_str)
            .filter(|choice| is_picture(choice))
    }

    fn parse(text: &str) -> Option<PieceChoices> {
        let mut choices = PieceChoices::default();
        for part in text.split(',').filter(|part| !part.is_empty()) {
            let (piece, choice) = part.split_once('=')?;
            let mut letters = piece.chars();
            let whose = Whose::from_letter(letters.next()?)?;
            let role = letters
                .next()
                .filter(char::is_ascii_uppercase)
                .and_then(Role::from_char)?;
            if letters.next().is_some() || !patterns::theme_id(choice) {
                return None;
            }
            choices.choose(whose, role, Some(choice.to_owned()));
        }
        Some(choices)
    }
}

impl fmt::Display for PieceChoices {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        for (index, ((whose, role), choice)) in self.0.iter().enumerate() {
            let comma = if index > 0 { "," } else { "" };
            write!(
                out,
                "{comma}{}{}={choice}",
                whose.letter(),
                role.upper_char()
            )?;
        }
        Ok(())
    }
}

impl From<PieceChoices> for String {
    fn from(choices: PieceChoices) -> String {
        choices.to_string()
    }
}

impl TryFrom<String> for PieceChoices {
    type Error = &'static str;

    fn try_from(text: String) -> Result<PieceChoices, Self::Error> {
        PieceChoices::parse(&text).ok_or("not a choice of pieces")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn choices_are_read_back_as_they_were_written() {
        let mut choices = PieceChoices::default();
        assert_eq!(choices.to_string(), "");
        choices.choose(Whose::Yours, Role::Bishop, Some("merida".into()));
        choices.choose(Whose::White, Role::King, Some(picture_id(&"a1".repeat(32))));
        let text = choices.to_string();
        assert_eq!(text, "wK=own-a1a1a1a1a1a1a1a1a1a1a1a1,yB=merida");
        assert_eq!(PieceChoices::try_from(text), Ok(choices.clone()));
        assert_eq!(
            choices.pictures().collect::<Vec<_>>(),
            ["own-a1a1a1a1a1a1a1a1a1a1a1a1"]
        );
        choices.choose(Whose::White, Role::King, None);
        assert_eq!(choices.to_string(), "yB=merida");
    }

    #[test]
    fn a_choice_that_names_no_piece_or_a_path_is_refused() {
        for text in [
            "xB=merida",
            "wZ=merida",
            "wb=merida",
            "wBB=merida",
            "wB",
            "wB=../secret",
            "wB=",
        ] {
            assert!(PieceChoices::try_from(text.to_owned()).is_err(), "{text}");
        }
    }

    #[test]
    fn your_pieces_are_yours_in_either_colour() {
        let mut choices = PieceChoices::default();
        choices.choose(Whose::Yours, Role::Bishop, Some("merida".into()));
        choices.choose(Whose::Black, Role::Bishop, Some("pixel".into()));
        for yours in Color::ALL {
            let of = |by, color: Color| {
                choices
                    .for_piece(by, color.bishop(), yours)
                    .map(str::to_owned)
            };
            assert_eq!(of(PiecesBy::Side, yours).as_deref(), Some("merida"));
            assert_eq!(of(PiecesBy::Side, !yours), None);
            assert_eq!(of(PiecesBy::Color, Color::Black).as_deref(), Some("pixel"));
            assert_eq!(of(PiecesBy::Color, Color::White), None);
        }
    }

    #[test]
    fn only_a_kept_pictures_id_names_one() {
        assert!(is_picture(&picture_id(&"0f".repeat(32))));
        for id in ["merida", "own-", OWN_COLOURS, OWN_PICTURE, "own-../../x"] {
            assert!(!is_picture(id), "{id}");
        }
    }
}
