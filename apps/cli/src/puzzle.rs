use crate::core::Events;
use kchess_contracts::calls;
use kchess_contracts::check::PuzzleId;
use kchess_contracts::types::Puzzle;
use kchess_domain::position::{play_san, play_uci};
use kchess_domain::rules::setup_start;
use kchess_games::puzzle::OnBoard;

use crate::core::CoreClient;
use crate::wait::{Next, Wait};

pub struct Solving {
    board: OnBoard,
}

#[derive(serde::Serialize)]
#[serde(untagged, rename_all_fields = "camelCase")]
enum Shown {
    Start {
        puzzle: String,
        #[serde(with = "kchess_domain::js::number")]
        rating: f64,
        themes: Vec<String>,
        fen: String,
        to_move: &'static str,
    },
    Hint {
        hint: Option<String>,
    },
    Solution {
        solution: Vec<String>,
        fen: String,
    },
    Wrong {
        #[serde(rename = "move")]
        played: String,
        correct: bool,
    },
    Right {
        #[serde(rename = "move")]
        played: String,
        correct: bool,
        reply: Option<String>,
        solved: bool,
        fen: String,
    },
}

#[derive(Debug, PartialEq)]
pub enum Answer {
    Illegal,
    Wrong {
        san: String,
    },
    Right {
        san: String,
        reply: Option<String>,
        solved: bool,
    },
}

impl Solving {
    pub fn new(puzzle: Puzzle) -> Option<Solving> {
        let board = OnBoard::start(puzzle);
        (!board.fen().is_empty() && board.player_moves() > 0).then_some(Solving { board })
    }

    pub fn solved(&self) -> bool {
        self.board.solved()
    }

    pub fn fen(&self) -> String {
        self.board.fen().to_string()
    }

    pub fn solver(&self) -> &'static str {
        if self.board.player_color().is_white() {
            "white"
        } else {
            "black"
        }
    }

    pub fn answer(&mut self, text: &str) -> Answer {
        if !self.board.playing() {
            return Answer::Illegal;
        }
        let Some(position) = setup_start(self.board.variant(), self.board.fen()) else {
            return Answer::Illegal;
        };
        let Some(played) =
            play_uci(&position, &text.to_lowercase()).or_else(|| play_san(&position, text))
        else {
            return Answer::Illegal;
        };
        let (correct, reply) = self.board.player_move(&played.uci);
        if !correct {
            return Answer::Wrong { san: played.san };
        }
        let reply = reply.map(|uci| {
            self.board.opponent_reply(&uci);
            self.board.last_san()
        });
        Answer::Right {
            san: played.san,
            reply,
            solved: self.solved(),
        }
    }

    pub fn hint(&self) -> Option<String> {
        if self.solved() {
            return None;
        }
        self.board.next_squares().map(|(from, _)| from.to_string())
    }

    pub fn give_up(&mut self) -> Vec<String> {
        let mut shown = Vec::new();
        while let Some(reply) = self.board.reveal_next() {
            shown.push(self.board.last_san());
            if let Some(reply) = reply {
                self.board.opponent_reply(&reply);
                shown.push(self.board.last_san());
            }
        }
        shown
    }
}

pub fn named(word: &str) -> String {
    kchess_domain::links::training_link(word).unwrap_or_else(|| word.trim().to_string())
}

