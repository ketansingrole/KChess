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
- **The other sorts read their own index when that fills the page early**, by the same rule. With a
  rating floor many games pass, newest first and by rating, SQLite would find every match through
  the rating's index and sort them all, so the floor is written `+g.low_elo`, which keeps it off
  that index. A floor few games pass, and a player, opponent or event, keep SQLite's choice. The
  rule takes matches to be spread evenly: where the newest third of 600,000 games was all below
  2300, the first page of 2300+ took 54 ms instead of 40.
- **A year filter bounds the date index too** when a page is sorted by date (`date_bounds`):
  years have no index, so the walk would pass every game outside them. The year clauses stay,
  because an undated game has a `date_key` under 32 and no year. The bounds are left out of the
  count and the rating sort, which they slow, and wherever a rating, player, opponent or event
  is to be found through its own index, because they draw SQLite away from it: on 600,000 games,
  2700+ up to 2010 went from 0.3 to 50 ms.
- **A page in the last quarter is read from the other end**: both sort directions are turned, the
  offset is counted back from the total, and the games found are put back in order (`from_the_end`).
  Not from the middle on: games are stored by date, and walking the date index newest first was
  twice as slow a game on 600,000 games. A rating floor, or a first year with the rating sort, can
  put every match at one end, so there only the last page, which would be read to the end anyway,
  or a page surely nearer the end is. The total and the page are read in one transaction, or a
  deletion between the two would shift the page.
- **Matches that all fit on one page are found first and then sorted** by date or rating, because
  walking the sort's index for a page that never fills passes every game (`may_hold_every_match`).
  The order is written `+g.rating`, which keeps SQLite off that index. A rating floor over 5% of the
  games pass is kept off its own index too, or its games would be looked up one by one: on
  200,000 games, 2000+ draws from 2026 went from 55 to 205 ms that way. A page past the last match
  is not looked for at all. Excitement keeps the rule above.
- **A page of a name many games have is looked for among the first games of the sort**, by date or
  rating, before every game of that name is found and sorted (`among_the_first_games`). Four times
  the games that would fill the page if the name were spread evenly are read, and only when that is
  at most a quarter of the matches. A page they do not fill is dropped and found the old way. On
  600,000 games, the first page of a name 28% of them have went from about 400 to 2 ms. The limit is
  what makes it safe: walking on until the page filled took 970 ms instead of 36 for a player with
  the 24,000 lowest ratings, by rating. The first games are read for nothing when a name's games all
  come last: 22 to 26 ms for that player, and from 84 to 182 ms in the worst case measured, 200
  pages down the list of a name that has the 200,000 lowest ratings.

## Consequences
The score says a game is lively, not that it is good. Changing the formula needs a migration that
clears `meta.interest_built`.

## Where
- `crates/kchess-domain/src/gamedb/interest.rs`
- `crates/kchess-core-gamedb/src/gamedb/{interest,prepare,replayed,schema,search}.rs`
