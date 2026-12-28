# 0435. An opening drill expects the most played move and answers with the popular replies

Status: Accepted. Recorded from code comments, 2026-12-11.

## Context
Beyond an opening's named line, a drill continues from the opening explorer's moves for the
position. The player should learn the main move; the opponent should vary, but not into moves
almost nobody plays.

## Decision
`opening_replies` orders the explorer's moves by games played, with a stable sort so equally played
moves keep the explorer's order. On the player's turn it expects only the most played move. On the
opponent's turn it picks replies in that order: at most `REPLIES_MAX` (three), stopping once they
cover `REPLIES_COVER` (80%) of the games or at the first reply played in less than
`REPLY_SHARE_MIN` (one game in twenty); the most played reply is always picked.

The drill's tree is the opening's named line, then the explorer's moves added breadth first from
its end, up to `LOOKUP_BUDGET` lookups and `EXTRA_PLIES` plies.

The lookups run one after another, so the named line is drilled meanwhile (2026-12-26). Every line
of the whole tree begins with the named line, so the position reached is in the whole tree too, and
the drill goes on from it when the tree arrives. Until then a line cannot end: at the end of the
named line the trainer waits, and nothing is counted as a line, reviewed, called due or saved as a
study, because only the whole tree says which lines there are.

When a lookup fails the named line is still drilled with what was found so far, and the trainer's
note says why: only the named line when the first lookup failed
(`text::practice::only_the_named_line`), else that some popular replies are missing
(`text::practice::some_popular_replies_are_missing`).

## Consequences
An unstable sort would make the drill's choice between equally played moves vary between runs.
The thresholds are tested through `crates/kchess-domain/tests/corpus/training.rs`.

## Where
- `crates/kchess-domain/src/training/openings.rs`: `opening_replies`, `ExplorerMove`, `REPLIES_MAX`, `REPLIES_COVER`, `REPLY_SHARE_MIN`
- `crates/kchess-page-practice/src/repertoire/drill.rs`: `Repertoire::build_drill`, `Repertoire::go_on_with_popular_replies`
