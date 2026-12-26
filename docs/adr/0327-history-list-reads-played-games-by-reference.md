# 0327. The History list borrows the played games and keeps each game's opening

Status: Accepted. Recorded from code comments, 2026-12-11.

## Context
The History page's list, its filters' counts and its pages each ask for every played game, and
every game's outcome, on every frame. Copying the played games to build the list was measured at
half the cost of drawing the page with 500 games of history.

## Decision
`HistoryPage::all_games` returns references into the played games (`Vec<&PlayedGame>`), never
copies. `HistoryPage::opening` keeps each game's opening in `HistoryPage::openings`, keyed by id
and move count, because naming it replays the game.

A game's outcome is not kept. Until 2026-12-25 it was, by id and tagged with the played games'
revision; `PlayedGame::outcome` only compares a few fields and returns a static name, so looking
it up, which copied the id and the answer, cost more than asking again.

`HistoryPage::render_row` reads its game in place and copies none of it; the row's actions
(`GameMenu`) carry only the game's id and find the game by it when chosen. Before, four copies of
each listed game's moves were made on every frame.

## Consequences
Code that lists games clones only the game it opens or exports.

## Where
- `crates/kchess-page-history/src/lib.rs`: `HistoryPage::all_games`
- `crates/kchess-page-history/src/lib.rs`: `HistoryPage::opening`
- `crates/kchess-domain/src/library.rs`: `PlayedGame::outcome`
- `crates/kchess-page-history/src/list.rs`: `HistoryPage::render_row`, `GameMenu`
