# 0455. Game review runs in its own engine: requested reviews at once, quick then deep; automatic ones only while the computer is otherwise idle

Status: Accepted. Recorded from code comments, 2026-12-11.

## Context
Stockfish scores every position of a game for a review, which takes the computer for a long
time. The analysis board and the computer opponent keep engines of their own, and a live game
must not be slowed or interrupted. Someone who opens a review wants labels within seconds, while
synced games are reviewed with nobody waiting. A Lichess game may already have been analysed on
Lichess, which costs the computer less to ask for than to compute, but the answer can be minutes
away: it waits behind running game exports and out a rate limit.

## Decision
- Reviews run in an engine process of their own (`Shared::engine`), freed after `IDLE` with
  nothing to review. Positions with five pieces or fewer are judged by the endgame tablebases in
  place of the engine (`tablebase_evals`).
- A review someone asks for runs at once, first a quick pass (`QUICK_DEPTH`, `QUICK_MS`) so labels
  show within seconds, then a deep one (`FULL_DEPTH`, `FULL_MS`), which is the review that is
  kept. Automatic reviews run the deep pass only. Progress is saved every `SAVE_EVERY` positions,
  so an interrupted review keeps what was done.
- During a pass the review is saved and sent to the windows only when a score changed since it was
  last sent (`unpublished` in `run_job`): opening a finished review again has nothing new at each
  position, and each send is the whole review. The flag starts set, since a review saved during a
  live game was sent to no window, and the save that ends a review is always sent, since it says
  whether the review is complete.
- Each request carries a sequence number (`Job::requested`, 0 for automatic reviews). A running
  review gives way only to a request made after it, so two requests never yield to each other in
  turn; the one that gave way carries on afterwards.
- Automatic reviews of synced games run one at a time, and only while nothing else needs the
  computer: `ReviewHost::busy` answers `Pause::Engine` while the analysis board or the computer
  opponent works and `Pause::Online` during a live game; automatic reviews also wait on battery
  unless `review_on_battery` allows it. A paused automatic review looks again every `RECHECK_MS`.
  A live game pauses requested reviews too. `ReviewAuto::Recent` takes games of the last
  `RECENT_MS`.
- No review waits for the network while the engine has something to do. A review someone asks for
  starts its local passes at once and asks Lichess for the game's analysis beside them (`run_job`):
  the lookup shares a queue with game exports, so waiting for it held a review back for as long as a
  download ran (50 seconds measured behind 1,500 games). Whichever is first counts. An analysis that
  arrives while the engine works is shown at once and stops the engine's search (`Job::answered`);
  a local review sent after it reaches no window, and the store ranks Lichess's above it. The
  analysis is saved while the local passes wind down, never with them left unpolled: a local save
  waiting its turn at the store would hold that turn forever. Once
  the engine has finished or failed, the job goes on waiting for the lookup, so Lichess's analysis
  still takes over, and a failure is said only when Lichess has none either. That wait shows no
  progress and ends as soon as another review is asked for, the review is cancelled or a live game
  starts (`unless_wanted_elsewhere`), which drops the lookup. A review the engine has scored
  (`Job::scored`) also gives way at once to an older request still waiting for the engine; one the
  engine failed goes on asking, since the engine would fail the older one too.
- Lichess is never asked twice at once about a game: a requested review of a game the automatic
  lookup is asking about waits for that lookup (`Lookup::asking_about`) beside its local passes and
  reads what it saved.
- Lichess is not asked about a requested game it cannot answer for: a Chess.com player's, or a
  variant's, whose analysis `review_from_lichess` does not take.
- An automatic review does ask Lichess first, a batch per account (`ReviewHost::fetch_lichess`),
  since nobody waits for it and an analysis made there saves the whole deep pass. The batch is a
  task of its own (`Lookup`, kept in `State::lookup`): a review asked for meanwhile runs at once,
  and the queue then goes on with the same lookup rather than asking again. `Shared::changed` wakes
  whatever waits for Lichess. The host marks the games asked about as checked
  (`GameToReview::checked`), and a failed lookup marks them checked too so they are reviewed locally
  rather than waited on.
- Games the engine
  cannot review are skipped for the rest of the session (`State::skipped`), or until someone asks
  for the game's review or the engine changes (`Reviews::retry_skipped_reviews`). A live game
  stops the engines too, but skipped games stay skipped after it.
- An engine that does not start says nothing about the game, so no game is skipped for it: the
  games it would review are left out for the rest of the pass (`State::not_starting`), and the next
  pass tries it once more.
- A job keeps the `position` suffix of each ply (`Job::prefixes`) worked out once, so the search
  loop does not join the moves again for every position; the suffix holds the whole history so
  the engine sees repetitions. `Job::variant` is set only for a variant Fairy-Stockfish reviews,
  and is none for standard chess and Chess960.
- A request admitted while its storage reads are still pending (`State::pending`) is held by a
  `PendingReview`, whose drop withdraws it, so a request abandoned mid-read leaves no admission
  behind. `stop_reviews` waits on `Shared::idle_tx`, true while no pump runs.
- `ReviewBridge` is the review queue's host. `ReviewBridge::accounts` answers your own accounts:
  the connected Lichess accounts, or the first one added when none is connected, and every
  Chess.com player added, since Chess.com players are added by name as your own.
- `ReviewBridge::busy` answers `Pause::Online` while a live online game, or its recovery, is in
  progress (`ReviewBridge::online`, read when the queue works), and `Pause::Engine` while the
  analysis board runs or for `COMPUTER_GAME_GOES_ON_MS` (a minute) after the computer opponent's
  move, since that game goes on.
