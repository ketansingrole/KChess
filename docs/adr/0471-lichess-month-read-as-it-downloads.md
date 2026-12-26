# 0471. A month of Lichess games is read as it downloads, filtered by its headers and checked as it arrives

Status: Accepted. Recorded from code comments, 2026-12-11.

## Context
Lichess's rated games (`database.lichess.org/standard`, CC0) come as one `.pgn.zst` file a month,
of some 30 GB and 90 million games; the largest month was some 33 GB (2026). A strong-games
database (`lichess-2400`, "Lichess 2400+") keeps only the games whose players are both rated at
least its floor, with bullet and bots' games left out, and gathers months as the broadcast games
do, each import recording the file it read. A month is far too large to save before reading it.
Lichess answers a `HEAD` for a month with an empty body, and its `Content-Length` header is the
file's size.

## Decision
- **Read as it downloads.** The download sends its bytes to the import's thread through a bounded
  channel of `CHUNKS_HELD_AHEAD` chunks (a few MB), read through `ChannelReader`, which decodes it as a
  `.pgn.zst` file front to back and refuses to seek. A month may bring at most `MAX_MONTH`
  (128 GB), well above the largest seen.
- **Filtered by headers.** `import::HeaderFilter` passes over every game the floor leaves out by
  its header lines alone (`strong`), so only about one game in a hundred is parsed.
- **Checked as it arrives.** `pass_on` hashes the bytes as they arrive. A digest other than the
  archive's, a lost connection or Cancel reaches the import as a failed read, so it ends as a
  failed import does: the month's games are removed and the database stays as it was.
- **One sender.** `pass_on` holds the channel's only sender: dropping it is how the import reads
  to the end. When the import stops first, on its own failure, the sender finds the channel
  closed and returns without an error, since the import's error says why. When the download
  fails, `bring_month` returns the download's error before the import's, as it is the cause.
- **Progress.** The download reports progress, as it knows the bytes received and the games kept;
  the import (`IndexingOnly`) reports only that the tree is being built.
- **Size.** `lichess_size` reads the month's size from the `Content-Length` of a `HEAD`, and is
  none when Lichess does not say. The Download Lichess games dialog (`LichessDialog`) offers the
  months the floor's database lacks (`missing_months`), newest first, says each month's size from
  `lichess_size`, and explains why a 30 GB month keeps so few games (`RATINGS`).
  A strong-games database is found by its id (`id`, `rating_of`), never by its name, which the
  person may change.

## Consequences
A change must keep a month from being saved whole or read out of order, must keep the sender's end
of the channel as the only signal of the end of the month, and must keep a bad digest a failed read
so nothing of that month stays. Memory stays bounded by the channel; the import's pace sets the
download's.

## Where
- `crates/kchess-core-gamedb/src/gamedb/lichess.rs`: `IndexingOnly`, `pass_on`, `bring_month`, `lichess_size`, `MAX_MONTH`, `CHUNKS_HELD_AHEAD`
- `crates/kchess-core-base/src/zst.rs`: `ChannelReader`
- `crates/kchess-core-gamedb/src/gamedb/import.rs`: `HeaderFilter`
- `crates/kchess-page-database/src/lichess.rs`: `LichessDialog`, `missing_months`, `RATINGS`
- `crates/kchess-core/tests/core/gamedb_lichess.rs`: `Archive::publish`, `month_file` (the
  fixture lists `list.txt` newest first, as Lichess does, and keeps only games of two players at
  least the floor, slower than bullet and without a bot)
