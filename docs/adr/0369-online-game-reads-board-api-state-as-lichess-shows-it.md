# 0369. An online game's state is read as lichess.org shows it, inferring what the Board API leaves out

Status: Accepted. Recorded from code comments, 2026-12-11.

## Context
The Board API's game state carries moves, clocks, offers and a status name, but not everything
lichess.org shows a player. It sends no berserk event: berserking in an arena halves the player's
clock, and only the next state shows it. Lichess starts a clock only once both sides have moved;
until then each side has a first-move timer and the clocks hold at their starting time. A new
move answers any takeback request. Correspondence games allow only 1, 2, 3, 5, 7, 10 or 14 days
per move. A finish's status name (`mate`, `resign`, `outoftime`, ...) can contradict the winner,
or be one KChess does not know.

## Decision
- In a tournament, a state showing the player's clock at most half its initial time plus a
  second's grace, before the player's first move, marks the game berserked.
- The clocks tick only when the game runs and at least two moves are played; the first-move
  deadline is the expiration's time to move less its idle time, never below zero.
- An opponent's move clears any takeback offer.
- A finished game is kept for a rematch with its days per move only when Lichess allows them.
- `outcome_line` says who won, and adds how only when the status fits the result (a decisive
  status for a win, a drawn one for a draw, `outoftime` for either); an aborted game says so, and
  an undecided game with no fitting status is "Game over". An aborted game has no result; any
  other finish without a winner is a draw.

## Consequences
A change to these reads should match what lichess.org shows. The berserk grace and the two-move
rule are Lichess's, not tuned here.

## Where
- `crates/kchess-domain/src/online_game/events.rs`: `Run::read_state`, `Run::finish`, `outcome_line`, `a_halved_clock_before_the_first_move_is_a_berserk`
- `crates/kchess-domain/src/misc/constants.rs`: `CORRESPONDENCE_DAYS`
