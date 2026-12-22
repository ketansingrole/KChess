# 0733. Team text arguments carry Lichess's limits

Status: Accepted. Recorded from code comments, 2026-12-12.

## Context
Lichess asks a join request to a team that reviews who joins for 30 to 2,000 characters. Searches
and entry passwords are limited to 100 characters, and an empty search lists the most popular teams
(0664). The limits count UTF-16 units, as Lichess measures text (0450).

## Decision
The arguments check their text as they are made, so a frontend cannot send what the core would
refuse ([0253](0253-contract-arguments-are-parsed-by-their-deserialize.md), on contract arguments). `TeamJoinMessage` is trimmed and holds 30 to 2,000
characters. `TeamQuery` is trimmed and holds at most 100, and may be empty. `TeamPassword` is kept
as typed and holds at most 100.

## Consequences
Raising or lowering a limit follows Lichess, not KChess.

## Where
- `crates/kchess-contracts/src/check/teams.rs`: `TeamQuery`, `TeamJoinMessage`, `TeamPassword`
