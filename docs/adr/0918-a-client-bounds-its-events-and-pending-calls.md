# 0918. A client bounds its events and its pending calls

Status: Accepted. 2026-12-13.

## Context
The service bounds what it queues for each client (ADR 0258), but inside the client every
event passed through unbounded channels: from the socket reader to the handle's pump, and from
the pump to the frontend. A frontend that stopped reading (a stalled UI thread, a CLI waiting
on input) let those queues grow without limit. Calls were unbounded too: each call added a
pending answer and an outbound frame. And a call cut off by a lost connection failed as if it
had never run, though a mutation it carried may have been done.

## Decision
- Each event edge in the client is a bounded queue of `QUEUED_EVENTS` (1,024). When a queue
  is full, coalesced progress events are dropped; any other event marks the queue as having
  missed events. Nothing more is queued until there is room, and then `Reconnected` is sent
  once before the next event, so every consumer re-reads what it shows, as it already does
  after a restart. `Closed` is always delivered.
- Answers to calls never pass through the event queues, so a stalled consumer does not delay
  them.
- At most `MOST_PENDING_CALLS` (4,096) calls wait for answers. One more is refused at once
  with "Too many requests are waiting for the KChess core. Retry shortly." and nothing is
  queued for it. Cancellation, focus and suspend frames need no slot, and calls keep the
  order they were made in.
- A call that was sent and then cut off by a lost connection fails as unavailable, so
  `may_have_been_done` is true; a call refused before it was sent is not.

## Consequences
A stalled frontend holds at most two event queues of 1,024 events and 4,096 pending calls,
whatever the core sends. Missing events costs one full re-read rather than a wrong screen.

## Where
- `crates/kchess-client/src/events.rs`
- `crates/kchess-client/src/client.rs`: `MOST_PENDING_CALLS`, `unanswered`
- `crates/kchess-client/src/handle.rs`: `pump`
