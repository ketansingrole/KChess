# 0255. The shared core decides to close under the lock that admits clients

Status: Accepted. Recorded from code comments, 2026-12-10.

## Context
The service closes in two cases: no client has been connected for the idle period, or the sole
client of another release (or another protocol hash) was refused and needs this core gone so it can
start its own release's (`docs/shared-core.md`, Version check). A client of the same build may
say `hello` at the same moment. If it were welcomed into a core that is closing, it would lose its
core straight after connecting; if the core closed while a client had just been welcomed, that
client's work would end. Two builds of the same release can also differ in protocol (a development
build after the contracts changed), so the refusal names a build, not a release, in that case.

## Decision
`State` holds `closing` behind a mutex. Admission in `handle` takes that lock, returns without
welcoming when `closing` is set (the client then starts or finds the next core), and counts the
client in `active` before letting the lock go. `idle_watch` and `refuse_version` take the same
lock to decide: `idle_watch` closes only if `active` is still zero under it, and `refuse_version`
sets `closing` only when no other client is connected, then signals `shutdown` after sending the
refusal. A client welcomed at the deadline keeps the core open.

## Consequences
`active` must be incremented while `closing` is held, and every path that closes the core for
lack of clients must re-check under that lock. A client refused by a closing core waits for the
profile lock to be released, then starts its own core.

## Where
- `crates/kchess-service/src/server.rs`: `State`, `handle`, `idle_watch`, `refuse_version`, `version_refusal`
