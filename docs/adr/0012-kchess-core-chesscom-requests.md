# 0012. Chess.com requests are sent one at a time, retried after a rate limit, and conditional

Status: Accepted. Recorded from code comments, 2026-12-09.

## Context
Chess.com's public API (`api.chess.com/pub`) needs no login, and asks API clients to send requests one at a time. It rate-limits with 429. A month of a very busy player is a few megabytes.

## Decision
Every request waits its turn on `Chesscom::turn`. A 429 waits as long as the answer asks (capped at `MAX_RETRY_WAIT`) and is tried again up to `RETRIES` times; only reads are sent, so a retry can never repeat a change. A month that has ended and was read in full is not asked for again, and an unchanged month is answered `304 Not Modified` through its stored ETag and Last-Modified, so a sync reads one small list and usually one month. A request whose connection broke before any answer is sent again after each of `RESENDS` (0.2 s, 1 s).

A read names what it is for (`Wanted`). A month of a player's download (`Wanted::MonthOfDownload`) is also sent again when it goes silent or its body is cut part way, after each of `DOWNLOAD_RESENDS` (0.2 s to 30 s) while the link has been lost for less than `DOWNLOAD_PATIENCE` (120 s): the download hands over nothing until its last month, so one lost month cost every month before it. A sync saves each month as it comes and asks only for the rest next time, so it still ends at once when a month is cut. The waits hold no turn.

An answer is read up to `MAX_BODY` (64 MiB).

## Consequences
No request to Chess.com may bypass the turn (profile lookups and `player_games` downloads share it). Any write request added later would break the safe-retry argument.

## Where
- `crates/kchess-core-chesscom/src/chesscom.rs`: `module`
- `crates/kchess-core-chesscom/src/chesscom.rs`: `Wanted`, `RESENDS`, `DOWNLOAD_RESENDS`, `DOWNLOAD_PATIENCE`, `Chesscom::get`
- `crates/kchess-core-chesscom/src/chesscom.rs`: `MAX_BODY`
- `crates/kchess-core-chesscom/src/chesscom.rs`: `Chesscom::turn`
- `crates/kchess-core-store/src/store/chesscom.rs`: `Archive`, `archives`, `save_archive` (the store keeps each month's ETag, Last-Modified and whether it was read in full)
