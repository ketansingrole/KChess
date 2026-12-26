# 0073. libvosk stays loaded for as long as the functions taken from it

Status: Accepted. Recorded from code comments, 2026-12-09.

## Context
The function pointers copied out of libvosk stay valid only while the library is loaded.

## Decision
`Vosk` keeps the `Library` as its last field (`_library`), so it drops after `functions`.
`Functions::bind` leaves keeping the library loaded to its caller, for as long as the answer lives.

## Consequences
`_library` must stay after `functions` in `Vosk`, and no `Functions` may outlive its `Vosk`.

## Where
- `crates/kchess-voice/src/vosk.rs`: `Vosk`
- `crates/kchess-voice/src/vosk.rs`: `Functions::bind`
