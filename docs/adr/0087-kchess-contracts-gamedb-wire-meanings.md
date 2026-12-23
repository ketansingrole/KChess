# 0087. The game database's wire types carry fixed units, orders and meanings of absence

Status: Accepted. Recorded from code comments, 2026-12-10.

## Context
The game database's contract types (`crates/kchess-contracts/src/types/gamedb.rs`) cross the
wire between the core and every frontend, and their field names are part of that wire: renaming
one breaks serde and every caller. Many of their fields are counts in an unusual unit, lists in a
fixed order, or options whose absence means something, none of which the name and type show.
Frontends sort, label and do arithmetic on them, so the meaning is a contract the core keeps.

## Decision
The core fills the types with these meanings, and frontends rely on them.

Units and formats
- A month is `YYYY-MM` (`LichessGames.month`, `LichessArchive.months`, `LichessHeld.months`).
- A game's date (`GameDbRow.date`, `GameDbRepertoireGap.last`) is as its PGN header writes it,
  `YYYY.MM.DD` with `??` for what is unknown; `GameDbEventReport.first_date` and `last_date` are
  the first and last games' dates as their headers give them.
- `DatabaseInfo.bytes` is the database's size on disk; `DatabaseInfo.updated_at` is Unix
  milliseconds; `DatabaseInfo.index_depth` is the plies from the start the opening tree covers
  (`INDEX_DEPTH`, 40).
- Points are in halves: `GameDbEventPlayer.half_points` (13 is 6½) and
  `GameDbEventResult.half_points` (2 a win, 1 a draw, 0 a loss).
- `GameDbEventPlayer.tiebreak_quarters` is Sonneborn–Berger in quarter points: the points of
  each opponent beaten, and half those of each drawn.
- `GameDbEventPlayer.performance` is the FIDE performance rating over rated opponents; `rating`
  is the one the first of the event's games that gives one gives.
- `GameDbQuery.min_moves`/`max_moves` count moves, not plies (a game of n moves has 2n - 1 or
  2n plies); `GameDbRow.plies` counts plies.
- `RepertoireStep.moves` are UCI. `GameDbQuery.position` is a FEN.
- `GameDbQuery.material` and `YourEndgame.material` read "KRP vs KR" ("R vs B" in a query), and
  `GameDbQuery.pieces` reads "Nd5 vs e6" (one side's pieces on squares against the other's);
  in a query either colour may be on either side, and `YourEndgame.material` is yours first.
- In `GameDbQuery.material` the pawns count only when the balance names some ("RP vs R");
  otherwise any pawns go ("R vs B"). `GameDbQuery.pieces` names its squares from the first side's
  view, so "Nd5 vs e6" is also a black knight on d4 against a white pawn on e3; it holds at most
  32 pieces, none two on one square, and no pawn on the first or last rank.
- `GameDbEventResult.opponent` is the opponent's place in the standings, from 0.
- `GameDbRepertoireGap.step` is the index of the step it was played from in the steps asked.
- `YourEndgame.number` is the move's number in the game; `YourEndgame.fen` is the position
  before your move.

Orders
- Newest first: `LichessArchive.months`, `LichessHeld.months`, `YourEndgames.endgames`, and a
  search with no `sort`.
- Most played first: `GameDbOpeningReport.lines`, `GameDbSideReport.openings`,
  `GameDbNameGroup.names`, `GameDbNovelty.played` (at most three, `PLAYED`),
  `GameDbRepertoireGames.gaps` (most often first).
- `GameDbOpeningReport.best` highest rated first; `GameDbPlayerReport.best` strongest opponent
  first; `GameDbPlayerReport.ratings` oldest first.
- `GameDbEventReport.players` is the standings: most points, then the higher Sonneborn–Berger,
  then the more wins, then the order the edition first names the player
  (`kchess_domain::gamedb::standings::standings`). `GameDbEventPlayer.results` is in date and
  round order, games with a result only.
- `GameDbRepertoireCheck.moves` lists the repertoire's moves first, as it gave them, then the
  other moves, most played first.
- `GameDbRepertoireBuilt.pgn` holds the player's most played move at their turn and the other
  side's common replies at its turn, the most played first.

What absence or a flag means
- `PlayerGames.months`: absent, every game; else the newest that many months, the current month
  among them. `PlayerGames.speeds`: absent, every speed. `rated`: rated games only.
- `LichessGames.month`: absent, the newest month the database lacks.
- `DatabaseInfo.attribution` is present when the source asks for it to be shown;
  `DatabaseInfo.player` only for `source` `player`, and an update repeats that download;
  `DatabaseInfo.lichess_rating` only for `source` `lichess`, and adding a month keeps to it.
- `GameDbNovelty.ply` is the new move's index in the line, absent when every move looked at was
  played before; `games` counts the games that went on from the position before it.
- `GameDbRepertoireMove.verdict` is present for the repertoire's own moves only; `rating` is the
  average rating of its rated games' players.
