# 0221. `kchess.db` has one connection, owned by the core, and its expensive reads are kept until a table they came from changes

Status: Accepted. Recorded from code comments, 2026-12-10.

## Context
KChess's main database (`kchess.db`) is the storage every service shares. A second connection
would be a second copy of the database's state in the process. Some reads are expensive: a
synced games' page count is a full scan of the filter's index, the storage figures read every
game's row, the library snapshot decodes every study and replays every played game
(`cached_library`), and an Insights report replays up to `REPLAY_LIMIT` games.

SQLite's update hook names each row a statement changes, with three gaps: a `DELETE` that empties
a table drops its pages and names no row, unless the authorizer answers that delete `Ignore`,
when SQLite deletes row by row and names each; a `DROP` asks to delete from SQLite's own table
and from the table it drops, and does nothing if either is ignored; a failed statement names rows
it then takes back. The connection's `total_changes` counts every changed row, whether named or
not, and restarts from zero on each new connection. A change by another process writing
`kchess.db` is seen by neither.

Every frontend reads the whole library to start, and pages read it again to resume their
sessions.

## Decision
The core owns the file through `Database`: one connection on one `Lane`, opened and migrated on
first use, through which every storage function runs (`Database::read`, `Database::write` and
their async forms). `Database::read` and `Database::write` block their thread and are never
called on an async executor thread. `Database::write_admitted` runs its `prepare` once the
write's turn comes, so a write wanted only while its caller is current (a sync a logout ended)
checks that after waiting and fails or skips instead of writing.

`StoreCache::watch` installs the update hook and an authorizer that ignores every `DELETE` but
those a `DROP` asks for and those on `sqlite_*` tables, so emptied tables are named row by row.
Each kept read carries a `Stamp`: the connection count (`connections_watched`), its area's
changes, and the rows `total_changes` counts beyond those told to the hook. The areas are
`games` and `accounts` for the synced games' reads; `archived_games`, `studies`,
`study_chapters` and every document but the view preferences for the library; `games`,
`accounts`, `reviews` and `game_reviews` for Insights. A written document is checked when the
library next looks (`settle_documents`): only a document other than the view preferences, or one
no longer readable, changes the library, and past `DOCUMENTS_KEPT` written documents the library
counts as changed. `StoreCache::insights_stamp` is taken before a report is worked out and given
back to `remember_insights`, so a write made meanwhile makes the report stale. At most
`INSIGHTS_KEPT` reports are kept, one per filter recently shown. Opening a connection clears every
kept read.

The storage figures (`game_storage`) are kept in `StoreCache` (`StoreCache::storage`,
`StoreCache::remember_storage`) until the games change, and are summed with SQLite's
`octet_length`, which reads each value's size from its row header instead of decoding the text.
With a cold file cache they still read a page for every game, so they have a call of their own,
`accountsStorage`, apart from the download counters (`usage`) every launch and sync reads, and
`UsageBatch::accounts_storage` adds them up in rowid order in turns of `MEASURING_TURN`, giving
the lane back between turns. The totals are kept only when the games' `Stamp` is the one the
first turn saw; when the games changed meanwhile, `game_storage` sums them again in one read.
The accounts model asks for them at once while a page holds a `StorageShown`, and otherwise
`MEASURED_UNSEEN_AFTER` the last refresh or sync, so they are normally known before a page
shows them and never compete with a launch.

`with_library` answers a part of the library (its games, its studies) from the kept snapshot
without copying the rest, and `cached_library` clones it. A snapshot read afresh is remembered
after the read, so a read that migrated an earlier release's studies (`migrate_studies`) is kept
as of after that write and the migration's own changes do not make it stale.

## Consequences
A write to the settings keeps the library, and a played game's move keeps the synced games'
totals. Any change the hook is not told of makes every kept read stale, never wrong. A new table
a kept read depends on must be added to `Changes::told`. A change made by another process while
this one holds the connection is not seen; a connection opened afresh reads anew.

## Where
- `crates/kchess-core-store/src/store/mod.rs`: `Database`, `StoreCache`, `StoreCache::watch`, `Changes`, `Stamp`, `Database::write_admitted`
- `crates/kchess-core-store/src/store/library_import.rs`: `cached_library`, `with_library`
- `crates/kchess-core-store/src/store/insights.rs`: `REPLAY_LIMIT`
- `crates/kchess-core-store/src/store/usage.rs`: `measure_some_games`, `game_storage`, `accounts_storage`
- `crates/kchess-core-store/src/usage.rs`: `UsageBatch::accounts_storage`, `MEASURING_TURN`
- `crates/kchess-ui-app/src/accounts/usage.rs`: `StorageShown`, `Accounts::show_storage`, `MEASURED_UNSEEN_AFTER`
