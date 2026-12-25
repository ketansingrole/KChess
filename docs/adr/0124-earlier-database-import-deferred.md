# 0124. An earlier database that cannot be read defers its import to later starts, which add only what the profile lacks

Status: Accepted. Recorded from code comments, 2026-12-10.

## Context
The earlier main database can be busy (the earlier app still holds it), damaged or unreadable on the
start that first sees an empty profile. Importing only when the profile is empty once lost data:
2026-11-24, a start that could not read it, followed by one changed setting, left the earlier games
out for good. A partial import that commits is never retried. Each table read on a file another
program holds waits out the busy timeout again: 2026-12-06, four such waits held a Windows runner's
first call for 20 s.

## Decision
When the earlier database cannot be opened, or any of its tables cannot be read, nothing is
committed and a marker (`legacy_import`) records that the import waits; after the first unreadable
table the rest are not read. Every start retries while the marker is set, even into a profile used
since. Into a used profile the import keeps what is there: its chosen settings, its accounts
(matched case-insensitively, as one Lichess account), the games it already stores (synced since,
with their PGN), and its own logins; only what it lacks is added, and each account's games are
trimmed afterwards. The marker is cleared in the import's transaction, or when the earlier database
is gone. A marker that cannot be written is logged, and the import is decided again on the next
start. `seal_legacy_logins` asks the OS secret store (which can show a keychain prompt) only when
`due_legacy_logins` reports an imported login still to seal.

## Consequences
The import must stay all-or-nothing and stop reading at the first unreadable table. A used profile's
data always wins over the earlier database's.

## Where
- `crates/kchess-core-store/src/store/import.rs`: `migrate`, `Target`, `from_legacy`, `read_legacy_rows`, `deferred`, `set_deferred`, `seal_legacy_logins`, `due_legacy_logins`, `insert_legacy_accounts`, `stored_game`, `LogFailure`
- `crates/kchess-core-store/src/store/migrations.rs`: `MIGRATIONS` (`legacy_import`)
- `crates/kchess-core/tests/core/store_import.rs`:
  `an_earlier_database_that_fails_to_read_is_not_half_imported`,
  `an_earlier_database_unreadable_at_first_is_merged_once_it_reads`,
  `an_earlier_main_database_is_imported_once_with_its_plaintext_tokens_encrypted`
