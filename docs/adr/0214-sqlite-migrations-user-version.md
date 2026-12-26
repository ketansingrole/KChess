# 0214. A SQLite file's migrations are counted by its user_version, each in its own transaction

Status: Accepted. Recorded from code comments, 2026-12-10.

## Context
A file must know which of its migrations it has had, and a file that a newer release migrated must
not be changed by an older one. SQLite's `PRAGMA` statements take no bound parameters.

A profile migrated past an older release's list has columns that release would
drop or reset on its next save, so it is refused even when it is the only one open
(`docs/shared-core.md`). A profile that ran a migration never runs it again, so an edit to a
shipped migration reaches nobody who has it.

## Decision
`migrate` applies each migration the file has not had in one transaction together with its new
`user_version`, written into the `PRAGMA` text from the loop index (never from user input). A
file whose `user_version` is past the list is refused with the caller's `newer` message.

The test `shipped_migrations_are_never_edited` holds each shipped migration's
fingerprint in `SHIPPED`; a new migration appends its fingerprint there. The fingerprint is
FNV-1a over the migration's text, stable across Rust releases (unlike `DefaultHasher`), with
carriage returns left out because a Windows checkout may add them.
A game database file's migrations are held the same way: a test checks them against the
fingerprints of the ones shipped (`tests::SHIPPED`), in order, FNV-1a over the text with
carriage returns left out.

## Consequences
Migrations are only ever appended: their position is their version. Anything formatted into a
`PRAGMA` must stay a value the code made, never one a person or a file supplied.

## Where
- `crates/kchess-core-store/src/store/sql.rs`: `migrate`, `schema_version`
- `crates/kchess-core-store/src/store/migrations.rs`
- `crates/kchess-core-store/src/store/migrations.rs`: `migrate`, test `shipped_migrations_are_never_edited`, test `a_profile_migrated_by_a_newer_release_is_refused`
- `crates/kchess-core-gamedb/src/gamedb/schema.rs`: `migrate`, `NEWER`, `tests::SHIPPED`
- `crates/kchess-testkit/src/migrations.rs`: `assert_shipped`
