use crate::links::{BroadcastLink, GameLink};
use crate::misc::constants::TournamentSystem;

pub enum Pasted {
    StudyChapter {
        study: String,
        chapter: String,
    },
    Broadcast(BroadcastLink),
    Tv(String),
    Tournament {
        system: TournamentSystem,
        id: String,
    },
    Profile(String),
    FidePlayer(u64),
    Puzzle(String),
    Racer(String),
    Challenge(String),
    Game(GameLink),
    ChesscomGame(String),
    Moves(String),
    Position(String),
}

pub fn classify(text: &str) -> Option<Pasted> {
    if let Some((study, chapter)) = crate::links::study_link(text) {
        return Some(Pasted::StudyChapter { study, chapter });
    }
    if let Some(link) = crate::links::broadcast_link(text) {
        return Some(Pasted::Broadcast(link));
    }
    if let Some(channel) = crate::links::tv_link(text) {
        return Some(Pasted::Tv(channel));
    }
    if let Some((system, id)) = crate::links::tournament_link(text) {
        return Some(Pasted::Tournament { system, id });
    }
    if let Some(name) = crate::links::profile_link(text) {
        return Some(Pasted::Profile(name));
    }
    if let Some(id) = crate::links::fide_link(text) {
        return Some(Pasted::FidePlayer(id));
    }
    if let Some(id) = crate::links::training_link(text) {
        return Some(Pasted::Puzzle(id));
    }
    if let Some(id) = crate::links::racer_link(text) {
        return Some(Pasted::Racer(id));
    }
    if let Some(id) = crate::links::challenge_link(text) {
        return Some(Pasted::Challenge(id));
    }
    if let Some(link) = crate::links::game_link(text) {
        return Some(Pasted::Game(link));
    }
    if let Some(id) = crate::chesscom::pasted_game_link(text) {
        return Some(Pasted::ChesscomGame(id));
    }
    if let Some(pgn) = movetext(text) {
        return Some(Pasted::Moves(pgn));
    }
    text.contains('/')
        .then(|| crate::editor::EditorSetup::from_fen(text))
        .flatten()
        .map(|setup| setup.fen())
        .filter(|fen| crate::position::fen_problem(fen).is_none())
        .map(Pasted::Position)
}

fn movetext(text: &str) -> Option<String> {
    let numbered = text.split_whitespace().any(|word| word.starts_with("1."));
    (numbered && crate::variant::pgn_analysable(text))
        .then(|| crate::tree::TreeNode::from_pgn(text))
        .flatten()
        .filter(|tree| !tree.children.is_empty())
        .map(|_| text.to_string())
}

#[cfg(test)]
mod tests {
    use super::{Pasted, classify};

    #[test]
    fn pasted_text_is_read_as_what_it_is() {
        let kind = |text: &str| match classify(text) {
            Some(Pasted::StudyChapter { .. }) => "study",
            Some(Pasted::Broadcast(_)) => "broadcast",
            Some(Pasted::Tv(_)) => "tv",
            Some(Pasted::Tournament { .. }) => "tournament",
            Some(Pasted::Profile(_)) => "profile",
            Some(Pasted::FidePlayer(_)) => "fide player",
            Some(Pasted::Puzzle(_)) => "puzzle",
            Some(Pasted::Racer(_)) => "racer",
            Some(Pasted::Challenge(_)) => "challenge",
            Some(Pasted::Game(_)) => "game",
            Some(Pasted::ChesscomGame(_)) => "chesscom game",
            Some(Pasted::Moves(_)) => "moves",
            Some(Pasted::Position(_)) => "position",
            None => "nothing",
        };
        assert_eq!(kind("https://lichess.org/study/abcdEFGH/ijklMNOP"), "study");
        assert_eq!(kind("https://lichess.org/@/someone"), "profile");
        assert_eq!(
            kind("https://lichess.org/fide/35009192/Erigaisi_Arjun"),
            "fide player"
        );
        assert_eq!(kind("https://lichess.org/tv/blitz"), "tv");
        assert_eq!(kind("https://lichess.org/abcdEFGH"), "game");
        assert_eq!(kind("https://lichess.org/racer/nkEw7"), "racer");
        assert_eq!(
            kind("https://lichess.org/abcdEFGH?color=black"),
            "challenge"
        );
        assert_eq!(
            kind("https://www.chess.com/game/live/104785391234"),
            "chesscom game"
        );
        assert_eq!(kind("1. e4 e5 2. Nf3"), "moves");
        assert_eq!(
            kind("rnbqkbnr/pppppppp/8/8/4P3/8/PPPP1PPP/RNBQKBNR b KQkq - 0 1"),
            "position"
        );
        assert_eq!(kind("hello"), "nothing");
    }
}
