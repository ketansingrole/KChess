# 0459. Broadcast games are fetched month by month by file name from Lichess's archive, checked, bounded and recorded by the file each import read

Status: Accepted. Recorded from code comments, 2026-12-11.

## Context
Lichess publishes its over-the-board broadcast games (`database.lichess.org/broadcast`,
CC BY-SA 4.0) as one `.pgn.zst` file a month, with `list.txt` naming the monthly files and
`sha256sums.txt` their digests. The licence asks that the games be shown with whose they are and
on what terms. `list.txt` holds full links, and a link may point anywhere. `sha256sum` marks a
file it read in binary mode with `*` before its name. Measured sizes: the largest month was some
31 MB (2026-08); `list.txt` and `sha256sums.txt` some 8 KB each (2026-11). On Windows a file
still open elsewhere cannot be removed.

The whole broadcast archive was some 770 MB to download (measured 2026-11); the Database page asks
for that much room before installing it and names the size on its action.

Lichess's `list.txt` lists the months newest first; `archive_months` orders months by name
whatever the list's order.

## Decision
- **Months by name.** Only a file's name is taken from `list.txt` (`archive_months`): every
  month is fetched from the archive's own address, never from a link the list gives. A month
  the sums give no digest for is left out and counted, and logged as a warning. The digest's file
  name has any leading `*` dropped, and the digest is kept in lowercase hex, as `fetch_file`
  compares it with `kchess_delta::hex`.
- **The database says which months it holds.** Each import records the file it read
  (`imports.file`, the `Month::file` name); `installed` reads back the files of finished imports,
  so a later run (the monthly top-up) brings only the months missing. The first month makes the
  database, later ones are added to it.
- **Bounds.** A month may bring at most `MAX_MONTH` (1 GB, some thirty times the largest
  measured); each index file at most `MAX_INDEX` (1 MB) within `INDEX_TIMEOUT` (60 s) in all; a
  download fails after `SILENCE` (60 s) without a byte. `SILENCE`, `fetch_text`, `fetch_file`,
  `Expected` and `Partial` are shared with the TCEC and Lichess archive downloads.
- **Downloads removed however they end.** A month is downloaded to a `.partial` file in the
  databases folder held by `Partial`, which removes it on drop (already gone when the download
  never started; `Inner::sweep` removes what is left over). `fetch_file` saves it with
  `Body::save_to`, which flushes and closes the file before it returns any error, so a failed or cancelled month's file can be removed at once,
  Windows included. A failure or cancellation keeps the months already in.
- **Attribution.** The database is made with `ATTRIBUTION` as its source line; its `NAME` is only
  the first one listed, and the person may rename it.

## Consequences
Taking a link from `list.txt` would let the list send KChess anywhere. A change to the digest
comparison must keep both sides lowercase hex. Raising a bound needs a new measurement. Any new
early return in `Body::save_to` must still close the file first, or Windows keeps the `.partial`
file. Months are only ever recognised by the file name the import recorded, so renaming the
archive's files would bring every month again.

## Where
- `crates/kchess-core-gamedb/src/gamedb/master.rs`: `archive_months`, `months`, `month_of`, `Month`, `installed`, `fetch_text`, `fetch_file`, `Expected`, `Partial`, `SILENCE`, `MAX_MONTH`, `MAX_INDEX`, `INDEX_TIMEOUT`, `ATTRIBUTION`, `NAME`, `GameDbService::master_install`
- `crates/kchess-core-base/src/download.rs`: `Body::save_to`
- `crates/kchess-core-gamedb/src/gamedb/tcec.rs`
- `crates/kchess-core-gamedb/src/gamedb/lichess.rs`
- `crates/kchess-core-gamedb/src/gamedb/mod.rs`: `Inner::sweep`
- `crates/kchess-page-database/src/lib.rs`: `MASTERS_BYTES`, `MASTERS_LABEL`, `install_masters`
- `crates/kchess-core/tests/core/gamedb_master.rs`: `Archive::publish` (publishes `list.txt` newest
  first with full links, as Lichess does, so the test holds that only file names are taken from
  it)