- Lichess lookups reach the queue as a closure (`FetchLichess`): the core's Lichess client, which
  `kchess-core-engine` does not build.
- The game asked for most recently is the one being looked at, so `Reviews::request_review` puts
  it at the front of `State::asked`, ahead of earlier requests.
- A request for the line a running job already reviews is served by that job (made a requested
  review with the request's own number, and queued again by it: `State::ask_again`), unless the job
  was cancelled and is only winding down: such a job ends without queueing itself again, so the
  request is queued afresh. Letting the cancelled job serve it lost the request, and a command line
  waiting for the review waited forever. Leaving an automatic job its number 0 let every older
  request go ahead of the newest.
- The automatic queue reads the store's games to review (`reviews::games_to_review`) as the
  store's own `GameToReview`, built from the row.
- A Chess.com game (id starting `cc-`) has no Lichess analysis to look up, so
  `reviews::games_to_review` answers it as already checked and the queue reviews it locally.
- A review saved while a live game is in progress (`ReviewHost::busy` answering `Pause::Online`)
  is written to the store but sent to no window (`publish`): the pages read the review again once
  the game is over.
- A pass of the review pump that fails or panics still ends as a pass (`pump` catches
  `pump_loop`): `pumping` and `idle_tx` are reset, or no review runs again and quitting waits on
  `idle_tx` forever. It schedules a recheck after `RECHECK_MS`, since the timer that started it
  has fired and nothing else may.
- Every pass ends with `State::running` cleared: only a pass runs reviews, and a pass that failed
  mid-review once left its job named as running, so every later request for that game joined the
  dead job.
- A review asked for while a pass was deciding it had nothing to do found the pump still running
  and left the work to it, so a pass that ends idle (`pump_loop` answering true) starts another
  at once when reviews are asked for (`after_pass`). A pass that ends paused does not, or it
  would start again at once, forever: it waits for its recheck.
- The host hears the status (`send_status`) outside the state lock.
- Stopping reviews (`Reviews::stop_reviews`) and discarding an account's
  (`Reviews::discard_account_reviews`) move `State::review_epoch`, and stopping clears the host
  with it. `next_background_job` reads the epoch when it starts a round and checks it after every
  await, writing only through `write_review_if` and `mark_checked_if` guarded by it: an unchanged
  epoch is what says the pass is still wanted, so a pass begun before a stop writes nothing.
- A synced game whose review is already stored complete (a review opened from the analysis board)
  is not reviewed again: `next_background_job` links that review to the game (`game_id`) and moves
  on.
- A synced game is reviewed automatically only in a variant an engine can review
  (`synced_variant`): standard chess at any speed, Chess960 by Stockfish, and
  the variants with a `fairy_name` by Fairy-Stockfish; any other is left out of `reviewable_games`.
- A review's search threads follow its job, read before each position: one thread while the job
  runs in the background (`Job::background`), the engine budget (`Scheduler::search_threads`) once
  someone asks for it, so a job promoted mid-review speeds up from its next position. Unlike the
  computer's warm engine ([0249](0249-computer-search-warm-engine.md)), the review engine sets its
  options through `ensure_options`, which sends only those that changed, so a review pays no
  round-trip per position.
- The rules option is the one analysis uses (`job::rules_option`): `UCI_Chess960` for standard
  chess and Chess960, because a standard-mode engine never answers `go` after a king-takes-rook
  castling, and `UCI_Variant` for a game Fairy-Stockfish reviews.

## Consequences
A change to the scheduling must keep requested reviews ahead of automatic ones, keep automatic
reviews off a busy or battery-powered computer, and keep a newer request the only thing a
running review yields to. Lowering the quick pass's limits makes first labels sooner and rougher;
raising `FULL_DEPTH` changes which moves can be labelled brilliant (0143 asks for depth 18).

A requested review of a game Lichess has analysed spends the engine until the answer arrives, and
can show a few local labels first. A change must not put a wait for Lichess back in front of the
engine's work, nor in the queue where a requested review would stand behind it.

## Where
- `crates/kchess-core-engine/src/engine/review/mod.rs`: `ReviewHost`, `Job`, `State`, `Shared`,
  `PendingReview`, `QUICK_DEPTH`, `FULL_DEPTH`, `RECHECK_MS`, `RECENT_MS`
- `crates/kchess-core-engine/src/engine/review/run.rs`: `should_yield`, `run`, `run_job`,
  `publish`, `lichess_analysis`, `unless_wanted_elsewhere`
- `crates/kchess-core-engine/src/engine/review/background.rs`: `synced_variant`,
  `next_background_job`, `reviewable_games`, `Lookup`
- `crates/kchess-core-engine/tests/engine/engine_review_random.rs`: random orders of requests,
  cancels, deletions, live games, engine failures and Lichess's answers, on a clock the test moves
- `crates/kchess-core-engine/src/engine/review/pump.rs`: `pump`, `pump_loop`, `after_pass`,
  `send_status`
- `crates/kchess-core-engine/src/engine/bridge.rs`: `ReviewBridge`, `FetchLichess`,
  `COMPUTER_GAME_GOES_ON_MS`
- `crates/kchess-core-engine/src/engine/review/service.rs`: `Reviews::request_review`,
  `Reviews::stop_reviews`, `Reviews::discard_account_reviews`
- `crates/kchess-core-store/src/store/reviews.rs`: `GameToReview`, `games_to_review` (counts a
  `cc-` game as checked)
- `crates/kchess-core-engine/src/engine/review/search.rs`: `open_engine`, `search`, `search_once`
