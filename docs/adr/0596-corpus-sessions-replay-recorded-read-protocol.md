# 0596. The corpus drives the typed game sessions through the recorded read-by-read protocol

Status: Accepted. Recorded from code comments, 2026-12-12.

## Context
The recorded suites drove the game sessions (computer game, local game, archive) one transition at
a time. A transition took the state, and its runtime, as JSON with its input and the host reads
supplied so far, and answered either the finished transition
(`{done: {value, state, runtime, written, effects}}`) or the next read it lacked
(`{read: kind}`); the host then asked again with one more read. The typed sessions instead take
what the frontend knows as plain values (`Host`, `archive::Host`), all at once, and report no
written fields.

Within a recorded case every read of one kind answered the same, so the first answer of a kind is
the host's value.

The recorded suites wrote a saved game as the object it was made from (the game's snapshot, or
the stored entry) as it was read, with the fields the archive set overwritten in place.

## Decision
The corpus adapter replays that protocol over the typed sessions. Its `Reads` takes the reads each
transition makes in the order it makes them; the first one missing is answered as `{read: kind}`,
and a malformed one is an error. The host each typed call receives is built from the first answer
of each read taken (`Reads::archive_host`).

An answer leaves out the written fields, which the typed sessions do not report. Until 2026-12-25
the adapter worked them out from the state and effects the same answer already holds, so they
checked the adapter and not the sessions; the 2,784 session digests were then rewritten without
them, straight after a green run and with nothing else in an answer changed.

A saved game's JSON is the source object it was read from with only the fields the archive set
replaced (`Spread`, `FRESH_SAVE_FIELDS`), not the typed `PlayedGame` written whole.

## Consequences
A change to the order in which a session reads its host changes which read the corpus asks for
first, and the recorded answers then disagree. Should a recorded case ever answer one read kind differently on two asks, the first-answer host would no longer match it.

## Where
- `crates/kchess-domain/tests/corpus/sessions.rs`: `Reads`, `transition`, `Spread`,
  `FRESH_SAVE_FIELDS`
