# 0090. The Lichess simulation reproduces lila's own rules where KChess depends on them

Status: Accepted. Recorded from code comments, 2026-12-10.

## Context
The core's simulation tests run against an in-memory Lichess, so they only prove what they prove if
it answers as lila (Lichess's server) does. These are facts about those outside systems that the
simulation's code cannot show on its own:

- An open stream sends a keep-alive blank line about every six seconds.
- A move answered 502, or whose answer never arrives, may have been played: those answers are
  ambiguous, and a move must never be retried on them.
- The account's event stream replays the games in progress on every connect. A game's stream
  closes once the game is over.
- Players have a chat on the web only outside an event's or a simul's game, whose page shows the
  event's chat instead (lila's `hasChat`); the Board API reads and writes it all the same, so a
  person on the web says nothing there and never reads it.
- Lila sends the spectators' room only to a bot's game stream (`GameStateStream`), not to a Board
  account's. There is no spectators' chat until someone speaks in it (`Api.gameChat`).
- An arena scores a win 2, a draw 1 and a loss 0, doubled after two wins in a row until the player
  fails to win.
- A team battle scores each team by its best five players (`nbLeaders`), and lists the teams best
  first with those leaders (`apiTeamStanding`), each as a light user with a title, flair and
  patron colours when they have them. Its detail lists each team's name and flair and the teams
  the player may join with.
- A Swiss event's results (`playerResult`) give a point a win, ranked by points, then tie-break
  (Sonneborn-Berger), then name.
- A Swiss event takes only its team's members, a player coming back too (`SwissApi.join`). An
  arena for a team's members takes them, or a player who joined before (`TournamentApi.join`'s
  verdicts, `verify.rejoin`). A team battle takes a first join only with one of its teams the
  player is in; joined before, the player comes back without one. Withdrawing needs no team.
- A bulk pairing is refused when an unpaired one that pairs at the same time shares a player with
  it. It can be deleted only before its games are made.
- Lila keeps the latest 150 lines of each room of a game's chat, the players' and the
  spectators' separately (`ChatApi.persistLine`'s `$slice`).
- Lila's flood control drops a line its sender repeats soon after (the simulation takes ten
  seconds) silently: the post still answers `ok`. A line said is heard as a `chatLine` on the
  game's streams open at that moment; one said after the game ended, its streams closed, is heard
  by no one. The Board API reads the players' room (`GET /api/board/game/{id}/chat`) as an array
  of lines; anyone reads the spectators' room (`GET /api/game/{id}/chat`) as `{ "lines": [...] }`;
  both give only the lines lila keeps.
- A Lichess team (`controllers/TeamApi`, `controllers/team/Team`, `lila.team.TeamApi`,
  `TeamUpdateApi`): joining an open team needs its password when it has one; joining a closed team
  needs a message and asks its leaders, once only: a member, or a player who asked before (a
  declined request too), changes nothing by asking again. A member who joins again is unchanged.
- Leaving a team cancels the player's pending request when there is one, else leaves; the team's
  only leader cannot leave.
- A leader accepts a request (the player joins) or declines it (it stays, declined); answering a
  request that is not there is refused. Removing a member (lila's `kick`) leaves a declined
  request behind, so they cannot ask again.
- A leader's message to every member (`TeamUpdateApi`) is refused when the same text went to the
  team in the last ten minutes (`dedup`), whether or not that one was sent, and past two in a week
  (ten credits, five a message); it reaches every member, the leader too.
- Team messages read back six to a page (`maxPerPage`), the newest first; reading one team's page
  marks its messages seen.
- A Lichess TV channel features one game at a time, each played to its end by others, then the
  next. Its feed (`/api/tv/{channel}/feed`) sends the featured game (`featured`) on connect and
  whenever the channel turns to the next, then each move (`fen`), its FEN carrying the move number;
  it has no keep-alive, so it is silent while a player thinks, sometimes for a minute. A gallery
  talks in each game's spectators' room while it is on, and a little after it ends.

## Decision
The simulation answers by these rules, and names lila's function where it copies one.

## Consequences
When lila changes one of these, the simulation changes with it, or the tests prove behaviour
against a Lichess that no longer exists. A new route copies lila's behaviour, not what the core
expects.

## Where
- `crates/kchess-core/tests/support/lichess_sim.rs`: module docs
- `crates/kchess-core/tests/support/lichess_sim.rs`: `HEARTBEAT`
- `crates/kchess-core/tests/support/lichess_sim.rs`: `Game::players_talk`
- `crates/kchess-core/tests/support/lichess_sim.rs`: `BATTLE_LEADERS`
- `crates/kchess-core/tests/support/lichess_sim.rs`: `Battle::standings`
- `crates/kchess-core/tests/support/lichess_sim.rs`: `Event::arena_score`
- `crates/kchess-core/tests/support/lichess_sim.rs`: `Event::arena_detail`
- `crates/kchess-core/tests/support/lichess_sim.rs`: `Event::swiss_results`
- `crates/kchess-core/tests/support/lichess_sim.rs`: `SimLichess::event_post`
- `crates/kchess-core/tests/support/lichess_sim.rs`: `SimLichess::bulk_create`
- `crates/kchess-core/tests/support/lichess_sim.rs`: `SimLichess::bulk_change`
- `crates/kchess-core/tests/support/lichess_sim.rs`: `SimLichess::answer`
- `crates/kchess-core/tests/support/lichess_sim.rs`: `SimLichess::event_stream`
- `crates/kchess-core/tests/support/lichess_sim.rs`: `SimLichess::chat_answer`
- `crates/kchess-core/tests/support/lichess_sim.rs`: `World::simul_move`
- `crates/kchess-core/tests/support/lichess_sim.rs`: `World::say`
- `crates/kchess-core/tests/core/simulation/chat.rs`: `simulate`, `shows_all`
- `crates/kchess-core/tests/support/lichess_sim_teams.rs`: `PER_PAGE`, `DEDUP_MS`, `PER_WEEK`,
  `Teams::answer`, `Teams::page`
- `crates/kchess-core/tests/support/lichess_sim_chat.rs`: `FLOOD_WINDOW`, `KEPT`, `Chat::say`,
  `Chat::end`, `Chat::said_while_on`, `Chat::players_json`, `Chat::spectators_json`
- `crates/kchess-core/tests/support/lichess_sim_tv.rs`: `Tv`, `TvGame::featured`, `TvGame::moved`,
  `TvGame::feed_fen`
