# 0662. The opening report follows each main line while its top move is common, and finds the strongest games through the opening tree

Status: Accepted. Recorded from code comments, 2026-12-12.

## Context
`gameDbOpeningReport` answers, for one position through every game database at once, how its
games ended, its main lines and its strongest games. Each position is looked up as the explorer
and the novelty finder look it up (`explore::moves_from`, ADR 0121), at any depth and by any move
order. Listing every game that reached a position near the start would replay a large database's
every game.

## Decision
- **Main lines.** One line from each of the five most played moves (`LINES`), at most twelve
  plies long (`PLIES`). A line goes on with the most played move after it while that move is
  played in at least a twentieth of the line's first move's games (`FOLLOWED_SHARE_OF_LINE`), and
  in at least two games (`FOLLOWED_MIN_GAMES`), through `games_to_follow`; it stops at the game's
  end.
- **Strongest games.** The opening tree keeps each move's best rated game. The report takes those
  rows through every move from the position and every move the main lines meet, highest rated
  first, each database's game once, and lists five (`BEST`). The strongest game of all is always
  among them, without replaying the position's games.
- **Trends.** `gameDbOpeningTrends` is a call of its own, since it does replay games: the years,
  the results in five bands of the players' average rating and the three earliest dated games come
  from every game that reached the position, and the piece moves and themes from its 4,000
  strongest games (`FOLLOWED`), each followed for 24 plies (`PLIES_FOLLOWED`). The page asks for
  it once the report shows that games reached the position.
- A position that is not standard chess has an empty report.

## Consequences
A change to the opening tree's best game, or to how lines are followed, changes which games the
report can name. Listing games beyond the tree's best rated rows means replaying the position's
games, which is slow on a large database near the start.

## Where
- `crates/kchess-core-gamedb/src/gamedb/opening.rs`: `report`, `moves_at`, `games_to_follow`,
  `LINES`, `PLIES`, `BEST`, `FOLLOWED_SHARE_OF_LINE`, `FOLLOWED_MIN_GAMES`
- `crates/kchess-core-gamedb/src/gamedb/trends.rs`: `trends`, `FOLLOWED`, `PLIES_FOLLOWED`
- `crates/kchess-core-gamedb/src/gamedb/explore.rs`: `moves_from`
