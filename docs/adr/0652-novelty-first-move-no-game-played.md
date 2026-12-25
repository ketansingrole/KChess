# 0652. A line's novelty is its first move no game of the databases played, its own game left out

Status: Accepted. Recorded from code comments, 2026-12-12.

## Context
ChessBase marks a novelty as the first move of a line that no game in its databases played from
that position. A line from the board may itself be a game of one of the databases, opened from
it or saved as a copy elsewhere, and counting it would hide every novelty it holds. Games reach
the same position by other move orders.

## Decision
- Each position of the line is looked up in every database at once (`explore::moves_from`, at any
  depth, transpositions included), so the line is known as far as any database knows it.
- Only the first `PLIES` (200) plies are looked at: a game known past its hundredth move is
  known. A line that is not standard chess, or holds an illegal move, is looked up for nothing.
- The line's own games are taken off: the game it was opened from (`Line::from`) and every game
  of the same players with the very same moves, in any database (`own_games`). The
  databases count a game once each time it plays a move from a position, so each own game is
  taken off as often as it did (`count_visits`): a novelty it repeats is still new. A game with no result is in no count (ADR 0121), so it is not taken off.
  A game from another start shares none of the line's positions by its
  moves, so it is never one of the line's own.
- Opening a game document sets where it came from (`review.origin`) before looking for its
  novelty (`AnalysisPage::open_pgn`, then `find_novelty`), so a game opened from a database is
  known as the line's own (`database_game`) and is no novelty against itself.
- When no game at all went on from the line's start, there is no novelty: the databases lack the
  position, so the answer is none rather than a novelty at the first move.
- Your games (`DatabaseSource::Own`) are not among the databases the analysis board asks: the
  novelty is against the other game databases on this computer. It is marked N in the move list, as
  ChessBase marks one, and on the board over the square it moved to.
- The page waits `LINE_SETTLES_FOR` (500 ms) before asking, so a game played out move by move asks
  once. It asks again only when the main line, the databases, the game it was opened from or the
  help allowed during a live game change (`Novelty::asked_for`).
- During a live game the core withholds the answer (`ErrorKind::Withheld`); the page then forgets
  what it asked for, so it asks again once the help is lent.

## Consequences
A change to how own games are recognised must keep a game opened from a database from counting
against itself. The answer names at most `PLAYED` other moves (ADR 0087).

## Where
- `crates/kchess-core-gamedb/src/gamedb/novelty.rs`: `find`, `own_games`, `count_visits`, `PLIES`, `Line`
- `crates/kchess-page-analysis/src/review/open.rs`: `AnalysisPage::open_pgn`
- `crates/kchess-page-analysis/src/novelty.rs`: `find_novelty`, `Novelty`, `LINE_SETTLES_FOR`,
  `novelty_badge`
- `crates/kchess-page-analysis/src/document.rs`: `database_game`
