# 0314. The Following timeline is built from each followed player's public activity, worded in the core

Status: Accepted. Recorded from code comments, 2026-12-11.

## Context
Lichess's own timeline answers only the login of its mobile app, so KChess cannot ask for it.
Every player's activity (`/api/user/{u}/activity`) is public, but Lichess asks for one request at
a time and answers a burst with a minute's lockout. The player's page shows the same activity the
timeline reads, and every frontend should show the same lines.

## Decision
- `Lichess::timeline` reads the activity of at most `TIMELINE_PLAYERS` players on the Following
  list, one after another, never at once. A player whose activity cannot be read is logged and
  left out; only when none can be read is the first failure the answer.
- `Lichess::activity` goes through the profile cache (`cached_fetch`), so the timeline and the
  player's page share one read for a few minutes. The cache keeps the answer as Lichess sent it,
  and `read_activity` reads it into days of lines on every answer; a day with nothing to show, or
  without its start, is left out.
- The entries are sorted newest day first with a stable sort, so a day keeps each player's lines
  together, in the Following list's order, then cut to `TIMELINE_SIZE`.
- `Lichess::cached_timeline` builds the same lines from each player's stored activity and asks
  Lichess nothing. Following asks for both when it has no timeline to show: fifteen requests in a
  row held the first one after each launch back for 1.9 s at a 100 ms delay and 7.3 s at 400 ms.
  The stored lines show at once, with a spinner beside the heading until Lichess's answer
  replaces them. They never replace an answer already shown, and none stored still shows as
  loading, not as nothing new.
- Activity and timeline lines are worded in the core (`activity_items` and the functions it
  calls), so every frontend shows the same text.

## Consequences
The stored lines are as old as the last read, with no bound
([0104](0104-lichess-profile-cache.md)); every line is under its date. A player no longer
followed is left out, and removing one deletes their stored activity.

Reading players in parallel, or more of them, risks the lockout for every request. A change to
the sort must stay stable, or a day's lines from one player scatter. A change to the cached
answer's shape must still read through `read_activity`, which reads old cached copies too.

## Where
- `crates/kchess-core-lichess/src/lichess/social.rs`: `Lichess::timeline`,
  `Lichess::cached_timeline`, `Lichess::activity`,
  `read_activity`, `activity_items`, `player_timeline`, `TIMELINE_PLAYERS`, `TIMELINE_SIZE`
