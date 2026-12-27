# 0106. Game database writes leave every database as it was when they fail or are cancelled, and Your games is never written by hand

Status: Accepted. Recorded from code comments, 2026-12-10.

## Context
The local game databases hold PGN files of any size, downloads of archives some 30 GB a month,
and "Your games", which follows the games the person syncs and plays. Imports, downloads and
rebuilds run for minutes and can fail or be cancelled halfway. Every read that shows games or
moves is help a live game withholds, as the opening explorer is.

- TCEC's release file KChess reads, `TCEC-everything-compact.zip`, holds every game with its
  comments replaced by book exits.

The opening tree's rows keep each move's best and latest game (ADR 0483), which subtracting a
removed game's counts cannot replace when that game was the one kept.

## Decision
- **All or nothing.** An import (`gameDbImport`) and every download (`gameDbMasterInstall`,
  `gameDbTcecInstall`, `gameDbBroadcastInstall`, `gameDbTournamentInstall`,
  `gameDbPlayerInstall`, `gameDbLichessInstall`) reports on `gamedb:progress`
  (`downloading`, then the import) and stops at `gameDbCancel`, ending as `cancelled`; a failure
  or cancel leaves the database as it was. The broadcast games keep the months already in.
  `gameDbReplaceGame` adds the new game before it removes the old, so a failure never loses it.
  `gameDbDeleteGames` and `gameDbRemoveDuplicates` bring the opening tree and position index in
  line with the games left (`gamedb:progress`, `indexing`), and a failure or cancel leaves the
  database as it was. Removing up to `FEW_GAMES` games (`recount::without`) takes the games out of
  the lone rows and the position index, and counts again only the tree rows they were in, from
  the games left; a row left with one game becomes a lone row again. Removing more deletes the
  tree, the lone rows and the position index and builds them again from every game left
  (`edit::reindex`). Either way it is in the same transaction as the removal, every lookup answers
  as an import of the games left would, and a failure or a cancel rolls it all back together. The
  one difference is a lone entry that a tree row already hid (ADR 0483): it stays until its own
  game goes or the index is built again. Counting again reads every game's opening once, however
  few rows it is for, so it costs more the more games are removed: of 100,000 games, one took
  0.1 s, 1,000 took 1 s and 10,000 took 3.4 s, against 4 s for building again; of 10,000 games the
  two met near 2,000. **It checks itself.** Each tree row must equal the games left plus the games
  removed, in every count and in its best and latest game, and every lone and position entry of a
  removed game must be there. When one is not, the index was wrong before the removal, and
  `without` answers false so that the whole index is built again from the games. Damage that no
  removed game touches is not seen. A replacement adds the new game to the index as an import does
  and then removes the old one, in one transaction (`edit::swap`). Adding games to a database is an
  import into it (`import::Target::Existing`), not an edit. Once Cancel has come, every download ends
  `cancelled`, whatever failure stopping it caused on the way (`GameDbService::download_run`).
- **Your games** is refused as the target of `gameDbAddGames`, `gameDbRename` and deletion, and
  left out of the reports across databases (`gameDbOpeningReport`, `gameDbNovelty`,
  `gameDbRepertoire`). A rename is also refused while an import into the database runs and when
  another database has the name, whatever its case: two databases whose names differ only in
  case or surrounding spaces could not be told apart in a picker, so a rename to such a name is
  refused (`GameDbService::rename`). The Game databases dialog offers no Rename for Your games,
  which keeps its name, and no Update for Your games, which keeps itself up to date as the
  person's games sync, nor for an imported file, which has nothing to fetch (`renamable`,
  `update`).
- **Where games go.** A write that takes `into` and `name` adds to the database `into` or to a
  new one named `name`; an import without either names the new database after the file.
