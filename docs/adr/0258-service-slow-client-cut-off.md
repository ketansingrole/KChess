# 0258. A client that falls behind loses only progress events, or is cut off and reconnects

Status: Accepted. Recorded from code comments, 2026-12-10.

## Context
Each client has a bounded queue of outgoing frames (`QUEUED_FRAMES_PER_CLIENT`, 1,024). A client
that reads slowly must not hold the core's memory or block other clients, but it must not miss an
answer or a state change either (`docs/shared-core.md`, Backpressure). A client that stops reading
can also hold a write open forever.

## Decision
`ServiceHost::send` drops a progress event (`CoreEvent::coalesced`) when the queue is full; for any
other event, a terminal update included, it cuts the client off, and the client reconnects to
read the state afresh. A cancelled call whose answer does not fit cuts the client off the same
way. When a connection ends, `serve_client` does not flush a cut-off client's queue, nor one whose
writer already failed; otherwise it gives the queue `FLUSH_DEADLINE` to flush and then aborts the
writer, so what the client started still ends.

An event is terminal (`CoreEvent::is_terminal`) when no later update follows to carry its state:
an analysis update marked `done`, a watched game's `finished` frame, and a puzzle database, game
database or tablebase progress in a terminal phase. A terminal update is never coalesced. The voice
model's download (`voiceModelInstall`) has no terminal progress event: every `voicemodel:progress`
may be dropped, because the method's answer ends the download.

## Consequences
Only events that a later one supersedes may be dropped. A cut-off is immediate, not after a
deadline, so a client must handle reconnecting at any time.

## Where
- `crates/kchess-service/src/server.rs`: `ServiceHost`, `serve_client`
- `crates/kchess-contracts/src/events.rs`: `CoreEvent::coalesced`, `CoreEvent::is_terminal`
