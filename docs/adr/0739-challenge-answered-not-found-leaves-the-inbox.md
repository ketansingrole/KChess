# 0739. An answer to a challenge that Lichess no longer has takes it out of the inbox

Status: Accepted. Recorded from code comments, 2026-12-12.

## Context
A challenge can be withdrawn or answered elsewhere while the Lichess event stream that says so is
down. On 2026-12-03 a challenge declined as its sender withdrew it stayed in the inbox, and Lichess
refused each answer to it. [0242](0242-online-challenge-listing.md) records the listing that drops
such a challenge when the stream reconnects.

## Decision
`Core::answered` removes challenge `id` from the inbox when its answer went through, and also when
Lichess answered not found. A not-found answer reaches the caller as `ErrorKind::NotFound` with
"that challenge is no longer open" (`THAT_CHALLENGE_IS_NO_LONGER_OPEN`).

## Consequences
Accepting, declining and withdrawing a challenge all end in `answered`, so a stale challenge leaves
the inbox on the first answer to it.

## Where
- `crates/kchess-core/src/facade/online.rs`: `Core::answered`, `Core::known_challenge`
- `crates/kchess-domain/src/said/words.rs`: `THAT_CHALLENGE_IS_NO_LONGER_OPEN`
- `crates/kchess-core/tests/core/facade_online_play.rs`: `a_challenge_lichess_no_longer_has_leaves_the_inbox_on_its_answer`
