# 0135. A game asked for is checked by the core's own validators before it is started

Status: Accepted. Recorded from code comments, 2026-12-10.

## Context
`startOnline`'s validators reject null fields and numbers that are not whole. The find-a-game
form holds its numbers as floats. Lichess's computer is an opponent in place of a player, and
its games are never rated.

## Decision
The form becomes an `OnlineOptions` in `Form::options`, a rematch in `rematch_options`. `whole`
turns each number into a whole one or refuses it with the same words the validator uses, so 1.5
minutes is never sent as 1. `OnlineGameOptions::new` then runs the contract type's validation and
a refusal is shown as a notice, without a call. A computer game sets `ai_level` instead of a
target and is sent unrated.

## Consequences
A number of the form or of a rematch is never cast with `as`: a cast would hide a fraction. The
link for a friend is built over `Form::options` too (`link_options`).

## Where
- `crates/kchess-page-online/src/state/mod.rs`: `Form::options`, `rematch_options`, `whole`,
  `OnlineState::start`
- `crates/kchess-page-online/src/game_link.rs`: `link_options`
