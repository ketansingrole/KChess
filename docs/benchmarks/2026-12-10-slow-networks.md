# Lichess on slow and unsteady networks (2026-12-10)

How the Lichess client copes with a 3G link and with hotel Wi-Fi that resets or silently drops
connections, measured over real sockets, and what changed.

## How it is measured

`crates/kchess-core-lichess/tests/lichess/lichess_bad_networks.rs` puts a keep-alive HTTP/1.1
server in place of Lichess behind a TCP proxy that delays, throttles, resets (RST) or silently
blackholes connections. The client is the app's own (`http_client_builder`, `Policy::new`'s 30 s
deadline, one request at a time), so a dead socket in reqwest's pool is met as the app meets it.

```sh
cargo test -p kchess-core-lichess --test lichess bad_networks -- --ignored --nocapture --test-threads=1
```

| Scenario                      | Link                                                   | Load                       |
| ----------------------------- | ------------------------------------------------------ | -------------------------- |
| 3G polling                    | 150 ms each way, 50 KB/s down, 16 KB/s up              | one read every 0.5 s, 20 s |
| 3G large answers              | as above                                               | 256 KB to 2 MB, one by one |
| Hotel: resets                 | 3G link, every connection reset every 2.5 s            | one read every 0.25 s, 30 s |
| Hotel: roam                   | clean; at 5 s every connection goes dead silently, and new ones too for 5 s | one read every 0.5 s, 60 s |
| Stalled stream                | the event stream's connection goes dead after 10 s     | one stream                 |

"Longest without an answer" is the longest time between two answered reads: how long a page
looks frozen.

## Results

| Scenario                  | Before                                         | After                                         |
| ------------------------- | ---------------------------------------------- | --------------------------------------------- |
| 3G polling                | 0/40 failed, p50 0.35 s, 40 sent               | the same, 40 sent                             |
| 3G, 1 MB answer           | read in 22 s                                   | read in 22 s                                  |
| 3G, 1.5 MB answer         | **failed** at 30 s                             | read in 33 s                                  |
| 3G, 2 MB answer           | **failed** at 30 s                             | read in 44 s                                  |
| Hotel: resets             | **13/120 failed**, 114 sent                    | 0/120 failed, 127 sent                        |
| Hotel: roam               | 2/120 failed, p95 26 s, **frozen 30.5 s**      | 0/120 failed, p95 2.1 s, frozen 5.5 s         |
| Stalled stream            | noticed after 41 s                             | noticed after 18 s (follow-up, ADR [0156](../adr/0156-kept-alive-lichess-streams-stall-sooner.md))      |

## What changed

- **A read whose connection breaks is sent again.** Lichess requests were never sent twice, so
  each read that met a reset failed. A `GET` or `HEAD` whose connection broke before any answer
  (`NetError::never_answered`, the rule downloads already used) is sent again after 0.2 s, then
  1 s. A move, a challenge or any other request that changes something is still sent once.
- **A read with no answer after 5 s is sent again beside the first.** (Taken out in the third
  round: Lichess asks for one request at a time, and over HTTP/2 the copy went down the same dead
  connection.) After a roam, two reads
  waited on dead pooled connections for the whole 30 s deadline, holding both of the policy's
  lanes, and every Lichess request queued behind them. The first attempt keeps running, so a
  slow answer is not thrown away; whichever answers first is taken, at most two more sends,
  all within the deadline. A provider's long poll is left alone. With a 5 s outage, 5.5 s is the
  floor: nothing can answer before the link returns. A shorter wait only sends more duplicates
  for slow answers; 3G polling sent none at 5 s.
- **An ordinary answer is cut off by silence, not by length.** Its body had 30 s in all, so a
  3G link failed every answer over about 1.4 MB while it was still arriving. It now may go 30 s
  without a chunk, and take 5 minutes in all.

## Second round

