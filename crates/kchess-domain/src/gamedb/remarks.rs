use super::{Stored, fold_name, game_of, header_of};
use crate::result::GameResult;
use crate::trainer::analysis_tree::comment_text;

fn blank(fen: Option<&str>, moves: &[u8], extra: &[u8]) -> Stored {
    Stored {
        event: None,
        site: None,
        date: None,
        year: None,
        month: None,
        round: None,
        white: String::new(),
        black: String::new(),
        white_elo: None,
        black_elo: None,
        outcome: GameResult::Unknown,
        eco: None,
        opening: None,
        fen: fen.map(str::to_string),
        plies: moves.len(),
        moves: moves.to_vec(),
        extra: Some(extra.to_vec()),
    }
}

fn starts_each(text: &str, wanted: &str) -> bool {
    let text = fold_name(text);
    let words: Vec<&str> = text.split(' ').collect();
    wanted
        .split(' ')
        .all(|word| words.iter().any(|known| known.starts_with(word)))
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Remark(String);

impl Remark {
    pub fn parse(text: &str) -> Option<Remark> {
        let folded = fold_name(text);
        (!folded.is_empty()).then_some(Remark(folded))
    }

    pub fn by(&self, extra: Option<&[u8]>) -> bool {
        header_of(extra, "Annotator").is_some_and(|annotator| starts_each(&annotator, &self.0))
    }

    pub fn within(&self, fen: Option<&str>, moves: &[u8], extra: Option<&[u8]>) -> bool {
        let Some(extra) = extra else {
            return false;
        };
        let kept = String::from_utf8_lossy(extra).to_lowercase();
        if !self.0.split(' ').all(|word| kept.contains(word)) {
            return false;
        }
        let Some(game) = game_of(&blank(fen, moves, extra)) else {
            return false;
        };
        let in_nodes = game
            .nodes
            .iter()
            .flat_map(|node| [&node.comments, &node.starting_comments]);
        std::iter::once(&game.comments)
            .chain(in_nodes)
            .flatten()
            .flatten()
            .any(|comment| fold_name(&comment_text(comment)).contains(&self.0))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{gamedb, pgn};

    fn stored(text: &str) -> Stored {
        gamedb::store(&pgn::parse_pgn(text)[0]).unwrap()
    }

    fn within(remark: &str, stored: &Stored) -> bool {
        Remark::parse(remark).unwrap().within(
            stored.fen.as_deref(),
            &stored.moves,
            stored.extra.as_deref(),
        )
    }

    #[test]
    fn a_comment_is_found_whatever_its_case_and_place() {
        let game = stored(
            "[White \"A\"]\n[Black \"Outpost\"]\n[Result \"*\"]\n[Annotator \"Kasparov, Garry\"]\n\n\
             1. e4 { Best by TEST. [%clk 0:01:00] } e5 ( 1... c5 { The Sicilian, a sharp reply } ) *",
        );
        assert!(within("best by test", &game));
        assert!(within("sharp", &game));
        assert!(!within("test best", &game));
        assert!(!within("outpost", &game));
        assert!(!within("clk", &game));
        let by = |name: &str| Remark::parse(name).unwrap().by(game.extra.as_deref());
        assert!(by("kasp"));
        assert!(by("Garry Kasparov"));
        assert!(!by("Karpov"));
    }

    #[test]
    fn a_plain_game_has_no_remarks() {
        let game = stored("[White \"A\"]\n[Black \"B\"]\n[Result \"*\"]\n\n1. e4 e5 *");
        assert!(!within("e", &game));
        assert_eq!(Remark::parse(" ?! "), None);
    }
}
