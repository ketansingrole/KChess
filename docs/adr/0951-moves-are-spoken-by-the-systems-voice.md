# 0951. Moves are spoken by the system's voice, played by KChess, with the microphone deaf meanwhile

Status: Accepted, 2026-12-23.

## Context
Players who use voice input, blindfold play or a board out of sight want to hear moves. A voice of
KChess's own would be a large download in every language. Each system has one: the `say` program on
macOS, `SpeechSynthesizer` on Windows, and on Linux `espeak-ng` or the speech-dispatcher service,
either of which may be missing. With voice input on, the recognizer listens for exactly the words
KChess would say, so a spoken "knight F 3" could be played as the player's own move.

## Decision
- **The core has the words recorded, the app plays them.** The core runs the system's programs, as it
  runs every other, and answers `voiceSpeak` with the recording. The app's sound thread plays it, so the volume setting applies, a word can be cut off, and KChess knows when
  it ends. Linux without `espeak-ng` falls back to `spd-say`, which plays its own sound at the
  system's volume. It waits for ever when the service has no sound device, so every speech program is
  stopped after ten seconds. Holding the key to talk cannot cut `spd-say` off.
- **The microphone is deaf while KChess speaks**, and for a quarter of a second after, for the
  room's echo. What was half heard before is dropped. Holding the key to talk silences KChess
  instead.
- **A new move cuts off the last**, so speech never falls behind a fast game. A result waits for the
  move that ended the game, whichever is told first: an online game tells its result first.
- **Off by default**, since a screen reader already speaks the board (ADR 0324). Whose moves
  (`speakMoves`), the speed (`speechRate`) and results (`speakResults`) are settings of their own,
  apart from the game sounds. A move on a board with no opponent (analysis, two players at one
  board) is the player's, so only "All moves" speaks it.
- **Choosing a speech setting says a sample**, which is also how a missing voice is found and named.
- The words come from the catalog in the app's language; notation is read in `kchess-domain`.

## Consequences
Every move sound says who made the move (`By`). A new way to play a move goes through
`sound::move_sound`, and a new ending through `sound::end_sound`, to be spoken.

`say` is slow on a loaded Mac: 2 to 3 seconds for a move with a CI runner to itself, 4 to 9 with
its processors taken, always ending with a whole recording. Its first use is slower still, while the
Mac loads the voice: 6 to 8 seconds on an idle runner, and 9, 17 and 23 on three busy ones
(2026-12-24). A limit of ten seconds stopped it there, so the first move went unsaid. A voice program
is therefore stopped only after 46 seconds, twice the slowest measured, when it hangs: a new move
already drops the one still being made, so the wait holds nothing up. One that is stopped is told
from one that fails, since only `say` refusing a voice means that the voice is not installed. The
test that hears the system's voice runs alone (`.config/nextest.toml`).

## Where
- `crates/kchess-domain/src/aloud.rs`: `said_move`
- `crates/kchess-ui-audio/src/speech.rs`: `Speech`, `By`, `ROOM_ECHO`
- `crates/kchess-core-voice/src/voice/speech.rs`: `speak`
- `crates/kchess-core-voice/src/voice/speech/program.rs`: `LONGEST`
- `crates/kchess-ui-audio/src/sound/speaking.rs`: `Speaking`, `Playing`
- `crates/kchess-ui-audio/src/voice/mod.rs`: `Voice::mute`
- `crates/kchess-page-settings/src/speech.rs`
- `.config/nextest.toml`: `the_systems_voice_speaks_and_slower_takes_longer`
- `crates/kchess-core-voice/src/voice/speech/program.rs`: `LONGEST`, `Ran`
- `crates/kchess-core-voice/src/voice/speech/macos.rs`: `unspoken`
