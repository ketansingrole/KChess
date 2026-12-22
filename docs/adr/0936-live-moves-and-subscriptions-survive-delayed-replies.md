# 0936. Live moves and subscriptions survive delayed replies

Status: Accepted. 2026-12-15.

## Context

A second window could send a different move between an HTTP success and the next board update.
A snapshot requested before reconnect could also consume the registration of its replacement.
The client and service bounded calls but queued results and events were limited by count alone.

## Decision

- Keep the in-flight exclusion from ADR 0919 and reserve the live position under the session
  lock before sending. Recheck the game stream and account after authentication. A changed move
  line, including a takeback, clears the reservation. Repeated positions and clock updates keep
  it. A definite provider refusal permits a new choice. On an ambiguous failure reconcile with
  the provider without replay. The full game a reconnected stream opens with is that answer: it
  releases an unconfirmed move, which the player may then make again. Only the current stream
  can mutate the live game.
- A local subscription token identifies one snapshot attempt. The FIFO connection pump puts
  the reconnect marker between old and new events. An independent snapshot future must present
  the current token. Only snapshot reads retry after 1, 3 and 10 seconds while still current.
  Each revision carries a complete value, so a jump needs no missing delta. Overflow asks for
  a new snapshot. A future delta protocol must check its base before applying a change.
- Extend ADR 0935 with two additional writer slots for a host reply and cancellation, and one
  extra service permit for replies when ordinary calls are full. Exhaustion while answering
  cuts the connection so pending work can settle. The same process pool covers estimated JSON
  bytes of queued service output, client results and client events. Each class has a 64 MiB
  limit per connection and all classes share 512 MiB per process. Charges follow client events
  through forwarding. This excludes allocator overhead, frame scratch buffers and values
  already taken by application code.

## Verification

- The online fixture accepts a move, delays the stream, repeats the clock, then advances the
  game. Both old and current callers are refused while the move is pending.
- The network fixture holds two replies around a reconnect. An old high revision cannot hide a
  new low revision. A failed read stops retrying when its subscription changes.
- Run the sustained service check with
  `cargo test -p kchess-service --test service a_stalled_window_for_one_minute -- --ignored --nocapture`.
  On macOS the local test delivered 1,413,080 ownership changes in one minute while a second
  client made 11,039 calls. Its slowest timed call took 11.03 ms. The stalled queue had 1,024
  updates and one recovery marker. Peak resident size reported by time for the test command
  was 156,909,568 bytes. This is a single debug workload.