- **A live stream gave up after six failed reconnects** (waits of 1, 2, 4, 8, 15 and 15 s), so a
  network down for 45 s left a game Disconnected until the player reconnected by hand. A failure
  for now (offline, timed out, stalled, Lichess unavailable) now keeps reconnecting for ten
  minutes, as other Lichess requests do, and a reconnect waiting out its backoff goes as soon as
  the core hears the network is back (`Connectivity::back_online`)
  (`the_event_stream_rides_out_a_long_outage_and_reconnects_once_the_network_returns`: still
  reconnecting after a two-minute outage, connected within 2 s of the network's return; before,
  Disconnected after six tries).
- **The seek stream** sends a keep-alive every 10 s (lila `BoardApiHookStream.scala`), so each
  stream's stall deadline now follows its own interval: 22 s for the event and game streams, 31 s
  for the seek (ADR [0156](../adr/0156-kept-alive-lichess-streams-stall-sooner.md)).
- **Chess.com** had one 60 s limit for a whole request and asked again only on a 429. An answer
  now has 60 s to start and may then go 60 s without a chunk (ten minutes in all), and a read
  whose connection broke is asked again after 0.2 s, then 1 s
  (`a_read_is_asked_again_when_its_connection_breaks`,
  `an_answer_still_arriving_is_read_past_the_deadline` in `chesscom.rs`, both failing before).
- **Explorer and tablebase lookups** already stop when their page moves on: the explorer drops
  the call, which ends its request to Lichess. Nothing pinned it;
  `a_lookup_its_caller_leaves_stops_asking_lichess` does now.

## Third round: one request at a time, over HTTP/2

Lichess's API documentation says "Only make one request at a time". KChess ran two ordinary
requests at once, released each one's place when its headers arrived, ran sixteen lookups at once
per origin, and since the first round sent a slow read again beside itself. The scenarios above
ran over HTTP/1.1, but lichess.org answers over HTTP/2, where every request shares one connection.
So the harness now also serves Lichess over HTTP/2 (`bad_networks_http2_*`).

| Scenario (HTTP/2)         | Before                                                    | After                                     |
| ------------------------- | --------------------------------------------------------- | ----------------------------------------- |
| 3G polling                | 0/40 failed, p50 0.34 s                                   | the same                                  |
| Hotel: roam               | **110/120 failed**, only 10 reached Lichess: it was never asked again | 0/120 failed, frozen 20.2 s   |
| Stalled stream, next read | noticed after 18 s, next read **failed** after 30 s       | noticed after 16 s, next read in 0.02 s   |

A read that timed out left its HTTP/2 connection in the pool, and every later request went down
the same dead connection, the copy sent beside it included.

- Every client now pings an HTTP/2 connection silent for 10 s while a request is open, and drops it
  when the ping goes unanswered for 10 s. That timeout counts as a connection that died, so the read
  is sent again (`a_connection_its_ping_found_dead_never_answered`, failing before).
- One ordinary request at a time, holding its place until its body is read, with one game action
  beside it; one lookup at a time per origin; nothing is sent beside itself (ADR [0157](../adr/0157-lichess-asked-one-thing-at-a-time.md)).

Over HTTP/1.1 the roam scenario goes back to 1/120 failed and 30.5 s frozen. Nothing pings an
HTTP/1.1 connection, so the read in flight waits out its deadline. The other HTTP/1.1 scenarios
are unchanged: 3G polling 0/40 failed; resets 0/120 failed, 138 sent; large answers as before;
the stalled stream noticed after 18 s.

Every scenario now fails past its limit, and the `Bad networks` workflow runs them nightly.
`docs/bad-networks.md` explains how to try the app itself on a network made bad on purpose.

## Left as it is

- **A dead live stream took 41 s to notice** (the 45 s stall deadline). The event and board game
  streams send a keep-alive every 7 s, so they now stall after 22 s (ADR [0156](../adr/0156-kept-alive-lichess-streams-stall-sooner.md)) and a dead one is
  noticed after 18 s. TV and watched games keep 45 s: they have no keep-alive.
- reqwest's own socket settings already suit these networks: TCP keep-alive after 15 s idle,
  every 15 s, 3 probes; `TCP_USER_TIMEOUT` 30 s on Linux; idle pooled connections dropped after
  90 s.
- Downloads already resume and resend, and were not measured here.
