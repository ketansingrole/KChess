# 0929. The computer's turn is planned in the domain

Status: Accepted. 2026-12-13.

## Context
The computer page decided, with flags of its own, where the computer's next move comes from (a
player's own games, the opening explorer, a search that plays like people of a rating, or the
engine), when a player or people have run out of games, and when failed searches stop being
retried. Another frontend playing the computer would have had to copy those rules.

## Decision
- `kchess_domain::games::turns::Turns` holds them: `source` names where a turn's move comes
  from, `no_move_found` and `explorer_unavailable` record running out of games and name the
  next source, and `began`, `answered`, `failed`, `engine_missing` and `try_again` keep the
  retry: a search that fails twice running stalls until tried again.
- `ComputerGame` stays the owner of the game's rules; the page keeps only the calls to the core,
  the sounds and the announcements.

## Consequences
- The rules are tested without a window, and a CLI or another frontend can plan the same turns.
