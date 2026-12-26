# 0129. Engine help stays off while a Lichess game is live, sought or not yet known to be over

Status: Accepted. Recorded from code comments, 2026-12-10.

## Context
A real-time Lichess game may be running when KChess starts or its core restarts, and the core
cannot know until Lichess has answered whether one was left running. The core holds its own lock
on engine help: it says what help it lends (`online:assistance` reports, the `assistanceStatus`
call), and it keeps help locked as it starts, until a check for a game in progress answers. A check can fail for a moment (Lichess or the
network unreachable), and help stays locked until one answers.

The core's automatic game reviews are held by the same lock. The flag the online state hook
keeps (`Core::busy`) starts clear, so a core whose first call never checked for a live game (a
command line's first call) once ran reviews while the account was playing on Lichess.
The core holds that lock for every game an account may be playing, not only the one on the
board. The Board API cannot play some real-time games (a bullet game on the website): they never
open in KChess, yet once left help lent all game long. A check of Lichess's games can begin
before a game started or finished and answer after; one from another window can answer after a
newer one. A recovery can put a game on the board before every account was checked. An account
in an arena that is not paused may be paired at any moment.
A lookup is refused while help is held back. Just after an account is connected, the explorer's
lookup can go before the check for a game in progress has answered, so it is refused although no
game is running.

Lichess may pair an account in an arena at any moment, and its event stream can take a minute to
say so, so help stays locked from a join that succeeded until a pause that did, not only while a
pairing is known. Once the arena stops pairing, the lock lasts until it finishes (`finishesAt`),
whether or not the finished event is looked up.

A page opened as the app starts asks before Lichess has answered whether a game is in progress,
so its request is refused (`ErrorKind::Withheld`). The Database page kept that refusal until a
filter changed (2026-11-25). Seeing help switch off and on is not a reliable cue to ask again:
both changes can land in one notification, or while the refused request is still on its way.

The Analysis page looks up the stored review of its main line through the core (`ReviewGet`).
While engine help is held back the core would refuse that lookup. The page once marked the line as
looked up even when the lookup was refused, so it was never asked for again.
The game database's searches (`gameDbGames`, `gameDbGame`) are lookups held back during a live
game like any other `#[assist(Lookups)]` call, so the command line asks `resumeOnline` first,
letting the core check that no game is in progress before it searches; without it a command
line's first call is refused.

The arenas an account is in come from the library: `joinTournament` keeps a membership, and a pause
or the arena's end forgets it; the core hands each new reading of them to the session
(`Core::sync_arenas`, `OnlineSession::arenas_reading`, then `OnlineSession::set_arenas` with each
arena's end on the wall clock, in milliseconds). On 2026-12-03 help was lent in the seconds between
a pairing and its start reaching KChess (`simulation::tournaments`), which is why help stays locked
for the whole time an account is in an arena (`Assistance::Arena`), not only while a pairing is
known.

## Decision
The online state keeps the help the core last reported (`OnlineState::assistance`), starting
locked (`Assistance::Unverified`), and treats the core's lock as the one that counts, not its own
phase. The core retries a check that failed for now on its own
(`OnlineSession::resume_until_answered`, `recheck_later`): it waits `RECHECK` (15 seconds,
doubling up to 5 minutes, for as long as it takes), and asks at once when the network returns
(`Connectivity::back_online`). It stops once a check answers, a game is on the board or a
newer check is asked for (`stop_rechecking`), and a check that fails for good (a login refused)
is not retried. What a retry finds reaches the app as `online:rechecked`
(`CoreEvent::OnlineRechecked`), which the online state takes as the answer to its check; the
app itself never retries. A page's Check again asks at once, replacing the core's pending
retry. The explorer remembers a refused lookup (`Refused`) and makes
it again once help is lent (`PositionExplorer::look_again`).

The core's reviews ask `Core::engines_blocked`, which is blocked when either that flag or the
online session's own check (`assistance_blocked`) says help is withheld.
- Real-time games played elsewhere (`State::elsewhere`) lock help as a game on the board does,
  until they finish. Each carries the change (`State::elsewhere_changes`) that added it, counted
  by what the game streams tell (`State::started_elsewhere`, `State::finished_elsewhere`) and by
  each game a check adds. A check that began at change `began` (`State::found_elsewhere`) keeps
  every game added since, never brings back one the streams said finished (`State::finished`,
  the last `FINISHED_KEPT`), and with an account unchecked drops nothing. A game a check adds is
  stamped as a change of its own, not with the check's start, so an older check answering later
  without it keeps it.
- When a recovery put a game on the board before every account was checked
  (`State::accounts_unchecked`), help stays locked after the board's game ends, until a check of
  every account answers (`OnlineSession::ongoing`, or a recovery that finds no game) or every
  other account's watcher has opened (`State::others_watched`). An account whose stream
  has opened once (`State::watch_established`) stays known through a later drop; one whose
  stream Lichess refused for good, a login revoked (`State::watch_refused`), is unknown until it
  is watched again.
- Help stays locked until each arena an account is in, not paused, ends (`State::arenas`,
  `OnlineSession::set_arenas`); only the newest reading begun is applied (`State::arenas_read`,
  `State::arenas_applied`), and `State::arenas_expiry` ends the lock of the one that ends first.
- `OnlineSession::set_arenas` refreshes assistance only when whether the account is in an arena
  changed, since each run of the state hook supersedes the engine's search; the expiry task
  (`State::arenas_expiry`) likewise refreshes only when the end of the earliest arena changes it,
  so an arena that ends without anyone looking it up ends its lock with it.
- Before each state is reported, the state hook (`StateHook`, `Inner::state_hook`) runs with
  whether a live game or the startup check is in progress (`reports_live_game`) and whether
  assistance is blocked: a live game stops the engines and the watch, and the engines' busy state
  is refreshed.
- A page keeps `Refused` beside its request. The refusal itself marks the request (`withheld`),
  and an observer of the live game (`Refused::watch`) makes it again once help is lent.
- When the refusal arrives after help was already lent, no change of help is left to answer it,
  so `Refused::answered` asks again at once, but only once (`made_again`): a request made again
  that is refused too waits for help to change rather than looping.
- That ask is deferred until after the current update (`cx.defer`), as `again` may replace the
  task that delivered the answer; a view closed meanwhile asks nothing.
- `asking` clears both marks: a newer request, or none, makes an earlier refusal irrelevant.
- The wire's `Assistance`, reported on `online:assistance` whenever it changes and answered by
  `assistanceStatus`, says why help is withheld: `LiveGame` while a live Lichess game is played
  or its end has not been seen; `Unverified` while Lichess has not confirmed that no game is in
  progress (the check is running, or failed); `Arena` while an account is in a Lichess arena and
  not paused, since Lichess may pair it at any moment and its stream can take a while to say so.
- The online state's read of what help the core lends (`OnlineState::read_assistance`) is dropped
  when the core has reported a change since it was asked (`assistance_reports`), so a slower answer
  never overwrites a newer report.

The Books page observes the live game (`kchess_ui_board::live_game::handle`): the moment a live
Lichess game starts its search stops and its arrows go, on screen too; once it is over, the
engine follows the board again.

The hook (`adopt_state`) stops the engines and the watch while a live game (or the startup check)
is in progress, and also stops the engines when assistance turns blocked for another reason (a
game played elsewhere); then the engines' busy state is set to whether assistance is blocked. A
game played elsewhere once only blocked new help, and an analysis already running went on through
it.
`AnalysisPage::follow_review` asks for a main line's review only while help is lent
(`AnalysisPage::assistance_allowed`), and marks the line as looked up (`looked_up`) only when it
asks. The page observes the live game, and when help is lent again it calls `follow_review`, which
makes the lookup it held back.

## Consequences
The app must never unlock help on its own reading of the game's phase alone. A change to the
check must keep a check that failed for now retried by the core (`resume_until_answered`), and
the app must keep adopting `online:rechecked`, or help stays locked for good.

## Where
- `crates/kchess-page-online/src/state/mod.rs`: `OnlineState::assistance`, `resume_quietly`, `init`, `OnlineState::checked` (takes `CoreEvent::OnlineRechecked`)
- `crates/kchess-page-online/src/state/assistance.rs`: `OnlineState::pause`, `check_again`
- `crates/kchess-core-lichess/src/lichess/online/session/sessions.rs`: `OnlineSession::resume_until_answered`, `stop_rechecking`, `recheck_wanted`, `recheck_later`
- `crates/kchess-core-lichess/src/lichess/online/session.rs`: `RECHECK`
- `crates/kchess-core/src/facade/online.rs`: `resume_online` (`ResumeOnline` goes through `resume_until_answered`)
- `crates/kchess-core-lichess/tests/lichess/lichess_online.rs`: `a_check_that_fails_for_now_is_tried_again_by_the_core_after_a_growing_wait`, `a_check_that_fails_for_now_is_tried_again_once_the_network_returns`, `a_check_asked_for_again_replaces_the_cores_own`
- `crates/kchess-core/src/core.rs`: `Core::review_bridge`, `Core::engines_blocked`
- `crates/kchess-ui-board/src/testing.rs`: `follow_assistance`
- `crates/kchess-core-lichess/src/lichess/online/state.rs`: `State::elsewhere`, `State::elsewhere_changes`, `State::finished`, `State::found_elsewhere`, `State::accounts_unchecked`, `State::watch_established`, `State::watch_refused`, `State::arenas`, `reports_live_game`, `StateHook`
- `crates/kchess-core-lichess/src/lichess/online/session/watchers.rs`: `State::others_watched`
- `crates/kchess-core-lichess/src/lichess/online/session/arenas.rs`: `OnlineSession::set_arenas`,
  `OnlineSession::arenas_reading`, `State::in_arena`
- `crates/kchess-ui-explorer/src/lib.rs`: `PositionExplorer::subscribe`, `PositionExplorer::look_again`
- `crates/kchess-page-books/src/lib.rs`: `BooksPage::new`
- `crates/kchess-ui-board/src/live_game.rs`: `Refused`, `Refused::watch`, `Refused::answered`, `init`
- `crates/kchess-page-watch/src/broadcast_engine.rs`: `assistance` (no broadcast engine help during the player's own Lichess game)
- `apps/cli/src/db.rs`: `run`
- `crates/kchess-page-computer/src/draw.rs`: `ComputerPage::render_banner` (while the check for a
  Lichess game has failed, `Pause::Unverified`, the computer waits and the banner says so with
  Check again, rather than showing nothing)
- `crates/kchess-page-database/src/follow.rs`: `DatabasePage::follow_databases` (opened as the
  app starts, the page asks before Lichess has answered whether a game is in progress; refused, its
  games are listed once help is lent, through `Refused::watch` calling `DatabasePage::load`)
- `apps/cli/src/play.rs`: `computer_game` (asks `ResumeOnline` before a game against the
  computer starts, so the core checks for a live Lichess game and refuses engine help on every
  search while one is live)
- `crates/kchess-core-lichess/src/lichess/services.rs`: `Services::new`, `adopt_state`
- `crates/kchess-page-analysis/src/review/data.rs`: `AnalysisPage::follow_review`
- `crates/kchess-page-analysis/src/follow.rs`: `AnalysisPage::follow_app`
- `crates/kchess-contracts/src/types/review.rs`: `Assistance`
- `crates/kchess-core/tests/support/mod.rs`: `check_no_game_is_live` (asks
  `resumeOnline` first, since `gameDbGames` is withheld until the core knows no game is live)
- `crates/kchess-core/src/facade/engine.rs`: `Core::configured_engine` (asks `assistance_allowed`
  again after reading the settings, since a game can start while they are read),
  `EngineApi::start_analysis` (a Lichess engine is refused during a live game before Lichess is
  asked anything)
