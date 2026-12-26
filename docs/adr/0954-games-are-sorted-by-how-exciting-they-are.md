# 0954. Games are sorted by how exciting they are, without an engine

Status: Accepted, 2026-12-23.

## Context
A database of a million games sorted by date or rating does not say which are worth playing
through. Judging each by an engine would take days.

## Decision
- **A score from the moves**, computed as a game is imported: material given up and not won
  back at once, most of all by the winner; a decisive result; mate; checks; castling on opposite
  sides; an underpromotion; and the players' rating. A game under ten moves scores nothing
  (`gamedb/interest.rs` in the domain).
- **Kept in a table of its own** (`interest`, one row a game, indexed by score), so the games table
  every other search reads does not grow. Deleting a game deletes its row by a trigger.
- **An older database is scored once**, by replaying its games in parallel as the position index is
  (`replayed.rs`). Until it is, the sort falls back to the rating rather than refusing.
- **A page is chosen by game number first**, and names are read only for the games on it. When
  enough games match to fill the page early, the index by score is read from the best down;
  otherwise the matching games are found first and then sorted. Draws and short games score low,
  so they are always found first (`page_sql`).

## Consequences
The score says a game is lively, not that it is good. Changing the formula needs a migration that
clears `meta.interest_built`.

## Where
- `crates/kchess-domain/src/gamedb/interest.rs`
- `crates/kchess-core-gamedb/src/gamedb/{interest,prepare,replayed,schema,search}.rs`
