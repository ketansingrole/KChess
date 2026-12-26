# 0633. The tournament timeline keeps recently finished arenas, lists a team's arena once and names a failing team once

Status: Accepted. Recorded from code comments, 2026-12-12.

## Context
Lichess's arena list (`/api/tournament`) answers in three groups: started, created and recently
finished. A signed-in account's teams add arenas and Swiss events of their own. Some of those
arenas are also in the public list. A team's events come from two reads, its Swiss events and its
arenas, and either can fail.

## Decision
- The timeline lists all three of Lichess's groups. Recently finished arenas stay in the list for
  context, and the page shows them faded. Only a team's events that are not finished are added.
- An arena that is both in the public list and in a team's list is listed once, as the team's
  (with its `team` set).
- A team whose events cannot be read adds one problem line. If its Swiss list failed, a failed
  arena list adds no second line for that team. The other teams still load.
- The timeline reads the events of only the first `TIMELINE_TEAMS` (eight) teams Lichess
  lists, one request at a time as Lichess asks. Later teams are not read, and the timeline does
  not mention them.
- Asked for no account, the core reads only the public list and keeps it for `PUBLIC_ARENAS_TTL`
  (ten seconds). The next read for an account uses that copy up instead of asking Lichess for the
  same list again; every other read asks Lichess. So a page can show the public list first and
  the teams' events after it without one more request (ADR 0228).

## Consequences
A change to the timeline must not drop the finished group, list an arena twice, or name a team in
two problem lines. The merge stays in the core: a page replaces the public list with the full one,
and never joins the two itself.

## Where
- `crates/kchess-core-lichess/src/lichess/tournaments/list.rs`: `tournaments`, `public_arenas`,
  `team_events`, `TIMELINE_TEAMS`
- `crates/kchess-core-lichess/src/lichess/accounts/mod.rs`: `Lichess::keep_public_arenas`,
  `Lichess::take_public_arenas`, `PUBLIC_ARENAS_TTL`
