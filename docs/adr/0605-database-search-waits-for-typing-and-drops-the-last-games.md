# 0605. The database page searches once typing settles and drops the last search's games at once

Status: Accepted. Recorded from code comments, 2026-12-12.

## Context
A game database can hold millions of games, and a search by a name typed letter by letter may
take seconds per letter. When a new search was sent while the last search's games stayed on
screen until the answer came, the list and the pager under it jumped to the new search's size
when it arrived.

## Decision
- `DatabasePage::typed` waits after a filter is typed in: `NAME_WAIT` (120 ms) for the player and
  event, `kchess_ui_data::player_search::SEARCH_WAIT` (250 ms) for the others. It then sends the
  search only if it differs from the one already asked (`asked`). A search sent by any other way
  (`DatabasePage::load`) drops the waiting one.
- Only names wait less: a half-typed name lists a correct, wider match, while a half-typed piece
  pattern or move limit lists the wrong games, and a search that replays games takes long enough
  that a shorter wait gains almost nothing.
- `DatabasePage::reload` clears the games and the total and goes back to the first page before
  sending the search, rather than keeping the last search's games until the answer.
- Typing in a text filter keeps the last answer's games until the next answer comes
  (`DatabasePage::typed` does not clear them), where a choice clears them
  (`DatabasePage::reload`): cleared at each key, they flashed the loading line at each key.
- Guess the move's "From your databases" card follows the Database page's text filters: typing
  in its player field keeps the last answer's games until the next answer comes
  (`DatabaseFinder::load` does not clear them).

## Consequences
Typing is answered a short wait after the last key, not per letter. The list is empty while a new
search from a choice runs, instead of showing games that no longer match; while a filter is typed
in, the last answer's games stay until the next answer. While a name is typed at medium speed, the
list changes about three to four times more often than with the longer wait, for about 0.2 to 0.3 s
more processor time per name, or about 1.2 s with a structure or theme also chosen.

## Where
- `crates/kchess-page-database/src/search.rs`: `DatabasePage::typed`, `DatabasePage::reload`,
  `DatabasePage::load`, `NAME_WAIT`
- `crates/kchess-page-database/src/follow.rs`: `DatabasePage::subscribe_inputs`
- `crates/kchess-ui-data/src/player_search.rs`: `SEARCH_WAIT`
- `crates/kchess-page-practice/src/guess_db.rs`: `DatabaseFinder::new`, `DatabaseFinder::load`
