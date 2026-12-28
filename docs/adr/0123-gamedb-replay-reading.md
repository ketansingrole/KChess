# 0123. A lookup's replay reads a few games by their index and many in file order, on every core, a batch at a time

Status: Accepted. Recorded from code comments, 2026-12-10.

## Context
A filtered lookup replays every game its filters keep, which on a large database can be most of a million games. Reading a game one by one through an index costs far more than reading the file in order: on 1.3 million games, 0.57 µs a game by the rating index against 0.03 µs a game read in order across the cores. Years have no index of their own, so a year filter reads the whole file anyway. The replay needs only a tenth of a game's row: its moves and what a filter checks.

The replay index is about a tenth of the games' rows, and reading every game's moves through it
takes a third of the time reading the table does.

## Decision
Games are read through the replay index (`games_replay` in `schema`), which holds those columns, whenever the file has it.

- A filter that picks out a few games (a player, an opponent, an event, an opening, a rating fewer than 5% of games pass, the position index's games) is narrow (`broad`, `BROAD_SHARE`): its ids come from the header's own index in a subquery, then each game in id order from the replay index. The calling thread reads them, and starts a replaying thread for each full batch, up to the core count (`by_index`); a lookup that fits in one batch is replayed on the calling thread.
- A broad one (years, a rating most games have, none at all) reads the whole replay index in id order. The id range is split into four stretches per core (`STRETCHES_PER_CORE`) so that a stretch with more games to replay does not keep the others waiting, and each core reads and replays its own stretches on a connection of its own (`in_file_order`). Without the replay index a broad read is `NOT INDEXED`, finding a stretch's ends by the table's own key.
- Deciding how broad a rating is takes two counts from indexes alone, a few milliseconds. The id range's ends are read with two queries, because SQLite reads a lone MIN or MAX off the key's end but scans the table for both in one.
- The games list counts its matches the same way (`count_sql`): when a rating is broad and combined with a year or a result, the count scans the replay index, because finding each game through the rating's index reads its row from the table. On 200,000 and on 600,000 generated games the two cost the same when 3 to 5% of games pass. Below that, and with any filter the replay index does not hold, SQLite chooses. A rare rating is counted in under a millisecond, so the check does not count every game: it asks whether the rating's index has an entry past `BROAD_SHARE` of the games the finished imports hold (`rating_is_broad`, `games_to_look_through`). The highest id is no count: "Your games" writes ids far apart (ADR 0333). It stands in for one only while an import runs, whose games the search passes too.
- A games list search by one player, opponent, event, opening or rating and nothing else does not check each game's import (`without_reading_imports`), because the header's index then answers the count alone and the check would open every game's row. This holds only while no game belongs to an unfinished import, asked in the same read transaction as the count and the page, so an import that begins meanwhile cannot show (ADR 0137). Any other search keeps the check: it opens the rows anyway, and counting draws without it took 577 ms instead of 157 on 500,000 games read from the disk.
- A batch's games are replayed in the order of their moves, so the plies a game shares with the one before it are not played again: an opening a thousand games played is replayed once.
- The ids from the position index go into the SQL as integers written out (`id IN (...)`): nothing in them can reach the SQL as anything but a number.
- In `by_index`, the batch sender and the answer sender are moved into the thread scope, so that leaving it however it leaves (an error, a stop) closes them and the replaying threads end. A dropped lookup stops between batches.
- A deep search (`kept`) splits its candidate games, in id order, into one stretch per core; on a
  file on disk each worker reads its stretch on a read-only connection of its own
  (`schema::open_read`), while a database in memory (tests), which cannot be opened again by path,
  is read on the caller's connection alone. A worker looks at the stop flag every
  `GAMES_BETWEEN_LOOKS` (256) games it reads.

## Consequences
`BROAD_SHARE` and `STRETCHES_PER_CORE` rest on the measurement above; a change to the replay index's columns or to the indexes on `games` should measure again. A new filter must be classed as narrow or broad in `broad` and given its clause in `Filters::of`. The number of threads follows `kchess_host::env::cores` (ADR 0021).

## Where
- `crates/kchess-core-gamedb/src/gamedb/explore.rs`: `broad`, `BROAD_SHARE`, `STRETCHES_PER_CORE`, `Filters::of`, `by_index`, `in_file_order`, `replay`
- `crates/kchess-core-gamedb/src/gamedb/schema.rs`: `games_replay`, `replay_indexed`
- `crates/kchess-core-gamedb/src/gamedb/search.rs`: `count_sql`, `rating_is_broad`, `without_reading_imports`
- `crates/kchess-core-gamedb/src/gamedb/scan.rs`: `kept`, `keep`, `GAMES_BETWEEN_LOOKS`
