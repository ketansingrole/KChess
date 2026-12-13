use super::computer::{Opponent, Sparring};
use super::human::OPENING_PLIES;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Source {
    Games(Sparring),
    Explorer(u32),
    Human(u32),
    Engine,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Turns {
    out_of_games: Option<usize>,
    retried: bool,
    stalled: bool,
}

impl Turns {
    pub fn source(&self, opponent: &Opponent, standard_start: bool, count: usize) -> Source {
        let opening = standard_start && self.out_of_games.is_none_or(|at| count < at);
        match opponent {
            Opponent::Player(sparring) if opening => Source::Games(sparring.clone()),
            Opponent::People(band) if opening && count < OPENING_PLIES => Source::Explorer(*band),
            Opponent::People(band) => Source::Human(*band),
            Opponent::Player(_) | Opponent::Engine => Source::Engine,
        }
    }

    pub fn no_move_found(&mut self, source: &Source, count: usize) -> Source {
        self.out_of_games = Some(count);
        match source {
            Source::Explorer(band) | Source::Human(band) => Source::Human(*band),
            Source::Games(_) | Source::Engine => Source::Engine,
        }
    }

    pub fn explorer_unavailable(&mut self, band: u32) -> Source {
        self.out_of_games = Some(0);
        Source::Human(band)
    }

    pub fn out_of_their_games(&self, played: usize) -> bool {
        self.out_of_games.is_some_and(|at| at <= played)
    }

    pub fn new_game(&mut self) {
        self.out_of_games = None;
    }

    pub fn began(&mut self) {
        self.retried = false;
        self.stalled = false;
    }

    pub fn answered(&mut self) {
        self.retried = false;
    }

    pub fn failed(&mut self) {
        self.stalled = self.retried;
        self.retried = true;
    }

    pub fn engine_missing(&mut self) {
        self.retried = false;
        self.stalled = false;
    }

    pub fn try_again(&mut self) {
        self.stalled = false;
    }

    pub fn stalled(&self) -> bool {
        self.stalled
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sparring() -> Sparring {
        Sparring {
            database: "db".into(),
            player: "Carlsen".into(),
        }
    }

    #[test]
    fn a_player_answers_from_their_games_until_they_run_out_then_the_engine_does() {
        let mut turns = Turns::default();
        let player = Opponent::Player(sparring());
        assert_eq!(turns.source(&player, true, 3), Source::Games(sparring()));
        assert_eq!(turns.source(&player, false, 3), Source::Engine);
        let next = turns.no_move_found(&Source::Games(sparring()), 9);
        assert_eq!(next, Source::Engine);
        assert_eq!(turns.source(&player, true, 7), Source::Games(sparring()));
        assert_eq!(turns.source(&player, true, 9), Source::Engine);
        assert!(!turns.out_of_their_games(8));
        assert!(turns.out_of_their_games(9));
        turns.new_game();
        assert_eq!(turns.source(&player, true, 9), Source::Games(sparring()));
    }

    #[test]
    fn people_answer_from_the_explorer_through_the_opening_then_play_as_people() {
        let mut turns = Turns::default();
        let people = Opponent::People(1600);
        assert_eq!(turns.source(&people, true, 0), Source::Explorer(1600));
        assert_eq!(
            turns.source(&people, true, OPENING_PLIES),
            Source::Human(1600)
        );
        assert_eq!(turns.source(&people, false, 0), Source::Human(1600));
        assert_eq!(turns.explorer_unavailable(1600), Source::Human(1600));
        assert_eq!(turns.source(&people, true, 0), Source::Human(1600));
        turns.new_game();
        let next = turns.no_move_found(&Source::Explorer(1600), 12);
        assert_eq!(next, Source::Human(1600));
        assert_eq!(turns.source(&people, true, 11), Source::Explorer(1600));
        assert_eq!(turns.source(&people, true, 12), Source::Human(1600));
    }

    #[test]
    fn a_search_failing_twice_running_stalls_until_tried_again() {
        let mut turns = Turns::default();
        turns.failed();
        assert!(!turns.stalled());
        turns.failed();
        assert!(turns.stalled());
        turns.try_again();
        assert!(!turns.stalled());
        turns.failed();
        assert!(turns.stalled(), "the retry is spent until a search answers");
        turns.began();
        assert!(!turns.stalled());
        turns.failed();
        turns.answered();
        turns.failed();
        assert!(!turns.stalled(), "an answer in between resets the retry");
        turns.failed();
        turns.engine_missing();
        turns.failed();
        assert!(
            !turns.stalled(),
            "failures are blamed on the missing engine"
        );
    }
}
