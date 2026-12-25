# 0043. Following reads every profile afresh every five minutes, to tell whose games are new

Status: Accepted. Recorded from code comments, 2026-12-09.

## Context
A followed player's profile tells whether they have games the last sync did not download: a play time that grew shows as new games. Saved profiles answer at once; the rest are asked of Lichess in one request per thousand players (`PROFILES_CHUNK`).

## Decision
`load_profiles` takes saved profiles first and asks Lichess only for those older than `PROFILE_FRESH_MS` (an hour), except every `PROFILES_EVERY` (300 s), when it asks for everyone. Between two such rounds it skips the players Lichess already answered for since the last one began (`profiles_answered`), for the saved read and the request alike: a return to the page asks only for new follows and for players whose request failed. The core does not save what `profiles` answers, so without this every return asked for everyone. `cause` records why each read started, for the tests.

A grown play time means new games: `LichessUser::has_games_since` compares Lichess's `played_seconds`, which grows with every finished game, with the play time the last sync saw.

## Consequences
Skipping the round of everyone would leave the New badge and Sync all's count stale for up to an hour. Between rounds a return shows ratings and play times up to five minutes old, or older when the page stays open, as a page left open always did.

## Where
- `crates/kchess-page-friends/src/lib.rs`: `PROFILES_EVERY`
- `crates/kchess-page-friends/src/lib.rs`: `FriendsPage::load_profiles`
- `crates/kchess-contracts/src/types/players.rs`: `LichessUser::has_games_since`
