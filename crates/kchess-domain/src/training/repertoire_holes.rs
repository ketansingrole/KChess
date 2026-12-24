use std::collections::{HashMap, HashSet};

use super::repertoire_check::ENOUGH;

pub const WORTH_LISTING: f64 = 0.01;
pub const MOST_ASKED: usize = 80;

#[derive(Clone, Debug, PartialEq)]
pub struct Place {
    pub fen: String,
    pub theirs: bool,
    pub moves: Vec<(String, String)>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Reply {
    pub uci: String,
    pub san: String,
    pub games: u64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Hole {
    pub place: usize,
    pub reply: Reply,
    pub share: f64,
    pub reached: f64,
}

#[derive(Clone, Debug, Default)]
pub struct HoleSearch {
    places: Vec<Place>,
    at: HashMap<String, usize>,
    waiting: Vec<(usize, f64)>,
    met: HashSet<usize>,
    asked: usize,
    holes: Vec<Hole>,
}

fn same_move(a: &str, b: &str) -> bool {
    let bare = |san: &str| san.trim_end_matches(['+', '#']).to_string();
    bare(a) == bare(b)
}

impl HoleSearch {
    pub fn new(places: Vec<Place>, starts: &[usize]) -> HoleSearch {
        let at = places
            .iter()
            .enumerate()
            .map(|(index, place)| (place.fen.clone(), index))
            .collect();
        HoleSearch {
            places,
            at,
            waiting: starts.iter().map(|start| (*start, 1.)).collect(),
            ..HoleSearch::default()
        }
    }

    pub fn asking(&mut self) -> Option<usize> {
        if self.asked >= MOST_ASKED {
            return None;
        }
        loop {
            let (next, place, reached) = self
                .waiting
                .iter()
                .enumerate()
                .max_by(|(_, a), (_, b)| a.1.total_cmp(&b.1))
                .map(|(next, (place, reached))| (next, *place, *reached))?;
            if self.met.contains(&place) {
                self.waiting.swap_remove(next);
            } else if self.places[place].theirs {
                return Some(place);
            } else {
                self.waiting.swap_remove(next);
                self.met.insert(place);
                for (_, after) in self.places[place].moves.clone() {
                    self.wait_for(&after, reached);
                }
            }
        }
    }

    fn wait_for(&mut self, fen: &str, reached: f64) {
        if reached >= WORTH_LISTING
            && let Some(place) = self.at.get(fen)
        {
            self.waiting.push((*place, reached));
        }
    }

    pub fn answered(&mut self, replies: Vec<Reply>) {
        let Some(place) = self.asking() else {
            return;
        };
        let reached = self
            .waiting
            .iter()
            .filter(|(waiting, _)| *waiting == place)
            .map(|(_, reached)| reached)
            .sum::<f64>();
        self.waiting.retain(|(waiting, _)| *waiting != place);
        self.met.insert(place);
        self.asked += 1;
        let total: u64 = replies.iter().map(|reply| reply.games).sum();
        if total < ENOUGH {
            return;
        }
        for reply in replies {
            let share = reply.games as f64 / total as f64;
            let prepared = self.places[place]
                .moves
                .iter()
                .find(|(san, _)| same_move(san, &reply.san))
                .map(|(_, after)| after.clone());
            match prepared {
                Some(after) => self.wait_for(&after, reached * share),
                None if reached * share >= WORTH_LISTING => self.holes.push(Hole {
                    place,
                    reply,
                    share,
                    reached: reached * share,
                }),
                None => {}
            }
        }
        self.holes.sort_by(|a, b| b.reached.total_cmp(&a.reached));
    }

    pub fn holes(&self) -> &[Hole] {
        &self.holes
    }

    pub fn asked(&self) -> usize {
        self.asked
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn place(fen: &str, theirs: bool, moves: &[(&str, &str)]) -> Place {
        Place {
            fen: fen.into(),
            theirs,
            moves: moves
                .iter()
                .map(|(san, after)| (san.to_string(), after.to_string()))
                .collect(),
        }
    }

    fn replies(played: &[(&str, u64)]) -> Vec<Reply> {
        played
            .iter()
            .map(|(san, games)| Reply {
                uci: String::new(),
                san: san.to_string(),
                games: *games,
            })
            .collect()
    }

    fn whites() -> HoleSearch {
        HoleSearch::new(
            vec![
                place("start", false, &[("e4", "e4")]),
                place("e4", true, &[("e5", "e5"), ("c5", "c5")]),
                place("e5", false, &[("Nf3", "nf3")]),
                place("nf3", true, &[("Nc6", "nc6")]),
                place("c5", false, &[("Nf3", "sicilian")]),
                place("sicilian", true, &[("d6", "d6")]),
            ],
            &[0],
        )
    }

    #[test]
    fn a_hole_is_a_reply_without_an_answer_and_the_likeliest_comes_first() {
        let mut search = whites();
        assert_eq!(search.asking(), Some(1), "White's own move is not asked");
        search.answered(replies(&[("e5", 40), ("c5", 50), ("e6", 10)]));
        assert_eq!(search.asking(), Some(5), "the likelier line is asked first");
        search.answered(replies(&[("d6", 40), ("Nc6", 60)]));
        assert_eq!(search.asking(), Some(3));
        search.answered(replies(&[("Nc6+", 90), ("f6", 10)]));
        assert_eq!(search.asking(), None);
        let holes: Vec<(usize, &str, u32)> = search
            .holes()
            .iter()
            .map(|hole| {
                (
                    hole.place,
                    hole.reply.san.as_str(),
                    (hole.reached * 100.).round() as u32,
                )
            })
            .collect();
        assert_eq!(holes, [(5, "Nc6", 30), (1, "e6", 10), (3, "f6", 4)]);
        assert_eq!(search.asked(), 3);
    }

    #[test]
    fn lines_hardly_anyone_plays_are_neither_asked_nor_listed() {
        let mut search = whites();
        search.answered(replies(&[("e5", 990), ("c5", 5), ("a6", 5)]));
        assert_eq!(search.asking(), Some(3));
        search.answered(replies(&[("Nc6", 1)]));
        assert_eq!(search.asking(), None);
        assert_eq!(search.holes(), [], "too few games say nothing");
    }

    #[test]
    fn a_position_reached_by_two_ways_counts_both() {
        let mut search = HoleSearch::new(
            vec![
                place("start", true, &[("a", "same"), ("b", "other")]),
                place("other", false, &[("c", "same")]),
                place("same", true, &[("d", "end")]),
            ],
            &[0],
        );
        search.answered(replies(&[("a", 50), ("b", 50)]));
        assert_eq!(search.asking(), Some(2));
        search.answered(replies(&[("x", 100)]));
        assert_eq!(search.holes()[0].reached, 1.);
    }
}
