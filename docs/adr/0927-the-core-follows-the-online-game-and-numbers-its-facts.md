# 0927. The core follows the online game and numbers its facts

Status: Accepted. 2026-12-13.

## Context
Each window read Lichess's game stream through its own copy of the domain's online model, so
the game's phase, moves, result and offers existed once per window. Moving that ownership
into the core starts with the core knowing the same facts, and with a test that the core and
a window reading one stream agree.

## Decision
- `GameFacts` (in the domain) is the shared part of the online model: phase, game, account,
  starting position, moves, colour, opponent, result, whether it is rated, whether the
  opponent left, and the draw and takeback offers, and whether it is a correspondence game.
  Whether a game is on (live, and so worth a question before quitting or updating) and whether
  it is the player's move are answered by the facts themselves, so every reader asks the same
  rule. Clocks as painted, the ply shown, the forms, chat and sounds stay in each window.
- The Lichess online session runs the domain's online model on every game event and connection
  report it sends, and numbers each change of the facts as a `Revised<GameFacts>`.
  `watchOnlineGame` answers the latest without asking Lichess, and `online-game:revised`
  carries each later revision.
- A core test feeds one Lichess stream to the core and, from the events the core sent, to a
  window's model, and requires the two to agree as the game is played and ends.

## Consequences
- A frontend can show the online game from the core's facts alone. The desktop's sidebar mark,
  the palette's resume entry, the question before quitting and the updater's and What's new's
  wait for a live game read the facts; with `KCHESS_ONLINE_GAME_LEGACY` set the desktop does
  not follow them and they all read the online page as before. The online page still reads the
  events itself; it moves to the facts in a later step, with the same switch kept until the
  page's tests pass on both paths.
- The CLI's `status` prints the facts as `onlineGame`, read without recovering anything.
- The core spends one model's worth of work on each online event, which is small next to
  reading the stream.
