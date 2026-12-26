# 0110. Online play's writes never repeat, and watching answers a session that stops only itself

Status: Accepted. Recorded from code comments, 2026-12-10.

## Context
Online play sends moves and chat to Lichess, where a write repeated after a lost answer would
play a move or say a line twice, and a reply from a notification can arrive after the game has
moved on. Watching TV, broadcasts and games opens streams a frontend replaces often, so a stop
can arrive after the next watch began. Lichess also decides what a player may see: it shows
players the spectators' chat only once their game is over.

## Decision
- `resumeOnline` reattaches to a game in progress on any connected account. `assistanceStatus`
  says whether engine, review and explorer help is lent now; `online:assistance` reports each
  change.
- A correspondence reply from a notification: `correspondenceTurn` answers how many moves were
  played in a game still on the account's move at `fen`; `playCorrespondence` sends the move
  only while it is still that account's move at `fen` after those `plies`, and only once.
- `onlineChat` answers the chat of the game on the board, or of the one that last ended there,
  only with the chat setting on: the players' room, then, once the game is over, the
  spectators', left out when Lichess cannot tell it. `sendChat` never sends a line again: one
  whose answer was lost is looked for in the chat instead. `presence` answers online, playing and
  signal for the game in progress.
- `createGameLink` makes an open challenge any two players can join, made by `options.account` so
  that account can withdraw it; the clock, variant and rating come from `options`. Options naming
  an opponent (a target or a computer level) are refused; a colour in the options is dropped,
  because whoever opens a colour link plays that colour. `cancelGameLink` answers `false` when
  Lichess no longer has it (someone joined, or it expired): `Lichess::cancel_game_link` reads
  Lichess's not-found answer as `Outcome::Done(false)`, nothing was withdrawn, and any other
  failure stays an error. The page drops the link from view on either answer; an error once kept
  it on the page for good, with nothing left to withdraw. `showChallenge` reads a challenge by
  its link as `account`; one still open to the account joins the pending challenges, where it is
  accepted or declined. `ongoingGames` lists the connected accounts' games most urgent first;
  `openGame` opens one on the online board.
- Watching: `watch` replaces what was watched and reports on `watch:frame`; `watchBroadcast`
  and `watchBroadcastTour` report on `watch:broadcast`, the tour's rounds each under its own
  round (`group_id` follows the tour's group); `watchPlayersGames` and `watchGames` report on
  `watch:games`. Each answers its session; `stopWatching` with a session, and `stopGames`, stop
  that session only, never one begun after it.
- Broadcast listings: `officialBroadcasts` answers those with a round on or to come, best first,
  then the last finished; `userBroadcasts` is newest first, a page at a time, and a connected
  account sees its own private ones too; `currentSimuls` the running simuls, then those still
  taking players. `setBroadcastAlert` alerts the player when a tournament's rounds start, every
  round or `round_id` alone, announced on `broadcast:round-started`; a round already under way is
  not announced. `updateBroadcast` replaces the whole tournament; `pushBroadcastRound` is for a
  round with no source of its own; `resetBroadcastRound` removes every game of the round.
- Moves are serialised across every window (`MoveInFlight`): while one is unanswered, another is
  refused, never queued, so it cannot land on a later position nobody chose it for. A move or an
  action is sent once on the interactive lane; an ambiguous answer is an error, never a retry.
- A correspondence reply's turn (`turn_at`) is read in two steps: `/api/account/playing` gives
  whether it is the account's move and the placement, then the game's board stream opens with
  the game in full, whose move count tells a later turn at the same position apart. That stream
  never ends, so the read stops at its first record. A game that moved on, even back to the same
  position, refuses the reply.
- `chat` keeps the players' room's last 200 lines (a user cut to 40 UTF-16 units, a line to 400),
  then, once the game is over, the spectators'. Lichess shows a player the spectators' room only
  then (`Round.getWatcherChat`) and streams it only to a bot, since during the game spectators
  could tell the player what to play. The board reads the chat whenever the game's stream starts,
  as Lichess never sends again what the stream missed, and once the game ends; nothing else asks
  again, so each room is read again (`read_again`) while Lichess does not answer. Both rooms are
  read at once. The spectators' room is a courtesy: when it cannot be read, the failure is
  logged, the players' lines come alone, and the board keeps the spectators' lines it shows.
- The chat of the game that last ended on the board stays open after it is over (`chat_login`).
- "+15 seconds" sends `ADDED_SECONDS` (15) to `/api/round/{id}/add-time/{seconds}`, the time
  Lichess's own button gives.
- A watched game that finishes reports `watch:state` `Ended` for its session; `kchess-cli watch`
  ends on it (or on a broadcast round's end, an error or Ctrl-C). Without it a script reading the
  lines would wait for ever, so the core keeps reporting it.

## Consequences
A retry added to a move, a correspondence reply or a chat line must first learn whether the
earlier one went through. A stop must keep naming its session, so a late stop never ends a newer
watch.

## Where
- `crates/kchess-contracts/src/core_api.rs`: `OnlineApi`, `SpectateApi`
- `crates/kchess-core/src/facade/online.rs`
- `crates/kchess-core/src/facade/spectate.rs`
- `crates/kchess-core-lichess/src/lichess/online/session/play.rs`
- `crates/kchess-core-lichess/src/lichess/online/session/play.rs`: `MoveInFlight`, `OnlineSession::move_uci`, `OnlineSession::turn_at`, `OnlineSession::chat`, `OnlineSession::chat_login`, `OnlineSession::send_chat`, `ADDED_SECONDS`
- `crates/kchess-domain/src/online_game/shared.rs`: `Shared::unconfirmed`
- `crates/kchess-core/tests/core/simulation/chat.rs`: `simulate`
- `apps/cli/src/main.rs`: `watch_frames`
- `crates/kchess-core-lichess/src/lichess/watch/listings.rs`: `official_broadcasts`, `shown_round`, `user_broadcasts`, `current_simuls`
- `apps/gpui/src/notifications/move_reply.rs`: `turn`, `send`
- `crates/kchess-page-online/src/state/tests.rs`: `a_lost_move_is_never_sent_again`
- `crates/kchess-core-lichess/src/lichess/play.rs`: `Lichess::create_game_link`,
  `Lichess::cancel_game_link`, `Lichess::show_challenge`
- `crates/kchess-core-lichess/tests/lichess/lichess_play.rs`:
  `a_game_link_is_made_and_withdrawn_as_the_account` (a link Lichess no longer has answers `false`)
- `crates/kchess-page-online/src/game_link.rs`: `OnlinePage::cancel_game_link`
