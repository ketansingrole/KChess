# 0618. An online game's stream events are read once, leniently, and sent on typed

Status: Accepted. Recorded from code comments, 2026-12-12.

## Context
Lichess's Board API streams (the game stream and the event stream) send JSON events
(`gameStart`, `gameFinish`, `gameFull`, `gameState`, `chatLine`, `opponentGone`, and others the
online game has no use for). Any field may be missing, null or of an unexpected type, and Lichess
adds new status names over time. The list of games in progress (`nowPlaying`) describes each
game in the same shape as a `gameStart`'s game. A game started on another device may not be
playable through the Board API; Lichess says so with `compat.board: false`, and leaves `compat`
out for many games. A game stream is opened for one game, whatever id its events carry. A
`gameFull`'s clock is in milliseconds. A game's `expiration` is its first-move timer.

## Decision
- The core reads each event once into `ServerEvent` and sends it on typed to frontends as
  `online:event`; an absent field crosses as `null`.
- Every field is read leniently (ADR 0312): a field of another type reads as absent, so one odd
  field never loses the rest of the event. A side reads only as `white` or `black`, anything else
  as none. A status Lichess adds later is kept as the word it sent (`Named::Other`), and a status,
  winner or colour is written back as the word Lichess sent.
- An event of a type the game does not read, or with no type, is `ServerEvent::Other`.
- `ServerEvent::for_game` stamps a game stream's events with that stream's game id.
- `GameRef::read` reads a `nowPlaying` entry as a `gameStart` names its game; one that is not an
  object reads as a game with nothing said.
- A `nowPlaying` entry is read as leniently (`PlayingGame`): any JSON reads as one, an entry that
  is not an object has none of the fields, and a field of another type reads as absent.
  Lichess's computer opponent is `opponent.ai`, its level; a level
  of 0 is no level and the opponent is a player (`computer_level`).
- `GameRef::board_compatible` refuses a game only when Lichess says `compat.board` is false.
- The online page offers Play only for a game in progress that Lichess lets the Board API play
  (`OngoingGame::playable`); the others read "played elsewhere" and are watched.

## Consequences
A reader of these types treats every field as possibly absent. A new event type needs a variant,
or it arrives as `Other`. Changing a field's name or type changes the `online:event` wire schema.

## Where
- `crates/kchess-domain/src/online_game/server.rs`: `ServerEvent`, `ServerEvent::read`, `ServerEvent::for_game`, `GameRef`, `GameRef::read`, `GameRef::board_compatible`, `Clock`, `Expiration`, `lenient`, `lenient_color`
- `crates/kchess-contracts/src/events.rs`: `OnlineEvent`
- `crates/kchess-core-lichess/src/lichess/online/session/play.rs`
- `crates/kchess-core-lichess/src/lichess/online/ongoing.rs`: `PlayingGame`, `PlayingFields`,
  `computer_level`, `ongoing_game`
- `crates/kchess-page-online/src/lists.rs`: `ongoing_row`
