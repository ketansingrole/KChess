# 0380. Voice input is one recognizer for the app, fed in order by one task, and answers to an earlier utterance are dropped

Status: Accepted. Recorded from code comments, 2026-12-11.

## Context
The core runs a single speech recognizer session (`voiceStart`, `voiceAccept`, `voiceFinish`,
`voiceStop`), and its requests only make sense in order: audio belongs to the grammar started
before it. Several controls on screen may want voice, the owner's position changes while audio
for the previous utterance is still in flight, and opening the model and the microphone is slow:
the model downloads the first time (`voiceModelInstall`) and the microphone is opened off the main
thread. The recognizer session does not survive a lost connection to the core.

## Decision
- One `Voice` entity serves the whole app; the control that turned voice on last owns it
  (`new_owner`, `enable`), and a phrase heard is emitted to that owner as `VoiceEvent`.
- `ensure_worker` starts one task that sends every `Request` to the core one at a time, in order.
- Each utterance has an `epoch`. `reset` starts a new one; an answer, a microphone opening
  (`adopt_microphone`) or a model preparation (`open`) for an older epoch, or after the owner is
  gone, is dropped. A microphone that answers too late closes as it is dropped; `_opening`
  replaced or cleared drops its answer.
- `reset` does nothing until the microphone is open, which it is only once the model is ready: a
  new epoch before then would only drop that opening's answer and leave voice loading for good.
- `answered` acts once per finished phrase and resets only if the epoch is still the one answered,
  since the owner may already have started a new utterance.
- `install_model` drops its progress subscription when the install ends, so the progress stream
  `open` waits on ends with the download and `open` goes on to the microphone.
- On `ClientEvent::Reconnected`, `init`'s subscription resets: the recognizer session ended with
  the connection, so a listening control starts a fresh one.

## Consequences
Any new path that changes the grammar, owner or audio must go through `reset` or `disable_now`
(which bump the epoch) rather than send requests directly, and must not bump the epoch while the
model or microphone is opening. Any new asynchronous step must check the epoch and owner before
acting on its answer.

## Where
- `crates/kchess-ui-audio/src/voice/mod.rs`: `Voice`
- `crates/kchess-ui-audio/src/voice/mod.rs`: `Voice::reset`
- `crates/kchess-ui-audio/src/voice/mod.rs`: `Voice::ensure_worker`
- `crates/kchess-ui-audio/src/voice/mod.rs`: `Voice::answered`
- `crates/kchess-ui-audio/src/voice/mod.rs`: `Voice::adopt_microphone`
- `crates/kchess-ui-audio/src/voice/mod.rs`: `install_model`
- `crates/kchess-ui-audio/src/voice/mod.rs`: `init`
