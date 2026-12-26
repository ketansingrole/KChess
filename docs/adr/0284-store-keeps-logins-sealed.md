# 0284. kchess.db stores Lichess logins only sealed; the caller seals them with the system's credential store

Status: Accepted. Recorded from code comments, 2026-12-10.

## Context
`kchess.db` can be copied by a backup, a sync tool or another program. A Lichess token found in it
in plaintext is a live login.

## Decision
The store never sees a plaintext token: `save_login` and `token_ciphertext` take and return
the sealed text the caller made with the operating system's credential store. `save_login` stores
the login and connects its account in one transaction.

## Consequences
A new path that stores a login seals it first, outside the store.

## Where
- `crates/kchess-core-store/src/store/games.rs`: `save_login`, `token_ciphertext`
