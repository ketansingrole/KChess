# 0345. xtask downloads with curl, gives up on a stalled server, retries any failure and checks a pinned digest

Status: Accepted. Recorded from code comments, 2026-12-11.

## Context
curl is on every CI image and developer machine. A server that does not answer, or sends almost
nothing, holds a download for ever. GitHub's release downloads have answered with a passing,
non-standard HTTP 618, which plain `--retry` takes for final. An upstream file can be changed or
tampered with.

## Decision
`download` runs curl so that it gives up on a server that does not answer in 30 s or sends under
1 KB/s for 60 s, which a slow but working connection never does, and retries each try up to three
times whatever the failure (`--retry-all-errors`). `pinned` keeps a cached copy whose SHA-256 matches the pin, fetches anything else, and removes and refuses a fetched file
that does not match, so a changed or tampered upstream file is never used.

## Consequences
Retrying every failure is safe only because the pin's digest checks the bytes that arrive: a
download not checked by `pinned` does not get that guarantee.

## Where
- `tooling/xtask/src/util.rs`: `download`
- `tooling/xtask/src/util.rs`: `pinned`
- `tooling/xtask/src/util.rs`: `a_download_that_does_not_match_its_pin_is_removed_and_refused`
