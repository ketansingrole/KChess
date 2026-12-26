# 0445. The core keeps an account's tournament membership only when no newer change to it came meanwhile

Status: Accepted. Recorded from code comments, 2026-12-11.

## Context
The core remembers the tournaments each account joined, keeps that account's Lichess event stream
open while it is in one (pairings arrive on it), and hands the arenas it is in to the online
session, which locks engine help while there is one
(`crates/kchess-core-lichess/src/lichess/online/session/arenas.rs`). Lookups, joins and leaves of
one event run at once, from other windows too, and each waits on Lichess before it writes. Bugs
seen:
- A join wrote the membership back after a leave (another window) had forgotten it while the join
  waited for the details: the stream stayed open for a tournament the account had left.
- A leave forgot a membership a join had kept meanwhile: the stream closed while Lichess had the
  account entered.
- A lookup answered from before a join, or a leave and a join again, erased the membership, and
  pairings stopped keeping the stream open.
- Counting every forget as a change let a lookup's forget make a join under way keep nothing,
  although Lichess had it entered.
- One count per event let another account's join make the second of two accounts joining one
  event remember nothing.
- A finished Swiss event's membership was kept for good, its account's stream open for it
  (2026-12-03, `simulation::tournaments`).

## Decision
- `MembershipChanges` counts the changes of each event's memberships, for the event as a whole
  and for each account. An account's count is their sum; both only grow, so it is the same only
  while neither changed.
- A lookup, join, leave or `Core::learn_end_later` reads its account's count as it begins and
  writes only if the count is still the same.
- `Forget::Change` (a leave, the event finished or terminated) counts as a change; `Forget::Lookup`
  does not, since a lookup's answer is never newer than a join's success.
- A lookup forgets an arena membership only for the looked-up account, only if it was kept as the
  lookup began, only on an answer signed in as that account (an anonymous one has no place for
  anyone), and only when `me` is absent or withdrawn. A Swiss event's detail says nothing of the
  account's place, so a lookup never forgets one.
- A finished or terminated event is forgotten for every account.
- A join checks the account's epoch (`account_epoch`) after each wait: a logout or removal
  meanwhile ends its work, so it keeps no stream open and remembers nothing for an account that is
  gone. A regression test holds it (2026-11-15: a join waiting for the arena's details while its
  account logged out still remembered the tournament, so the lobby reopened for an account that
  was gone).
- A joined arena is kept until its `finishesAt`. An event whose detail gives no end (a Swiss
  event, or an arena whose detail has no `finishesAt`) is kept for a day.
- `Core::sync_arenas` runs after every change to the memberships, and as the core starts.

## Consequences
A new path that writes or forgets a membership must read the count before it waits on Lichess and
check it inside the write, and decide whether its forget is a change. A change in one account's
membership must not move another account's count.

## Where
- `crates/kchess-core/src/facade/tournaments.rs`: `MembershipChanges`, `Forget`, `Core::forget_tournament`, `Core::learn_end_later`, `Core::sync_arenas`, `tournament`, `join_tournament`, `leave_tournament`, `terminate_tournament`
- `crates/kchess-core-store/src/store/library.rs`: `remember_tournament`, `forget_tournament`
- `crates/kchess-core/tests/core/simulation/tournaments.rs`: `random_arenas_bring_every_pairing_to_the_board`,
  `random_swiss_events_bring_every_pairing_to_the_board`
- `crates/kchess-core/tests/core/facade_tournaments.rs`:
  `a_joined_tournament_is_kept_until_it_is_left_withdrawn_or_finished`,
  `a_join_answered_after_a_logout_remembers_nothing`
- `crates/kchess-core-lichess/src/lichess/tournaments/event.rs`: `tournament_signed`, which
  reports whether the detail was read with the account's login, the only case in which a missing
  `me` says the account is not in the event
