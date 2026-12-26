use std::collections::VecDeque;
use std::time::Duration;

use kchess_contracts::types::{PuzzleGlicko, PuzzleRequest, PuzzleSolveRequest};
use serde::Deserialize;
use serde_json::Value;
use tokio::time::Instant;

use super::decode::Loose;

const RECENT_DRAWS: usize = 50;
const NEXT_BATCH_LIFETIME: Duration = Duration::from_secs(2 * 60);

#[derive(Default, Deserialize)]
#[serde(default)]
pub(super) struct Batch {
    pub(super) puzzles: Loose<Vec<Value>>,
    pub(super) glicko: Loose<PuzzleGlicko>,
}

impl Batch {
    fn has_puzzles_and_a_rating(&self) -> bool {
        self.puzzles.0.as_ref().is_some_and(|list| !list.is_empty())
            && self.glicko.0.is_some_and(|glicko| glicko.rating.is_some())
    }
}

#[derive(Clone, Copy, PartialEq)]
pub(super) struct Turn(u64);

#[derive(Clone, Copy, PartialEq)]
pub(super) struct LoginEpochs {
    pub(super) any: u64,
    pub(super) account: u64,
}

struct LastDraw {
    request: PuzzleRequest,
    id: String,
}

struct NextBatch {
    request: PuzzleRequest,
    batch: Batch,
    logins: LoginEpochs,
    kept: Instant,
}

#[derive(Default)]
pub(crate) struct PuzzleDraws {
    recent: VecDeque<String>,
    turn: u64,
    last: Option<LastDraw>,
    next: Option<NextBatch>,
}

impl PuzzleDraws {
    fn start_turn(&mut self) -> Turn {
        self.turn += 1;
        self.next = None;
        Turn(self.turn)
    }

    pub(super) fn start_draw(
        &mut self,
        request: &PuzzleRequest,
        logins: LoginEpochs,
    ) -> (Turn, Option<Batch>) {
        let next = self.next.take().filter(|next| {
            next.request == *request
                && next.logins == logins
                && next.kept.elapsed() < NEXT_BATCH_LIFETIME
        });
        self.last = None;
        (self.start_turn(), next.map(|next| next.batch))
    }

    pub(super) fn drew(&mut self, turn: Turn, request: &PuzzleRequest, id: &str) {
        if turn == Turn(self.turn) {
            self.last = Some(LastDraw {
                request: request.clone(),
                id: id.to_string(),
            });
        }
    }

    pub(super) fn start_solve(
        &mut self,
        solve: &PuzzleSolveRequest,
    ) -> (Turn, Option<PuzzleRequest>) {
        let solved = self
            .last
            .take_if(|last| last.id == solve.id && last.request.angle == solve.angle);
        (self.start_turn(), solved.map(|last| last.request))
    }

    pub(super) fn keep_next(
        &mut self,
        turn: Turn,
        request: PuzzleRequest,
        batch: Batch,
        logins: LoginEpochs,
    ) {
        if turn == Turn(self.turn) && batch.has_puzzles_and_a_rating() {
            self.next = Some(NextBatch {
                request,
                batch,
                logins,
                kept: Instant::now(),
            });
        }
    }

    pub(super) fn pick_unseen(&mut self, ids: &[&str]) -> usize {
        let recent = &mut self.recent;
        let age = |id: &str| recent.iter().position(|seen| seen == id);
        let chosen = ids
            .iter()
            .position(|id| age(id).is_none())
            .or_else(|| (0..ids.len()).min_by_key(|&index| age(ids[index])))
            .unwrap_or(0);
        if let Some(id) = ids.get(chosen).filter(|id| !id.is_empty()) {
            recent.retain(|seen| seen != id);
            recent.push_back((*id).to_string());
            while recent.len() > RECENT_DRAWS {
                recent.pop_front();
            }
        }
        chosen
    }
}
