# 0291. The tournament wire types carry fixed units, Lichess's keys and meanings of absence

Status: Accepted. Recorded from code comments, 2026-12-10.

## Context
The tournament and bulk pairing contract types
(`crates/kchess-contracts/src/types/tournaments.rs`) cross the wire between the core and every
frontend, and most mirror what Lichess sends or takes. Their field names are part of that wire.
Many fields are in a unit the name does not give (seconds here, minutes there, milliseconds for
times), and many options mean something when absent. Lichess fixes several of these meanings,
and frontends label, count down and validate on them.

## Decision
The core fills, and takes, the types with these meanings.

Lists and standings
- `TournamentSummary.variant` and `BulkPairing.variant` are Lichess's variant key; one KChess
  does not play is kept as Lichess sent it (`Named<Variant>`).
- `TournamentClock.limit` and `increment` are seconds on the clock and seconds added a move.
- `TournamentSummary.minutes` is an arena's length in minutes; a Swiss event has rounds instead.
- `TournamentSummary.playable` is true when the Board API can play its games and KChess knows its
  variant; otherwise `problem` says why it cannot be played here.
- `TournamentSummary.freq` is how often Lichess runs it (`hourly`, `eastern`, `weekly`...), absent
  for events players made. `max_rating` is the highest rating that may join.
- `TournamentList.problems` names the account's teams whose Swiss events could not be read, and
  other notes; `led_teams` are the teams the account leads, for which it may create Swiss events.
- `TournamentStanding.sheet` is an arena's score sheet, one digit a game, newest last;
  `performance` is a finished arena's performance rating; `team` is the player's team in a team
  battle.
- `TeamBattle.nb_leaders` is how many of each team's leaders score; `join_with` are the battle's
  teams the signed-in account is in, those it may join with.

An arena's detail
- `TournamentDetail.standing_page` is the leaderboard page shown, ten players a page.
- `TournamentDetail.me` is present when the account asked as has joined.
- `TournamentDetail.next_round_in` is a Swiss event's wait until its next round.
- `TournamentDetail.created_by` is the creator's Lichess user id (lower case).
- `TournamentExtras.featured` is the top game being played now and `duels` the games being
  played now; `podium` (the top three) and `stats` come once it has finished.
- `TournamentClocks` are the seconds left on each clock.

Creating events
- `NewArena.name` and `NewSwiss.name` empty ask Lichess for a random Grandmaster name.
- `NewArena.clock_time` is minutes on each clock; `wait_minutes` counts from now unless
  `start_date` is set; `start_date` is milliseconds since the Unix epoch.
- `NewSwiss.clock_limit` and `clock_increment` are seconds; `starts_at` is milliseconds since
  the Unix epoch, ten minutes from now when absent; `round_interval` is seconds between rounds,
  absent (or -1) for Lichess's choice and 99999999 for rounds started by hand.
- `password` on both is an entry code players must type to join.
- The Swiss form offers only what Lichess takes, and the check holds a Swiss event to the same:
  clocks from `SWISS_CLOCK_SECONDS` (`clock.limit`, in seconds), increments of 0 to 120 seconds, 3
  to 100 rounds, and waits from the check's `SWISS_ROUND_INTERVALS` (`roundInterval`, in seconds),
  with -1 (`LICHESS_PICKS_WAIT`, sent as no `round_interval`) for Lichess's choice and 99999999
  (`ROUNDS_STARTED_BY_HAND`) for each round started with Next round. The increments and rounds
  the form lists are only some of those; editing an event lists its own values beside them.
- `RoundDate`, the date a Swiss event's next round is set to, is milliseconds since the Unix epoch.
- `NewSwiss.starts_at` is checked to be a finite, whole, non-negative number of milliseconds before
  it is turned into an integer, so the conversion loses nothing.

Bulk pairings (Lichess's `/api/bulk-pairing`)
- Every time is milliseconds since the Unix epoch. `BulkPairing.pair_at` is when the games are
  created and `paired_at` when they were; `start_clocks_at` is when their clocks start on their
  own, never when unset.
- `BulkPairing.clock` is seconds on each clock and added each move, none for correspondence.
- Every player of a `NewBulkPairing` is an account connected here: Lichess takes each player's own
  login, and KChess holds only its own accounts' logins. Its `clock` or `days` (a move, for
  correspondence) is set; `fen` is a starting position for standard chess; `pair_at` unset means
  now; `start_clocks_at` unset means the clocks start when the players move; `message` carries
  `{game}` (and `{opponent}`), is Lichess's own when unset and none when `{noMessage}`. The
  pairing form's message switch on leaves `message` unset, so Lichess sends each player its own
  message with the game's link; off sends `{noMessage}`, and no message goes.
- A `NewBulkPairing` of real-time games pairs each player once; correspondence games (`days` set)
  may pair a player more than once.

## Consequences
A change to any of these meanings is a wire change: the core, the frontends, the checks in
`crates/kchess-contracts/src/check/tournaments.rs` and `crates/kchess-contracts/src/check/online.rs`
and the wire schema change together. A field keeps its name; a new meaning gets a new field.

## Where
- `crates/kchess-contracts/src/types/tournaments.rs`: `TournamentClock`, `TournamentSummary`,
  `TournamentList`, `TournamentStanding`, `TeamBattle`, `TournamentClocks`, `TournamentExtras`,
  `TournamentDetail`, `NewArena`, `NewSwiss`, `BulkPairing`, `NewBulkPairing`
- `crates/kchess-core-lichess/src/lichess/tournaments/arena.rs`
- `crates/kchess-page-tournaments/src/pairings.rs`: `Form::message`, `BulkPairings::pairing`
- `crates/kchess-contracts/src/check/online.rs`: `NewBulkPairing`
- `crates/kchess-page-tournaments/src/swiss.rs`: `INCREMENT_SECONDS`, `ROUNDS`, `WAITS`,
  `LICHESS_PICKS_WAIT`, `ROUNDS_STARTED_BY_HAND`
- `crates/kchess-contracts/src/check/tournaments.rs`: `SWISS_CLOCK_SECONDS`,
  `SWISS_ROUND_INTERVALS`, `RoundDate`, `NewSwiss`