- **The downloads.** The broadcast games (`master`, "Broadcast games") come from Lichess's
  archive month by month, each month checked against the archive's SHA-256 sums before it is
  read; a later call brings only the months the database lacks, and `months` keeps to the
  archive's newest that many. TCEC's engine games (`tcec`, `github.com/TCEC-Chess/tcecgames`,
  CC BY-SA 3.0) come as TCEC's latest release, checked against the SHA-256 GitHub gives it, and
  replace an older release's; nothing is downloaded when the database holds the latest. A
  month of Lichess's rated games keeps only its strong games (both players at least the
  request's floor; no bullet, no bots) in that floor's database (`lichess-<floor>`), checked
  against the archive's SHA-256 as it arrives and read as it downloads, never saved.
  `gameDbLichessMonths` lists the archive's months newest first with the months each strong-games
  database holds; `gameDbLichessSize` is none when Lichess does not say. A player's games go to a
  database of their own that a later request for the same player refills.
- **Reports.** `gameDbMergeGames` merges games into one chapter (the last of `study`, or a new
  study's only one): every game's moves from the first game's start, the most played move the
  main line, the games' comments and NAGs, and a comment naming each game where its line ends
  (`kchess_domain::tree::merge`); games from another start or variant, past 200 games, or past
  what a chapter holds are left out. `gameDbNovelty` answers the first move of the line no game
  played, not counting the line's own game (`game` of `database`, or a game of `white` against
  `black` with its moves). `gameDbRepertoire` answers one check a step, in order.
  `gameDbRepertoireGames` reads Your games under the person's Lichess and Chess.com names and
  "You"; `gameDbRepertoirePlayer` lists the moves a player chose where the repertoire waits,
  those it has no answer to first. `gameDbInsights` reads a player's database as an account's
  insights, with the player's name as `account` and `filters` applied where the games tell.
  `gameDbYourEndgames` lists the endgames of five pieces or fewer in Your games where the
  person's move gave away a win or a draw by the tablebases on this computer, newest first.
  `gameDbRepertoireBuild` plays the most played move at the side's turn and the other side's
  common replies, from the standard start. A duplicate has the same players, date, result, start
  and moves, and the first of each is kept; `gameDbMergeNames` needs `into` to be in the
  database.

- **Trends, similar games and style.** `gameDbOpeningTrends` and `gameDbSimilar` read every
  database but Your games, as `gameDbOpeningReport` does; `gameDbStyle` reads one database's
  games of a player and compares them with the games of those same reference databases
  ([0948](0948-similar-games-and-playing-style.md)).

The reports across databases compare the board with the other databases' games only, since Your
games follows the games the person plays; a copy of a database's games as Your games adds nothing
to `gameDbOpeningReport` (test `the_opening_report_leaves_out_your_games`).

## Consequences
A new write to a game database must keep a failure or cancel from leaving it half written, and
must refuse Your games unless it is the sync that follows the person's games.

## Where
- `crates/kchess-contracts/src/core_api.rs`: `GameDbApi`
- `crates/kchess-core/src/facade/gamedb.rs`
- `crates/kchess-core-gamedb/src/gamedb/databases.rs`: `GameDbService::download_run`, `GameDbService::rename`
- `crates/kchess-core-gamedb/src/gamedb/master.rs`
- `crates/kchess-core-gamedb/src/gamedb/tcec.rs`
- `crates/kchess-core-gamedb/src/gamedb/lichess.rs`
- `crates/kchess-core-gamedb/src/gamedb/endgames.rs`
- `crates/kchess-domain/src/tree/merge.rs`: `MAX_GAMES`
- `crates/kchess-core-gamedb/src/gamedb/own.rs`: `refuse`
- `crates/kchess-upstream/src/sources.rs`: `TCEC_ASSET`
- `crates/kchess-core-gamedb/src/gamedb/references.rs`: `GameDbService::reference_files`, `GameDbService::opening_report`, `GameDbService::novelty`, `GameDbService::repertoire`
- `crates/kchess-core-gamedb/src/gamedb/edit.rs`: `remove`, `swap`, `reindex`
- `crates/kchess-core-gamedb/src/gamedb/recount.rs`: `without`, `FEW_GAMES`
- `crates/kchess-core-gamedb/src/gamedb/editing.rs`: `GameDbService::save_inner`, `GameDbService::replace_game`
- `crates/kchess-page-database/src/manage.rs`: `renamable`, `update`
