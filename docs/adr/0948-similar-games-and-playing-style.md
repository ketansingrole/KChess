# 0948. Similar games are ranked by men and pawns, and a playing style is measured against others' games

Status: Accepted, 2026-12-23.

## Context
The databases can be asked for a position, a balance or a structure, but not for games that are
merely like the board, nor for what kind of positions a player seeks and does well in. Both need
every game replayed, and both need a measure that means something to the reader.

## Decision
- **Similar games.** Every position of every game outside Your games is compared with the board
  (`Likeness`), the board turned for the other colour as well. A game is listed at its closest
  position, from `LEAST_SIMILAR` percent, best first, then by rating, twenty at most. A game that
  reached the position itself is left out, since the explorer already lists it, and so is a second
  copy of a game from another database. A game is no longer read once too few men are left, or
  its pawns are too far on, to come closer than the twenty nearest games found so far (`Best`).
  `Best` counts games as the list does, by players and length within one database, so versions of
  one game never hide another.
- **Style.** A theme's share is the part of the player's games in which they, not their opponent,
  had it. Players choose stronger or weaker opponents, so a raw score says little: `over_usual`
  is the player's score with the theme less their own average, less the same difference for the
  other players. It says whether the theme suits them more than it suits everyone.
- **What is read.** The player's 5,000 newest games (`OWN_GAMES`), and 20,000 of the others'
  (`OTHER_GAMES`), taken evenly over the reference databases and through each one. The screen
  shows the comparison only from ten games with the theme.
- **What is kept.** The others' games are the same for every player, so what was found in each
  reference database's sample is kept in memory (`Samples`, about 2 MB in all) while the database
  is listed and its file and write-ahead log stay as they were (`AsWritten`: path, size and time).
  Any write, by this service or another program, makes the next player's style read that database
  again, so no caller has to forget it. The size and time are read before the games, so a write
  during the reading is noticed the next time.

## Consequences
A change to a theme's rule or to the sampling changes the figures people compare. With no other
database to compare with, the shares and scores are shown alone.

## Where
- `crates/kchess-domain/src/gamedb/similar.rs`: `Likeness`, `LEAST_SIMILAR`
- `crates/kchess-core-gamedb/src/gamedb/similar.rs`: `find`
- `crates/kchess-core-gamedb/src/gamedb/style.rs`: `style`, `OWN_GAMES`, `OTHER_GAMES`,
  `Samples`, `AsWritten`
- `crates/kchess-page-database/src/style.rs`: `over_usual`
