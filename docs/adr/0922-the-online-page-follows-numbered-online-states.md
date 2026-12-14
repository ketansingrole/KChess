# 0922. The online page follows numbered online states

Status: Accepted. 2026-12-13.

## Context
The online page applied every `online:state` report in the order it arrived. The session
epoch kept a report from an ended session out, but within one session nothing stopped an
older report delivered late from replacing a newer one, and after a reconnect the page knew
nothing until its own `resumeOnline` answered.

## Decision
- The page follows `online:revised` (ADR 0920) with `Follow` (ADR 0917): it reads the
  `watchOnline` snapshot when it starts and after every reconnect, holds reports that arrive
  meanwhile, and applies a report only when its revision is newer than the one it shows.
- `online:state` is ignored while the page follows. The switch that kept the old path,
  `KCHESS_ONLINE_LEGACY`, went with ADR 0930: the page no longer works the game out itself.
- Reading the snapshot is not a recovery: the page still asks `resumeOnline` when it starts
  and after a reconnect, as before, and that check is shared (ADR 0920).

## Consequences
- An older report can no longer replace a newer one, whatever order the events arrive in.
- The session epoch check in the domain model stays, so a report from an ended session is
  still refused even if it carries a newer revision.
