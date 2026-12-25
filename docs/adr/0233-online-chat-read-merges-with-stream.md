# 0233. A chat read's answer is merged with the lines the game stream brings, each line shown once

Status: Accepted. Recorded from code comments, 2026-12-10.

## Context
Lichess sends a game's chat lines on its stream, but sends no chat again when the stream comes
back: lines said while it was down never arrive, and the spectators' lines a dropped stream
missed are never sent again. A chat read fills them in, but its answer is not in step with the
stream. Lichess may answer before lines the stream brings after the read was asked for: replacing
the shown lines with the answer wiped those from the panel. It may also answer after lines the
stream has yet to bring: the stream brought each again later and the panel showed it twice. Before
the stream brought any line of a game, the answer may hold lines it has yet to bring (a bot's
greeting said as the game began), and lines said before the stream connected, which never come.
Lichess may leave the spectators' room out of the answer when it cannot tell it.

Lichess keeps 150 lines per room; `chat::KEPT` (200) keeps more. The stream brings lines
in Lichess's order, so lines a chat read showed ahead of the stream that come before the one it
brings now were said before it connected or while it was down, and never come. Once a game is
over, Lichess opens the spectators' room to the players.

## Decision
Every `gameFull`, first or after the stream came back, reads the chat again. A read carries the
count of lines heard per room when it was asked for (`ChatHeard`). `Chat::read` replaces the shown
lines room by room with the answer, then appends the lines the stream brought after the read was
asked for that the answer does not already end with. The answer's lines past the last one the
stream had brought are kept in `Chat::ahead`, shown now and not again when the stream brings
them; with no line heard in the game yet, any of the answer's lines may be ahead. A room the answer
lacks keeps the lines shown. Each room keeps its own latest lines (`chat::KEPT`), so a busy
spectators' room never pushes the players' lines out.

A game that ends, also while disconnected after a lost move, reads its chat again, so the players
see the spectators' room. A line the stream brings that is in `Chat::ahead` is not shown again, and
that room's lines ahead of it are dropped. Lichess gives a line no id and no time, so a repeat and a
line still on its way look the same: only within `STREAM_CATCHES_UP_WITHIN` (10 s) of the answer is
a line taken for one on its way. Later, the same words from the same player are a new line and are
shown.

## Consequences
A change to how the stream adds chat lines must keep `Chat::heard` and `Chat::ahead` in
step with it. A stream more than 10 s behind the answer shows a line twice until the next read,
rather than hiding one a player said. A line is matched by its user, text and room (`ChatEntry` equality).

## Where
- `crates/kchess-domain/src/online_game/chat.rs`: `Chat`, `Chat::line`, `Chat::read`, `ChatHeard`,
  `KEPT`, `STREAM_CATCHES_UP_WITHIN` and the tests beside them
- `crates/kchess-domain/src/online_game/facts.rs`: `GameFacts::changes_since` says when to read
- `crates/kchess-domain/src/online_game/shared/tests.rs`: `every_full_game_reads_the_chat_again`,
  `a_game_that_ends_after_a_move_was_lost_reads_its_chat_again`
- `crates/kchess-page-online/src/state/`: `OnlineState::hear`, `OnlineState::load_chat`
