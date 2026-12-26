# 0454. Tournament answers are read strictly per listing entry, loosely for an arena on its own, with texts cut and dates read as Lichess's site reads them

Status: Accepted. Recorded from code comments, 2026-12-11.

## Context
Lichess answers tournament requests in several shapes. A listing (the arena list, a team's Swiss
events, the arenas a player made or played) sends entries with a fixed set of keys, and one
entry of an unexpected shape should not hide the rest. An arena on its own (`GET` or
`POST /api/tournament`) sends another shape: a string variant, an ISO start date, and
`isFinished`/`secondsToStart` in place of a status, with any key possibly missing. A team
battle's teams come as `{ id: [name, flair] }` on an arena's detail (`[id]` alone for a team
Lichess could not look up, and a bare name in older answers), and as a list of ids on a listing's
`ArenaTournament`; its `joinWith` holds the battle's teams the signed-in account is in. Until
2026-12-03 only the bare name was read, so a battle's detail read as a plain arena's and its
teams went unshown. Lichess cuts every text it shows by UTF-16 units, and its site reads a date
as `Date.parse(text) || 0`.

## Decision
- A listing entry is read strictly: a required key must be present and well typed, an optional
  key may be absent but not null (`present`; where null is allowed it reads as absent), and
  unknown keys pass. A listing skips the entries it cannot read.
- An arena detail is read loosely (`Loose` on every key): a key of another shape reads as absent.
  Its entry conditions are kept only with a list, and their texts are cut, not refused.
- Lichess answers creating or editing an arena (`POST /api/tournament`,
  `POST /api/tournament/{id}`) with the arena either as an entry of the arena list or on its own,
  as `GET /api/tournament/{id}` sends it; `arena_answer` reads the entry first, then the arena on
  its own.
- An arena's extras (featured game, duels, podium, stats) are read as one and kept only when all
  of them read.
- A battle's teams read as any of the three named shapes or as the ids alone; a team's name is
  the first part of `[name, flair]` or the bare name.
- Texts are cut to their first UTF-16 units (`first_units`), as Lichess cuts them.
- A date is `Date.parse(text) || 0` for the ISO 8601 forms Lichess sends: a bare date or a time
  without an offset is UTC, and an unreadable date is 0 (`parse_date`).
- Eligibility (`compatibility`) follows the Board API rules in `kchess_domain`.

## Consequences
A new listing key must be optional unless Lichess always sends it, or entries start dropping out.
A change to the battle shapes must keep all three detail forms and the id list, which
`crates/kchess-core/tests/core/simulation/tournaments.rs` checks. A date of 0 means unreadable,
not the epoch.

## Where
- `crates/kchess-core-lichess/src/lichess/tournaments/mod.rs`: `RawArena`, `RawSwiss`,
  `RawArenaList`, `RawArenaDetail`, `RawArenaVerdicts`, `RawExtras`, `RawBattleTeams`,
  `RawTeamName`, `RawTeamBattle`, `first_units`, `parse_date`, `compatibility`
- `crates/kchess-core-lichess/src/lichess/tournaments/arena.rs`: `arena_extras`, `arena_answer`,
  `arena_detail_summary`
- `crates/kchess-core-lichess/src/lichess/decode.rs`: `Text`, `List`
- `crates/kchess-core/tests/core/simulation/tournaments.rs`
