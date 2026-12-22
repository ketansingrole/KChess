# 0554. The gzip benchmark compares the client without and with gzip on a Lichess-shaped stand-in and on lichess.org

Status: Accepted. Recorded from code comments, 2026-12-11.

## Context
The core's HTTP client accepts gzip (`http_client_builder` in
`crates/kchess-core-lichess/src/lichess/client.rs`). Whether that pays depends on how large and
how repetitive Lichess's answers are and on the link they cross: bytes saved on a slow link,
compression time on a fast one. The answers that matter are the ones the app asks for: the game
sync's export (moves, PGN in JSON, clocks, evals, accuracy, opening), a profile and a cloud
evaluation.

nginx, which serves lichess.org, compresses at gzip level 1 by default, and compresses as it
sends. A machine's load changes while it measures, so requests made one after the other would be
compared under different loads.

## Decision
- `cargo run --release -p kchess-core --example http_compression` measures the same requests made
  by the client as it was (`no_gzip`, every body uncompressed) and as it is now (gzip accepted),
  and reports the bytes on the wire, the time to the headers and the time to the whole body, as
  medians of `--runs` (5 by default).
- By default it serves a local stand-in over three throttled links (`LINKS`: bandwidth and round
  trip): one round trip before the headers, then the body paced at the link's bandwidth. The
  stand-in compresses at gzip level 1, as nginx does by default. Its game exports are random legal
  games from a fixed seed (`Xorshift`), so every run serves the same answers.
- With `live [--user <name>] [--runs 5]` it asks lichess.org itself (public endpoints, no
  sign-in), so the result is Lichess's own compression over the network the machine is on. It
  waits `LICHESS_PAUSE_BETWEEN_REQUESTS` between requests, because Lichess asks API clients to
  make one request at a time (see [0157](0157-lichess-asked-one-thing-at-a-time.md)).
- The two clients alternate run by run, the after client first on odd runs
  (`before_first_on_even_runs`), so a change in load falls on both.

## Consequences
Random legal games repeat less than real ones, so the stand-in's savings are, if anything,
understated. The stand-in compresses a whole answer before sending its headers, where nginx
compresses as it sends, so for large answers its headers come a few milliseconds late.
The live run takes at least 1.5 s per request and depends on the account named having games.

## Where
- `crates/kchess-core/examples/http_compression.rs`: `LINKS`, `Xorshift`, `export_ndjson_line`,
  `payloads`, `stand_in`, `gzip`, `before_first_on_even_runs`, `local`, `live`,
  `LICHESS_PAUSE_BETWEEN_REQUESTS`
- `crates/kchess-core-lichess/src/lichess/client.rs`: `http_client_builder`
