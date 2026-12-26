# 0476. A Lichess puzzle draw takes a batch and shows one not drawn recently; running out is empty

Status: Accepted. Recorded from code comments, 2026-12-11.

## Context
Lichess serves an account its next unplayed puzzles until a result reaches it, so a puzzle left
with Next, or drawn again before its result arrived, would come back first. Lichess picks an
account's puzzles near its rating plus the difficulty's offset (Harder is +300) and skips puzzles
the account has played, so a narrow theme such as one opening can run out at one difficulty while
others still have puzzles. Lichess answers running out with an empty batch, or a 404 from the
anonymous `/api/puzzle/next`. `/api/puzzle/replay` also answers a 404 when no failed puzzle of the
theme is left to replay.

`POST /api/puzzle/batch/{angle}`, which takes a result, also returns new puzzles and the account's
rating after that result when it is asked for `nb` of them. Lichess documents `nb` there; that it
also reads `difficulty` and `color` is known only from its source (`apiBatchSolve` and
`PuzzleSettings.option` in lichess-org/lila, read 2026-12-25).

## Decision
- With an account, `puzzle_next` asks `/api/puzzle/batch/{angle}` for `DRAW_BATCH` puzzles and
  `pick_unseen` shows the first not among the account's last `RECENT_DRAWS` draws, else the one
  drawn longest ago; draws are remembered per account (lower-cased) in `Lichess::drawn_puzzles`.
- `puzzle_solve` asks for the next batch with the result when it is of the account's last draw, and
  `puzzle_next` draws from that batch once, through `pick_unseen`, without a request. The batch is
  kept in memory only, for `NEXT_BATCH_LIFETIME`, and only after a successful result.
- Any later draw or result of the account (a `Turn`), another angle, difficulty or colour, a logout
  or a reset drops the kept batch. An empty or unreadable one, one without a rating, or a puzzle of
  a colour not asked for is passed over: the draw then asks Lichess, so a kept batch never says
  "none left" and never fails a result.
- An empty batch, or a 404 for the anonymous draw, is a `PuzzleDraw` with no puzzle, not an error.
- A 404 from `puzzle_replay` is a `PuzzleReplay` with nothing remaining.

## Consequences
Asking for a single puzzle per draw would repeat puzzles whose results have not reached Lichess.
The pages must show an empty draw or replay as "none left", not as a failure; a real failure still
comes back as an error.

Next pressed after a result is answered shows a puzzle at once; pressed before, it waits as it did.
A result's answer carries ten puzzles, so its rating change arrives a little later. Were Lichess to
ignore `nb`, every draw would ask as before; to ignore `color`, a puzzle of the other colour is not
shown; to ignore `difficulty`, the puzzles that follow a result would be of normal difficulty, which
KChess cannot tell.

## Where
- `crates/kchess-core-lichess/src/lichess/puzzles.rs`: `DRAW_BATCH`, `puzzle_next`, `puzzle_solve`, `puzzle_replay`
- `crates/kchess-core-lichess/src/lichess/puzzle_draws.rs`: `PuzzleDraws`, `RECENT_DRAWS`, `pick_unseen`, `NEXT_BATCH_LIFETIME`
- `crates/kchess-core-lichess/src/lichess/accounts/mod.rs`: `Lichess::drawn_puzzles`
