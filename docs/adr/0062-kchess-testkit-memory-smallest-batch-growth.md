# 0062. A memory benchmark judges bytes kept per cycle by the smallest batch's growth

Status: Superseded on 2026-12-25. Recorded from code comments, 2026-12-09.

The benchmark `a_long_connection_with_calls_in_flight` and the test of this rule went first, then
`kept_per_cycle`, which nothing called any more. The measurements below still hold for a new
benchmark of the kind.

## Context
Memory the cycles keep grows every batch by about the same amount; a map or buffer sized by the
work grows to its working capacity in a few steps, in whichever batches first need it, and leaves
the others flat. The median batch still landed on such a step when three of six batches held one
(CI's coverage build): `a_long_connection_with_calls_in_flight` read 33 and 49 B "per cycle" by
the median though the heap only stepped up to its working size. A real leak, 432 B a cycle (an
idle timer, since fixed), grows every batch of 40 by about 17 KiB.

## Decision
`kept_per_cycle` takes the smallest growth between successive settled samples, divided by the
cycles per batch, instead of the median.