pub async fn interactive(
    core: &CoreClient,
    events: &mut Events,
    id: Option<&str>,
) -> Result<(), String> {
    let puzzle = match id {
        Some(word) => {
            core.request(calls::build(|| {
                Ok(calls::PuzzleById {
                    id: PuzzleId::new(named(word))?,
                })
            }))
            .await?
        }
        None => core.request(calls::PuzzleDaily {}).await?,
    };
    let (id, rating, themes) = (puzzle.id.clone(), puzzle.rating, puzzle.themes.clone());
    let mut solving = Solving::new(puzzle).ok_or("Lichess sent a puzzle KChess could not read.")?;
    crate::print_json(&Shown::Start {
        puzzle: id,
        rating,
        themes,
        fen: solving.fen(),
        to_move: solving.solver(),
    });
    let mut wait = Wait::new(events).typed();
    loop {
        let line = match wait.next().await {
            Next::Line(line) => line,
            Next::Event(_) | Next::Tick => continue,
            Next::Interrupted | Next::Closed | Next::InputEnded => break,
        };
        let shown = match line.as_str() {
            "" => continue,
            "quit" => break,
            "hint" => Shown::Hint {
                hint: solving.hint(),
            },
            "solution" => {
                let solution = solving.give_up();
                Shown::Solution {
                    solution,
                    fen: solving.fen(),
                }
            }
            text => match solving.answer(text) {
                Answer::Illegal => {
                    eprintln!("Illegal move.");
                    continue;
                }
                Answer::Wrong { san } => Shown::Wrong {
                    played: san,
                    correct: false,
                },
                Answer::Right { san, reply, solved } => Shown::Right {
                    played: san,
                    correct: true,
                    reply,
                    solved,
                    fen: solving.fen(),
                },
            },
        };
        crate::print_json(&shown);
        if solving.solved() {
            break;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::{Answer, Solving};
    use kchess_contracts::types::Puzzle;

    fn puzzle(fen: &str, solution: &[&str]) -> Puzzle {
        Puzzle {
            id: "test".into(),
            fen: fen.into(),
            last_move: None,
            solution: solution.iter().map(|uci| uci.to_string()).collect(),
            rating: 1500.,
            themes: Vec::new(),
            plays: None,
            game_id: None,
            variant: Default::default(),
        }
    }

    fn daily() -> Solving {
        Solving::new(puzzle(
            "r1b4r/ppqpkpb1/2nNpnp1/7p/5P1P/4BNP1/PPP5/R2QKB1R w KQ - 1 1",
            &["e3c5", "c7a5", "b2b4", "c6b4", "d6b7", "a5c5", "b7c5"],
        ))
        .expect("the puzzle reads")
    }

    #[test]
    fn the_solution_is_typed_in_san_or_uci_and_the_replies_are_played() {
        let mut solving = daily();
        assert_eq!(solving.solver(), "white");
        let start = "r1b4r/ppqpkpb1/2nNpnp1/7p/5P1P/4BNP1/PPP5/R2QKB1R w KQ - 1 1";
        assert_eq!(solving.fen(), start);
        assert_eq!(
            solving.answer("Bc5"),
            Answer::Right {
                san: "Bc5".into(),
                reply: Some("Qa5+".into()),
                solved: false,
            }
        );
        assert_eq!(
            solving.fen(),
            "r1b4r/pp1pkpb1/2nNpnp1/q1B4p/5P1P/5NP1/PPP5/R2QKB1R w KQ - 3 2"
        );
        assert_eq!(solving.answer("Bc5"), Answer::Illegal);
        assert_eq!(solving.answer("Qd2"), Answer::Wrong { san: "Qd2".into() });
        assert!(matches!(
            solving.answer("b2b4"),
            Answer::Right { solved: false, .. }
        ));
        assert!(matches!(
            solving.answer("Nxb7+"),
            Answer::Right { solved: false, .. }
        ));
        assert_eq!(
            solving.answer("Nxc5"),
            Answer::Right {
                san: "Nxc5".into(),
                reply: None,
                solved: true,
            }
        );
        assert!(solving.solved());
        assert_eq!(solving.answer("Kd2"), Answer::Illegal);
    }

    #[test]
    fn any_checkmate_solves_a_mate_puzzle() {
        let mut solving = Solving::new(puzzle("6k1/5ppp/8/8/8/8/8/RR4K1 w - - 0 1", &["a1a8"]))
            .expect("the puzzle reads");
        assert!(matches!(
            solving.answer("Rb8#"),
            Answer::Right { solved: true, .. }
        ));
    }
}