- `GameDbRepertoireGap.prepared`: the repertoire has the move, as one of a player's choices it is
  ready for (`gameDbRepertoirePlayer`).
- `GameDbRepertoireGap.won`, `drawn` and `lost` count the gap's games from the repertoire's side,
  also for `gameDbRepertoirePlayer`: a player checked with the other side scored `lost` plus half
  of `drawn`.
- `GameDbQuery.manoeuvre` names one piece's squares in order (`Nf3-d2-f1`), for either colour;
  `annotator` and `comment` match whatever their case, `comment` the words together as written.
- `GameDbSimilarGame.ply` is the ply at which the game came closest, `fen` the position there, and
  `percent` how alike it is, 100 for the same men on the same squares.
- `GameDbTrait.usual_share` is the share of other players' sides that had the theme, from 0 to 1;
  `over_usual` is in points a game ([0948](0948-similar-games-and-playing-style.md)), and both mean
  nothing when `GameDbStyle.compared` is 0.
- `GameDbQuery.side` absent means either; `GameDbQuery` filters all must match.
- `YourEndgames.tables` false means the tablebases are missing and nothing can be found.

Import progress
- An import's progress (`GameDbProgress`) is streamed to every window; `GameDbStatus.busy` is
  true while one runs. `GameDbPhase::Downloading` is reported while a month of broadcast games
  arrives, before it is read; then `bytes` counts bytes received, and `message` names the month
  being brought in (`2026-10`). Otherwise `message` is why it failed. `skipped` counts games that
  could not be kept: another variant, an illegal move, or too long.

Searches and reports
- `GameDbQuery.player` matches a name or the start of one of its words ("carlsen", "magnus c");
  `opponent` matches the same way; `event` matches words the event's name holds; `eco` matches a
  code or its start (`B9`, `C65`); `min_elo` holds for both players; `speed` is read from the
  time control; `position` keeps games that reached it with a move played from it; `material`,
  `structure` and `pieces` keep games that reach the pattern and keep it.
- `GameDbPage.total` is every game the search matched, not the page's.
- `GameDbRecord.games` also counts games without a result.
- `GameDbRating.rating` is the player's last rated game's in that month.
- `GameDbOpening.name` is an opening's family name ("Sicilian Defense"), its ECO code or its
  first moves.
- `GameDbOpeningReport` covers every database but Your games.
- A Lichess strong-games database keeps games whose players were both rated at least
  `min_rating`, without bullet or bots' games; each floor has its own database, which gathers
  months.
- `GameDbRepertoireBuilt.games` counts the player's games with that side from the standard start.
- `GameDbRepertoireGames.reached` counts those of your games with the side that reached one of
  the repertoire's positions.
- `GameDbMerged.left_out` counts games from another start position or variant than the first
  merged; `no_room` counts games past what one chapter holds (200 games, `MAX_GAMES`, and its
  moves); `saved` is as an incremental `studyCommand` answers.
- `YourEndgame` is a position with five pieces or fewer where your move gave away a win or a
  draw, as the tablebases have it.

## Consequences
A change to any of these meanings is a wire change: it needs the core, the frontends and the
wire schema changed together. A field's name stays as it is; a new meaning gets a new field.
The generated wire schema no longer carries these descriptions, so this record is where a
frontend author reads them.

## Where
- `crates/kchess-contracts/src/types/gamedb.rs`: `PlayerGames`, `LichessGames`,
  `LichessArchive`, `LichessHeld`, `GameDbPhase`, `DatabaseInfo`, `GameDbStatus`,
  `GameDbProgress`, `GameDbOpeningLine`, `GameDbOpeningReport`, `GameDbRecord`, `GameDbOpening`,
  `GameDbSideReport`, `GameDbRating`, `GameDbPlayerReport`, `GameDbEventReport`,
  `GameDbEventPlayer`, `GameDbEventResult`, `GameDbNameGroup`, `GameDbNovelty`,
  `RepertoireStep`, `GameDbRepertoireCheck`, `GameDbRepertoireMove`, `GameDbRepertoireGames`,
  `GameDbRepertoireBuilt`, `GameDbRepertoireGap`, `GameDbMerged`, `GameDbQuery`, `GameDbRow`,
  `GameDbPage`, `YourEndgames`, `YourEndgame`
- `crates/kchess-domain/src/gamedb/standings.rs`: `standings`, `half_points`
- `crates/kchess-domain/src/tree/merge.rs`: `MAX_GAMES`
- `crates/kchess-core-gamedb/src/gamedb/novelty.rs`: `PLAYED`
- `crates/kchess-core-gamedb/src/gamedb/schema.rs`: `INDEX_DEPTH`
- `crates/kchess-core-gamedb/src/gamedb/search.rs`: `length`
- `crates/kchess-domain/src/gamedb/patterns.rs`: `Material`, `Placement`
- `crates/kchess-page-practice/src/repertoire/your_games.rs`: `reason`
