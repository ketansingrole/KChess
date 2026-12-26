# 0125. The earlier database's plaintext logins wait to be sealed, at most three starts, then are removed with secure_delete

Status: Accepted. Recorded from code comments, 2026-12-10.

## Context
The JSON backup holds tokens already encrypted, which are stored as they are. The earlier main
database holds Lichess tokens in plaintext; sealing one needs the OS keychain, which can prompt and
can be refused. Sealed only after the import committed, a start that ended first (KChess quit at the
keychain's prompt) left accounts shown connected without a login, and their plaintext never retried.
A read of the earlier database that failed was once taken for a login gone, losing a login that was
never sealed nor removed. A plaintext copy left behind can be read by a backup, a sync tool or
another program as a live Lichess login.

## Decision
The import records each plaintext login in `legacy_logins` in its own transaction, and disconnects
its account until the login is sealed. Each start reads the logins due (`due_legacy_logins`), counts
an attempt for each, and hands them to the caller to seal with the keychain; `restore_legacy_login`
stores one, reconnects its account as it was imported, and marks its plaintext for removal in one
transaction. A login is given up on, its plaintext removed unsealed, when its account was removed or
connected again since, when it is of no account (recorded under the empty name), or after
`LEGACY_LOGIN_ATTEMPTS` (3) starts, so someone who refuses the keychain is not asked forever. A
used profile's own login of the account wins: the earlier plaintext is only removed. When the
earlier database cannot be read, nothing changes and nothing is counted; a login it no longer holds
is forgotten. `scrub_legacy_tokens` deletes the plaintext rows with `secure_delete` on, overwriting
the freed pages, and leaves the earlier games and settings; a failure is logged and tried again on
the next start. Logins whose plaintext is gone are forgotten (`forget_legacy_logins`).

The OS secret store is asked, which can show a keychain prompt, only when a login is due.

## Consequences
Recording and disconnecting must stay in the import's transaction, and a read failure must never be
treated as a login gone. The plaintext stays on disk until a start seals or gives up on it.

## Where
- `crates/kchess-core-store/src/store/import.rs`: `PlainToken`, `LegacyLogins`, `LEGACY_LOGIN_ATTEMPTS`, `due_legacy_logins`, `legacy_token`, `restore_legacy_login`, `scrub_legacy_tokens`, `forget_legacy_logins`, `record_legacy_logins`, `has_login`
- `crates/kchess-core/src/facade.rs`: `Migration::run`
- `crates/kchess-core-store/src/store/migrations.rs`: `MIGRATIONS` (`legacy_logins`)
- `crates/kchess-core/tests/core/store_import.rs`:
  `a_waiting_login_gives_way_to_what_the_player_did_since`,
  `the_json_backup_is_taken_with_its_tokens_and_both_files_are_archived`,
  `an_earlier_database_leaves_its_tokens_out_when_os_encryption_is_unavailable`
- `crates/kchess-core/tests/core/core_migration.rs`:
  `an_earlier_databases_logins_are_sealed_and_removed_from_it`,
  `a_login_the_keychain_refused_is_sealed_on_a_later_start` (2026-11-23: a keychain that refused
  to seal a login disconnected the account and the import removed its plaintext with the sealed
  ones, so the player had to sign in again),
  `a_start_that_ended_after_the_import_seals_on_the_next`,
  `a_login_unreadable_at_a_start_waits_for_the_next`,
  `a_login_refused_at_every_start_is_given_up`
