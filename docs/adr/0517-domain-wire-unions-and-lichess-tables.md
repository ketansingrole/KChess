# 0517. The domain's wire unions carry fixed meanings, and its Lichess tables are Lichess's own

Status: Accepted. Recorded from code comments, 2026-12-11.

## Context
The string unions in `crates/kchess-domain/src/misc/constants.rs` cross the wire between the core
and every frontend; the contracts re-export them (`crates/kchess-contracts/src/types/mod.rs`,
`crates/kchess-contracts/src/error.rs`). A frontend acts on a value without any other text to
read, so what each value means is a contract the name alone does not show. Several of the
file's tables copy what Lichess itself offers, and requests built from them are refused when
they differ.

## Decision
`ErrorKind` tells a frontend which action can help (a retry, a reconnect, a copy, nothing)
without reading the error's message:
- `Offline`: Lichess could not be reached. `TimedOut`: it did not answer in time.
  `RateLimited`: it asked for fewer requests for a while.
- `Login`: the account's login no longer works or lacks a permission; the action is to
  reconnect it.
- `Refused`: Lichess refused for a reason it gave; trying again changes nothing.
- `NotFound`: what was asked for does not exist, or no longer does.
- `Unavailable`: Lichess failed or answered something unexpected.
- `NoEngine`: no engine can run here; the action is to choose or install one.
- `Conflict`: another window changed what this write was based on; reload before writing again.
- `Elsewhere`: the game is played from another device, which Lichess gave its one stream to.
- `NoPuzzleDatabase`: the puzzle database is not downloaded; download it to train on its
  puzzles.
- `Withheld`: engine help is held back during a live game, or while Lichess has not yet been
  asked whether there is one; it is lent again once the game ends or the check answers, and the
  call can then be made again.
- `Damaged`: what KChess saved can no longer be read; it is kept as it was, for a backup to
  replace.

Other unions:
- `NotificationKind`: each kind but `Test` has its own switch in Settings. `Broadcast` is a
  broadcast round the player asked to be alerted to starting; `Following` is a player on the
  Following list starting a game.
- `SessionKind` names the unfinished game or analysis a page keeps to resume, and the played
  game a board shows; `HistoryKind` is where Game history keeps a game played in KChess (against
  the computer, two people at one board, or the chess clock), and `HistoryKind::session` the
  session it keeps its identity as.

Tables taken from Lichess:
- `TV_CHANNELS` lists the Lichess TV channels in display order, each key as Lichess's links and
  API name it, beside its label.
- `EXPLORER_RATINGS` lists the rating groups of the Lichess opening explorer, in order; the
  contracts hold it beside the check of what a lookup may ask for.
- `CORRESPONDENCE_DAYS` are the days per move a correspondence game may give.

`MAX_DOCUMENT` is the largest serialized document the core stores.

## Consequences
A change to a value's meaning is a wire change: the core, every frontend and the wire schema
change together, and a new meaning gets a new value. The tables follow Lichess: when Lichess adds
or renames a channel or a rating group, the table changes with it.

## Where
- `crates/kchess-domain/src/misc/constants.rs`: `ErrorKind`, `NotificationKind`, `SessionKind`,
  `HistoryKind`, `HistoryKind::session`, `TV_CHANNELS`,
  `CORRESPONDENCE_DAYS`, `MAX_DOCUMENT`
- `crates/kchess-contracts/src/check/lookups.rs`: `EXPLORER_RATINGS`
