#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub struct Counts {
    pub games: u64,
    pub white: u64,
    pub draws: u64,
    pub black: u64,
}

impl Counts {
    pub fn score(&self, white_played: bool) -> Option<f64> {
        let decided = self.white + self.draws + self.black;
        let won = if white_played { self.white } else { self.black };
        (decided > 0).then_some((won as f64 + self.draws as f64 / 2.) / decided as f64)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Verdict {
    Played,
    Unplayed,
    Rare,
    Weaker,
}

pub const ENOUGH: u64 = 20;
pub(crate) const RARE: f64 = 0.05;
pub(crate) const SCORED: u64 = 10;
pub(crate) const WEAKER: f64 = 0.08;

pub fn verdict(yours: Counts, main: Option<Counts>, total: u64, white: bool) -> Verdict {
    if total < ENOUGH {
        return Verdict::Played;
    }
    if yours.games == 0 {
        return Verdict::Unplayed;
    }
    if (yours.games as f64) < RARE * total as f64 {
        return Verdict::Rare;
    }
    let weaker = main
        .filter(|main| main.games >= SCORED && yours.games >= SCORED)
        .and_then(|main| Some((yours.score(white)?, main.score(white)?)))
        .is_some_and(|(mine, theirs)| mine + WEAKER <= theirs);
    if weaker {
        Verdict::Weaker
    } else {
        Verdict::Played
    }
}
