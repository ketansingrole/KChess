# 0502. An opening's Wikibooks description and popularity are fetched when asked, read loosely and saved for a week

Status: Accepted. Recorded from code comments, 2026-12-11.

## Context
Beside the explorer, an opening page shows the line's description from the Wikibooks "Chess
Opening Theory" book and the line's popularity over time from the Lichess explorer's history.
The Wikibooks text is CC BY-SA 4.0, so KChess does not bundle it. Wikibooks is not Lichess: it
needs no Lichess login, and a failure there is no reason to ask for one (see 0202).

A Wikibooks `action=query` answer with `formatversion=2` lists its pages, but a page's position
can also be read as an object keyed `"0"`; a page that does not exist carries a `missing` field
with any value. Its plain-text extract (`explaintext`, `exsectionformat=plain`) separates sections
by two blank lines, starts with the page's own title line ("2. f4 · King's gambit"), marks a
section heading only as a short line after that gap, ends its description at reference sections
("References", "Theory table", "External links" and the like), and carries Wikibooks' editing
notes ("When contributing to this Wikibook", "This page is a stub"), which are not about the
opening.

The explorer's history gives, per month, a position's games by result. A month whose counts add
past `i64::MAX` once panicked a debug build and wrapped to a negative total in release, dropping
the month. A month with few games at the earlier position gives no honest share.

## Decision
- Both are fetched only when an opening page asks, and saved in the lookup cache like the other
  lookups, so a page seen once still shows them offline. Each is fresh for a week (`FRESH_MS`),
  a page that does not exist included. When a refresh fails, the older copy is shown; with none,
  the error is returned and the page shows no description or chart.
- A line is at most `MAX_LINE_MOVES` (200) moves, legal from the start (`legal_line`).
- `WikiPages` reads either page shape; `WikiPage::missing` is read with `present`, so any value
  marks the page missing. `description_blocks` drops the title line, turns short lines after a
  section gap into headings, stops at `STOP_HEADINGS`, skips `BOILERPLATE`, keeps at most
  `MAX_BLOCKS` blocks of at most `MAX_BLOCK_UNITS` characters, and drops trailing headings. A
  page with nothing but headings is no description (`described`).
- Popularity is, month by month, the line's last move's games over the games at the position
  before it, in Lichess blitz, rapid and classical games (`popularity`, `fetch_history`). Months
  with fewer than `MIN_MONTH_GAMES` (100) games at the earlier position are left out. A month's
  counts add saturating.
- Each position's history is saved on its own (`SavedHistory`, key `history:<fen>`), apart from
  the lines it is part of: a line's parent position is its sibling lines' parent too, and the
  child of the line before it. `HistoryKept` keeps the history as Lichess sent it when the field
  is present, null included; when it is absent, no months are kept.
- The page asks for the popularity with `AppCore::lookup`, so showing another line, or none, cancels
  it in the core (see 0119). It shares the explorer's one place with the move table (see
  [0157](0157-lichess-asked-one-thing-at-a-time.md)), and the histories of lines already left used
  to hold up the table of the line shown. Going to another
  page keeps the line, so its popularity still loads. The description does not wait in that place,
  so it runs to its end and is saved.

## Consequences
Changing a cache key (`wikibooks:`, `popularity:`, `history:`) or a saved shape orphans what is
saved. A Wikibooks change to its extract format or section names needs `description_blocks` and
its lists changed with it. Month counts must stay saturating.

A position's history that had not arrived when its line was left is not saved, so the line's chart
loads again on return.

## Where
- `crates/kchess-core-lichess/src/lichess/lookups/opening_info.rs`: `FRESH_MS`, `MAX_LINE_MOVES`, `MIN_MONTH_GAMES`, `STOP_HEADINGS`, `BOILERPLATE`, `SavedDescription`, `SavedPopularity`, `SavedHistory`, `HistoryKept`, `legal_line`, `description_blocks`, `popularity`, `WikiPages`, `WikiPage`, `described`, `PositionLookups::opening_description`, `PositionLookups::opening_popularity`, `PositionLookups::history`, `PositionLookups::wikibooks`
- `crates/kchess-page-openings/src/lib.rs`: `OpeningsPage::show_line` (`popularity_task`, dropped
  when the line changes), `tests::leaving_a_line_cancels_its_popularity_in_the_core`
