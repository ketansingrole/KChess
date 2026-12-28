# 0268. Voice model preparation is one shared task that only its limits or the core closing stops

Status: Accepted. Recorded from code comments, 2026-12-10.

## Context
Several clients may ask for the voice model at once, and any of them may go away mid-download.
A preparation that outlived the core once went on writing the voice folder while another process
opened the profile and prepared the model too.

## Decision
`ensure` starts at most one preparation, on its own task, and every caller awaits the same shared
future; its progress is emitted once to every client (`voicemodel:progress`). Dropping a caller
does not abandon the download: there is no caller to cancel it, so only a connection
lost for longer than a download waits out, the hour a download may take in all
(`LONGEST_COMPONENT_DOWNLOAD`, ADR 0329), `PREPARE_TIMEOUT` and the core closing end it. Work happens in a `.prepare-*` folder inside the voice folder that is removed on every outcome. When the unpacking times out or the core closes,
the blocking work is told to stop at its next member and awaited before the staging folder goes,
so nothing still writes into it.

The core calls `shutdown` before releasing the profile: it cancels `closing`, waits for the running
preparation, and no new one starts. Once closing, a preparation leaves the voice folder as it is.
`delete` is refused while a preparation runs, and holds the preparation's place while it removes,
so an `ensure` meanwhile fails rather than publishing into a folder being removed. `status`
checks for a running preparation again after reading the cache, since one may start meanwhile.

A failed preparation tells the person the step that failed; the cause goes in the error's detail
for the log.

## Consequences
Every path out of a preparation must clear `pending` (`finish`) and emit the profile change. Any
new blocking step must honour the cancellation token and be awaited, never detached.

## Where
- `crates/kchess-core-voice/src/voice/mod.rs`: `VoiceModelCache::ensure`
- `crates/kchess-core-voice/src/voice/mod.rs`: `VoiceModelCache::shutdown`
- `crates/kchess-core-voice/src/voice/mod.rs`: `VoiceModelCache::delete`
- `crates/kchess-core-voice/src/voice/mod.rs`: `VoiceModelCache::status`
- `crates/kchess-core-voice/src/voice/mod.rs`: `VoiceModelCache::prepare`
- `crates/kchess-core-voice/src/voice/mod.rs`: `VoiceModelCache::download`
- `crates/kchess-core-voice/src/voice/mod.rs`: `VoiceModelCache::prepare_archive`
