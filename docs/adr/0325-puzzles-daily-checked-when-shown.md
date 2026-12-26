# 0325. The puzzle of the day is checked again whenever Puzzles is shown

Status: Accepted. Recorded from code comments, 2026-12-11.

## Context
The Daily tab keeps the puzzle it fetched. A computer that sleeps through midnight wakes with
yesterday's puzzle on screen, and nothing that ran while it slept moved it on. Lichess's puzzle
of the day changes when the UTC day does.

## Decision
Each time the Puzzles page is shown, it asks the Daily tab's view, if it is made, to load without
forcing (`DailyPuzzle::load(false, ..)`), which fetches again only when the puzzle shown is from
another day.

The Daily tab keys the puzzle it shows by the UTC day it was fetched on (`utc_today_iso`), and once
a daily puzzle arrives it sets a timer for the end of that UTC day (`until_tomorrow`,
`DailyPuzzle::next_day`) that loads again without forcing. Loading without forcing leaves a
failed fetch on screen, with no puzzle shown, for Try again rather than asking again; a fetch
for the next day that failed while the day before's puzzle is still shown is not on screen, so
it is asked again. Going back from a linked puzzle to the day's (`DailyPuzzle::today`) clears
`loading` and fetches at once: the linked puzzle still on its way is dropped when it arrives,
because the new fetch moves `request` on.

## Consequences
Showing the page costs one day comparison, and a fetch only after the day changed. Dropping the
call from `PuzzlesPage::shown` leaves a stale puzzle of the day after sleep. A later fetch must start a new `request` turn, or a
linked puzzle answered late replaces the day's puzzle.

## Where
- `crates/kchess-page-puzzles/src/lib.rs`: `PuzzlesPage::shown`
- `crates/kchess-page-puzzles/src/daily.rs`: `DailyPuzzle::load`, `until_tomorrow`,
  `DailyPuzzle::next_day`, `DailyPuzzle::today`
