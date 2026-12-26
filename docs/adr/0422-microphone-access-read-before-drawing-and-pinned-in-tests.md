# 0422. The system's microphone access is read before drawing, never in a frame, and tests pin it

Status: Accepted. Recorded from code comments, 2026-12-11.

## Context
On macOS, reading the microphone's access asks the privacy service, a round trip of about 6 ms.
The voice bar, drawn every frame, once asked it for its Privacy settings link and took the
analysis board's frames from 1.4 to 9 ms. Settings → Voice input also showed a different state on
a Mac than on CI's runners, so a layout fault in one state passed CI.

## Decision
- `host` is the only read of the system's answer. It reports itself to `slow_calls`, so an
  end-to-end test fails when a frame calls it. It is read when Settings shows the microphone or the
  window comes back, and kept for drawing.
- `privacy_settings` answers the one thing a frame needs (where the privacy settings are) from the
  platform alone, without asking the system, so the voice bar may call it while drawing.
- With `test` or `test-support`, `host`, `privacy_settings` and `ask` never touch the machine:
  they answer `Host::TEST`, and `ask` opens no system request. `Host::TEST` is "not asked yet"
  with privacy settings to open, the state that shows the most controls (Allow microphone beside
  Privacy settings). Until 2026-12-25 a test could pin another state (`Pinned`); none did.

## Consequences
A view that needs the access while drawing must keep an earlier read of `host`, not call it.
Every platform's tests lay out the same microphone state, so a layout fault shows on CI whatever
the runner's microphone says. Settings' access buttons wrap (`access_actions`): Allow microphone
beside Privacy settings ran past a 640 px window's side.

## Where
- `crates/kchess-ui-audio/src/microphone.rs`: `host`, `privacy_settings`, `ask`, `Host::TEST`
- `crates/kchess-ui-app/src/slow_calls.rs`: `call`, `drawing`
- `crates/kchess-ui-audio/src/voice/bar.rs`: the voice bar's privacy link
- `crates/kchess-page-settings/src/voice.rs`: `refresh_microphone`, `access_actions`
