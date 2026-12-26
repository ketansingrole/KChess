# 0504. A game's end sounds once, as it happens, and as a win when both sides play at the board

Status: Accepted. Recorded from code comments, 2026-12-11.

## Context
A page learns its game's state after every change, including when it opens a saved game that is
already over. Sounding the result each time the page hears of a finished game would replay it on
every later change and on opening an old game. A game where both sides play at one board has no
single player whose side the result is seen from.

## Decision
- A page keeps an `EndSound` and tells it the game's result after each change
  (`EndSound::changed`); it sounds only when the game goes from not over to over.
- A game opened as it is starts from `EndSound::opened`, so an end it already had stays quiet.
- `Sound::ending` picks Victory, Defeat or Draw as `player` saw it; with no player (both sides at
  this board), a decisive end sounds as a win.
- A live Lichess game has no `EndSound`: the change that ends it, while it is played or while its
  window is disconnected, gives one `Effect::Ended`, which sounds the end, beside the end-of-game
  notification. A game whose result was already known, or that was over when opened, gives none.

## Consequences
A page that loads or replaces its game must reset its `EndSound` with `EndSound::opened`, or an
opened finished game sounds its end.

## Where
- `crates/kchess-ui-audio/src/sound.rs`: `EndSound`, `EndSound::opened`, `EndSound::changed`, `Sound::ending`
- `crates/kchess-page-local/src/lib.rs`
- `crates/kchess-page-computer/src/record.rs`
- `crates/kchess-domain/src/online_game/facts.rs`: `GameFacts::changes_since`
