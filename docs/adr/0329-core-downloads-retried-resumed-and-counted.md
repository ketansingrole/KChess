# 0329. Core downloads retry a brief server failure, resume only what is provably the same file, and count all their traffic

Status: Accepted. Recorded from code comments, 2026-12-11.

## Context
The verified downloads of the core (the managed engine, the voice model, the puzzle database) and
their metadata must be bounded in size and time, stop the moment the caller cancels, and count
every request and byte as network use. A single hiccup at the host (a 502, 503 or 504, a 429 with
a short `Retry-After`, a connection that failed before any answer) should not fail a download.
A large body whose connection drops part way should not fetch the bytes already received again,
however often it drops while the download still advances, but resuming is only safe when the rest
provably belongs to the same file: a weak ETag cannot be used with `If-Range`, a server answering
`If-Range` for a changed file sends it whole (`200`), and a coded body's length
(`Content-Encoding`) is not the file's. A gzip-coded transfer would also make the length wrong as
a progress total and the digests not those of the published file.

## Decision
- `client` never asks for gzip; it connects within `CONNECT_TIMEOUT`, and `silence`, when given,
  ends a download whose server stops sending for that long (`SILENCE`, 60 s). A file a person can
  cancel has no total deadline. The engine and the voice model have no cancel button, so a server
  that trickles would hold them until the app closes: `LONGEST_COMPONENT_DOWNLOAD` (one hour)
  ends them as `TimedOut`, and trying again starts afresh. They once had 300 s, so a link under
  1.4 Mbit/s could never finish their 50 MB; an hour allows for 0.12 Mbit/s.
- `open` sends through `send_retrying`: three attempts in all, waiting `SEND_WAITS` (1 s, 3 s)
  or a 429's `Retry-After` up to `MAX_RETRY_AFTER` (10 s), whichever is longer. `retry_wait`
  retries only 502, 503, 504, such a 429, and a connection that never answered (not a timeout);
  every other answer, a 404 included, comes back at once, and after the last attempt the caller
  gets that attempt's answer as if it had sent once. `deadline` bounds all attempts together,
  as one request timeout bounded a single one: each gets the time left, and no wait runs past it.
- `Resumable` resumes only when `resume_terms` found a whole `200` naming its length, offering
  byte ranges, with no `Content-Encoding`, and a validator: a strong `ETag`, else
  `Last-Modified`. It asks with `Range` and `If-Range` from the byte reached, after each of
  `RESUME_WAITS_IN_SECONDS` (1, 3, 8, then every 15) in turn, and accepts only a `206` whose
  `Content-Range` is exactly the rest of that length. A refused connection, a 5xx or a 429 means
  "not yet" and takes the next wait (a 429's `Retry-After` when longer, up to `OUTAGE_COVERED`, once);
  anything else ends the read with the connection's failure. No attempt starts once one outage has
  lasted `OUTAGE_COVERED` (120 s) and its waits, so a router restarting or a laptop changing
  networks does not lose the file, and a dead link is still reported, and no wait runs past the deadline. The waits start again once
  `PROGRESS_RENEWING_WAITS` (1 MiB) more has arrived since they last did, so a 300 MB file is not
  given up for its many drops, while a server that sends a few bytes and drops runs out of them: at
  most eleven resumes for each MiB received. A cancel ends a wait at once, and meanwhile the
  download is still running, at the bytes it reached. A body
  timed out past its deadline (`ran_out_of_time`) has run out of time and is not resumed; the
  deadline bounds resumed requests as a request timeout bounds the first.
- `Body` counts its requests (each resume actually sent included) and bytes in its `Drop`, so
  traffic is counted however the read ended; `open` counts the requests of an answer it refuses.
- `Wording::network` makes a failed request `Offline`, or `TimedOut` when it timed out, so a
  caller says to check the connection only when the connection failed.

## Consequences
Turning gzip on breaks resuming, progress and digests. A new retried status, a longer
`Retry-After` or a looser resume check must keep the rest of a download provably the same file
and within its deadline. Counting traffic anywhere but `Body`'s `Drop` misses reads that fail
or are cancelled.

## Where
- `crates/kchess-core-base/src/download.rs`: `client`, `CONNECT_TIMEOUT`, `Wording`, `Body`,
  `open`, `SEND_WAITS`, `MAX_RETRY_AFTER`, `send_retrying`, `retry_wait`, `RESUME_WAITS_IN_SECONDS`,
  `OUTAGE_COVERED`, `SILENCE`, `LONGEST_COMPONENT_DOWNLOAD`,
  `PROGRESS_RENEWING_WAITS`, `Resumable`, `resume_terms`
