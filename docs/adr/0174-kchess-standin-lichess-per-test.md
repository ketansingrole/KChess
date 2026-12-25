# 0174. Each test owns its stand-in Lichess, telling sign-ins apart by their login

Status: Accepted. Recorded from code comments, 2026-12-10.

## Context
The app's end-to-end tests and `cargo xtask bench` point the core at a stand-in Lichess on
127.0.0.1 through its test origin. Tests run side by side in one process, so state one test
leaves in the stand-in must not reach another, and a test that never signs in must not see an
account at all. The stand-in does not depend on the core, so it cannot read the permissions
KChess asks for itself.

The stand-in also copies what Lichess does where the app's tests depend on it:

- The account's own studies' `Last-Modified` lies long before this computer's clock.
- Lichess's game export leaves out an ongoing game's last three plies. TV's Blitz, Bullet and
  Classical games are built on it: Blitz's export (`e4 d5`) stops three plies short of its feed
  position (`AFTER_E4_D5_EXD5_QXD5_NC3`), and those three plies are the only ones that reach it;
  Bullet's (`e4 e5 Nf3`) stops three short of `AFTER_E4_E5_NF3_NC6_BC4_BC5`, which the missing
  plies could reach in either order; Classical's export answers 500.
- The featured game has a feed of its own at `/api/tv/feed`, with no channel in its path.
- The followed players' games stream (`/api/stream/games-by-users`) lists a game only when both
  its players are among the names asked for; `FOLLOWED_PAIR` is the only pair it lists a game for.
- A team battle's detail sends each team as `[name, flair]` under `teamBattle.teams`, and in
  `joinWith` the battle's teams the signed-in account is in (`battle`), as ADR 0454 reads them.
- The account's event stream announces only a game still under way, as Lichess does and as
  `/api/account/playing` answers. A finished game announced again when a new seek reopened the
  stream read as the seek's game: the core took it up and cancelled the seek, before the seek was
  even sent when the run was slow (New opponent, Linux CI).
- Anonymous training (`GET /api/puzzle/next`) is public, but the stand-in draws a puzzle only
  when the request asks for `TRAINED_THEME` (`angle=mateIn1`), numbering each draw from
  `Stand::puzzles_drawn`. Any other theme is left unanswered, so the pages other tests open
  without signing in still find Lichess out of reach.
- A player's activity (`/api/user/<name>/activity`) is public and lasts a few weeks, as Lichess
  sends it, counted in days back from today. The stand-in makes it up from the name, shifting the
  days and the ratings by it, so the timeline of several followed players merged on the Friends
  page (`the_timeline` in `apps/gpui/src/e2e/screens.rs`) interleaves and its ratings move both
  ways.

## Decision
`Lichess::start` starts an HTTP/1.1 server of the test's own, on its own port, holding everything
it shares between requests in its `Stand`: the sessions, the players' played time, the requests
it had no answer for (`unknown`), and the permissions a login is granted (`every_scope`), which
whoever starts it names from the core's list (`stand_in` in the e2e harness). `Lichess::session`
makes a `Session` per sign-in, keyed by a code counted up in `Stand`; `token` makes the login
`lip_e2e_<code>` from it, and `login` reads the code back. A request that no public page answers
and that carries no known login is dropped unanswered (`serve`), so to a test that does not sign
in Lichess cannot be reached, as if nothing listened. `Session`
holds what a test or the benchmark sets and what the app's own requests change. A page no test or
benchmark opens has no answers here: `unknown` names its requests once one does.

Without the benchmark's TV line, a channel the stand-in has no game for, Top rated (`best`) among
them, is left unanswered, though the Watch page opens `best` first: the tests expect it to fail.
While the benchmark's line plays (`Stand::tv_line`), every channel, `best` included, plays it, and
`TV_FEATURED`'s spectators' chat is empty. `THINKING_GAME`'s stream sends its description and then
nothing, while its spectators chat.

## Consequences
No state lives in a process-wide global: what one sign-in holds belongs in `Session`, what the
whole stand-in holds in `Stand`. A new answer for a public page must not need a login, and one for a
signed-in page must go through `signed_in`. Each test pays for a server of its own.

- `login_owner` locks the session a login belongs to, and sessions are not reentrant, so a
  handler that resolves logins does so before it locks its own session: the organiser of a bulk
  pairing is one of its players (`paired_players` runs before `bulk_pairings` takes the lock).

## Where
- `crates/kchess-standin/src/lichess.rs`: `Lichess::start`, `Lichess::session`, `Stand`
- `crates/kchess-standin/src/lichess.rs`: `serve`, `token`, `login`, `signed_in`, `Session`
- `crates/kchess-standin/src/lichess/board.rs`: `event_stream`, `board_stream`, `playing`
- `crates/kchess-standin/src/lichess/account.rs`: `public_accounts`, `activity`
- `crates/kchess-standin/src/lichess/studies.rs`: `STUDIES_MODIFIED`
- `apps/gpui/src/e2e/mod.rs`: `stand_in`, `Harness::signed_in`
- `crates/kchess-standin/src/lichess/watch.rs`: `tv`, `watching`, `watched_lists`, `FOLLOWED_PAIR`,
  `TV_BLITZ`, `TV_BULLET`, `TV_CLASSICAL`, `THINKING_GAME`
- `crates/kchess-standin/src/lichess/tournaments.rs`: `battle`, `login_owner`, `paired_players`,
  `bulk_pairings`
- `crates/kchess-standin/src/lichess/board.rs`: `own_games`
- `crates/kchess-standin/src/lichess/social.rs`: `public_games`, `TRAINED_THEME`
- `crates/kchess-standin/src/lichess/players.rs`: `public_rankings`
