# 0141. An Insights report is kept by its filter, tablebases and time zone, and its games are replayed off the database

Status: Accepted. Recorded from code comments, 2026-12-10.

## Context
An Insights report counts days of the week and hours in local time, and judges endgames by the
tablebases loaded. Two time zones can have the same offset from UTC today and different offsets
in summer or winter, so a report kept by today's offset alone could be shown in a zone whose
counts differ. Replaying up to `REPLAY_LIMIT` games for their endgames and pawn structures is
slow, and the database serves every other call meanwhile.

## Decision
`report_key` keys a report by the filter, the tablebases' identity, and the local offset from
UTC now, at the start of January and at the start of July. `replay_rows` reads from the
database only the rows replaying needs; `replay` runs on them after the database is released.

A replay plays the moves the game's row holds; its PGN is read only for the start, and only as far
as the moves (`first_game_before_its_moves`), because reading the movetext of every game took more
than half of the replay.

## Consequences
A change to what a report depends on must enter `report_key`, or a stale report is shown. A
change to replaying must keep it free of the database connection, so it can run off the
database's thread.

A kept report holds its tablebases weakly (`KeptInsights::_tablebases_address_held`): their
address is in `report_key`, and the weak reference keeps that allocation from being freed, so
tables opened later cannot take the same address and pass for the ones the report was made with.

A filter shown before is answered as it was until its games or reviews change; otherwise its games
are read, then replayed for endgames and structures off the database, which meanwhile serves every
other call. The replay runs on the core's tracker (`Core::tracker`, see
[0175](0175-core-calls-take-turns.md)), so closing the core waits for a replay its caller left.

## Where
- `crates/kchess-core-store/src/store/insights.rs`: `report_key`, `replay_rows`, `replay`
- `crates/kchess-domain/src/pgn.rs`: `first_game_before_its_moves`
- `crates/kchess-core/src/facade/games.rs`: `insights`, `Insights`, `InsightsRead` (a report kept from
  before, or read with its games still to replay)
- `crates/kchess-core-store/src/store/mod.rs`: `KeptInsights`, `StoreCache::remember_insights`
