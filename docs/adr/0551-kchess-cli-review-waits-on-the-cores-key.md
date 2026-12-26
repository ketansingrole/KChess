# 0551. kchess-cli's `review` waits for the review under the key the core stores it under, and ends on its failure or cancellation

Status: Accepted. Recorded from code comments, 2026-12-11.

## Context
`reviewRequest` answers null while the review is queued; the finished review arrives later as a
`review:update` event, and a failure or a cancellation as a `reviewStatus` naming the review's
key. The core keys a review by its own reading of the line: the start position as it replays it
(a FEN written without its clocks is read with them) and only the moves that reach a position,
by the variant's rules. A key the command once made from the line as written missed a variant's
game or a rewritten FEN's, so the updates and the failure went unrecognised and the command
waited forever. Another client sharing the core (the Analysis page) can stop the same review;
the core then reports its key in `ReviewStatus.cancelled`, and nothing more comes for it.

## Decision
`Line::key` keys the line with `line_review_key` in `kchess_domain`, as the store does to match a
played game to its review: Fairy-Stockfish variants by their own rules and everything else as
standard, from the first replayed position and with only the moves that reach one, as the core's
review request does. `run` waits for events until a complete review under that key arrives, and
stops with an error when a status names the key as cancelled or failed (`failure`), or when the
person interrupts, in which case it cancels the review first.

- When the review engine is deleted or replaced (`Reviews::restart_review_engine`), a running
  review someone asked for (not a background one) is named in `ReviewStatus.cancelled`, since
  `kchess-cli review` waits for it and would otherwise wait forever; a background review stops
  silently and keeps its work.
- Every way a requested (not background) review can end without completing reports its failure
  in the status (`State::failed`), since `kchess-cli review` waits for it and a failure dropped
  unsaid left the wait unending: a stored review that cannot be read (`run`), an engine that is
  missing or fails (`run`), and an engine that leaves some positions without a score
  (`left_incomplete`, which keeps the partial review and skips the game from then on).
- The status holds one failure, so an engine failure is sent at once (`send_status`), before the
  next job can fail and replace it unsaid.

## Consequences
A change to how the core's review request (`job_for`) keys a review must change `line_review_key`
with it; the test `a_line_is_keyed_as_the_core_keys_its_review` holds the two together. Treating a
cancellation as anything but the end would leave the command waiting forever.

## Where
- `apps/cli/src/review.rs`: `Line::key`, `failure`, `run`, `a_line_is_keyed_as_the_core_keys_its_review`
- `crates/kchess-domain/src/records/review.rs`: `line_review_key`, `review_key`
- `crates/kchess-core-engine/src/engine/review/request.rs`: `job_for`, `review_key`
- `crates/kchess-core-engine/src/engine/review/service.rs`: `Reviews::restart_review_engine`
- `crates/kchess-core-engine/src/engine/review/run.rs`: `run`, `left_incomplete`
- `crates/kchess-contracts/src/types/review.rs`: `ReviewStatus` (its `cancelled` names the key of
  the last review stopped before it was done, by whichever client stopped it, so another client
  waiting for the same review learns it will not come)
