# 0053. A team's loads outlive the team open, and its writes report a reconnect through the team's load

Status: Accepted. Recorded from code comments, 2026-12-09.

## Context
The open team's reads (the team, events, members, messages, requests) can still be answering when another team opens. Writes (join, leave, kick and the like) run side by side, so they have no single load of their own to say that the account must connect again.

## Decision
`TeamView` keeps its `Loading`s from team to team; `reset` stops them, so an answer for a team left behind never counts for the next. Writes under way are only keys in `pending` (e.g. `kick:bob`) whose buttons wait; a write answered with "connect again" is said through the team's own `loading` (`show_reconnect`) and read by `needs_reconnect`, until the team is read again, which signing in does (`TeamsPage::signed_in`), or another opens.

The team is read first, then its tournaments and members, whatever its answer: the tournaments need no login, so asked together they would take Lichess's single place first and hold back the header.

## Consequences
Opening a team must go through `reset`. A new write keeps no `Loading` of its own; a new read joins `reset`'s list and `needs_reconnect` if it can ask to reconnect.

## Where
- `crates/kchess-page-teams/src/team.rs`: `TeamView`, `TeamView::reset`, `TeamView::needs_reconnect`, `TeamsPage::load_team`
