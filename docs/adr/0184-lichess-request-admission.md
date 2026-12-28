# 0184. Lichess requests are admitted through shared lanes, separate 429 cooldowns and a deadline, and only reads are sent again

Status: Accepted. Recorded from code comments, 2026-12-10.

## Context
Lichess rate-limits with 429 and a `Retry-After` header, sometimes missing, unreadable or `0`.
Its limits on game actions (moves, resign, abort, draw, takeback, claim, berserk) are separate
from those on everything else, so a 429 answered to a game sync during a blitz game says nothing
about the player's next move. A mutation that failed without an answer may still have happened,
so sending it again could repeat it. Some requests never answer within a deadline by design: a
live stream (events, games, seeks, TV), a long feed, a game export, and an external engine's long
poll for work or its streamed analysis, which Lichess answers only once the request or the search
ends. A compressor between Lichess and KChess buffers a live stream's lines until it has a block.
The opening explorer and tablebase answer each lookup in a moment, and a lookup has a saved
answer to show when it is refused. Lichess takes players' logins in the query of
`/api/challenge/{id}/start-clocks`.

## Decision
- `Policy` runs one ordinary request at a time (`ORDINARY_AT_ONCE`) and one action the player waits
  on beside it (`ACTIONS_BESIDE`), as [0157](0157-lichess-asked-one-thing-at-a-time.md) decides;
  `pump` hands freed slots to the highest-priority waiter (`Lane::priority`), first come first
  served among equals. At most `MAX_WAITING` requests queue; more are refused.
- `Lane::Asked` is an ordinary request that goes before the reads still waiting, since the player
  waits on it and a page's reads can be many. It never goes beside a read, and shares the reads'
  429 cooldown, so a rate limit on a challenge or a chat line does not hold up moves. What goes in
  it keeps its order: a challenge sent and then withdrawn, two chat lines. Only these use it:
  - sending, accepting, declining or withdrawing a challenge, and posting a correspondence seek
    (`OnlineSession`);
  - a chat line in the player's own game (`OnlineSession::send_chat`), with the read of the
    players' chat before it, which tells afterwards whether a send without an answer arrived
    (`OnlineSession::times_said`);
  - joining a team (`join_team`).
- Every other request goes as `Lane::Background` unless it names a lane, whatever its HTTP method.
  Going by method was tried and turned down: some POSTs are questions (players' profiles, games by
  id), some come by the hundred (a study's chapters), some already show at once on the button (a
  follow, a bookmark), and each would need its own proof that its page can take its reads later.
- A 429 starts a cooldown of `Retry-After` clamped between `MIN_COOLDOWN` (1 s) and
  `MAX_COOLDOWN` (5 min), `DEFAULT_COOLDOWN` (60 s) when absent (`cooldown_for`). A 429 to a
  `Lane::Interactive` request sets `interactive_cooldown_until`, which every request waits out;
  any other sets `cooldown_until`, which only non-interactive requests wait out
  (`Policy::cooldown_left`). The cooldown is slept through before taking a slot (`Policy::admit`),
  so waiting requests never keep others from running, and a 429 that arrived while one waited for
  its slot starts another wait. Nothing replays a request after a 429.
- A request has `REQUEST_TIMEOUT` (30 s) to send its headers. `Lane::Export`, `Lane::List`,
  `Lane::Feed`, `Lane::Live` and `Lane::Provide` bodies are read without it (`Lane::streamed`);
  `Lane::Provide` headers have no deadline either. `Lane::Live` asks for `Accept-Encoding: identity`.
- Game exports (`Lane::Export`) also hold a bulk lane of their own, one at a time, from admission
  until their body is read, cancelled or fails (`BulkHold`); a failed answer frees it at once,
  and an export whose body goes silent ends after the stream's idle limit, passing the lane on.
- A small list a page shows (`Lane::List`: at most 100 records, such as a profile's recent games, a
  TV channel's games or a tournament's first results) takes the bulk lane when it is free and
  otherwise goes beside the export, holding the one ordinary place until its body is read
  ([0157](0157-lichess-asked-one-thing-at-a-time.md)). For `BROKEN_DOWNLOAD_STILL_COUNTED` (60 s)
  after a connection broke or went silent (`Policy::connection_broke`), it waits its turn in the
  bulk lane instead. A list that may be longer (a team's members, more than 100 results, a player's
  200 rated games) is an export.
- Only GET and HEAD are sent again (`Policy::answered`): after a connection that broke without
  an answer, after `RESENDS` (200 ms, then 1 s). Mutations and `Lane::Provide` are
  sent once. A failed request is logged without its query (`with_sources` over
  `without_query`), and a 429 is logged with only its path.
- Slots and queue places are owned values (`Slot`, `BulkWait`) whose `Drop` gives them back, so
  a caller cancelled or dropped mid-admission, even after its slot was granted, never keeps one.
- Cooldowns are timed by each policy's own Tokio clock (`monotonic_clock`), started when the
  policy is built: never the wall clock, which a computer set back once kept a lookup origin
  refused as long as it went back, and never a start shared by the process, which let the real
  time between two test runtimes into the second one's cooldowns.
- While a page waits for Lichess to answer again, a `HEAD` goes in `Lane::Background`, sent once and
  not metered ([0962](0962-the-page-in-view-loads-again-once-lichess-answers.md)).
- Lookup origins (`Policy::for_lookups`) run one at a time (`LOOKUPS_AT_ONCE`), are not metered,
  and fail at once during a cooldown with how long is left (`rate_limited`), so a saved
  answer is shown instead.
- The Lichess client and the external engine host each have their own `Policy`, so the engine's
  long-held requests never take Lichess's lanes.
- Lichess HTTP clients have no total response deadline; `http_client_builder` sets only the
  connect timeout. Ordinary answers read whole are bounded by the policy's timeout of silence and
  `BODY_CEILING` (5 min) overall, and by `MAX_BODY` (64 MiB) unless the request sets
  `Request::max_bytes` (`Request::body_text`); streamed lanes read through `read_body` without a
  deadline. NDJSON readers end after the client's `stream_idle` of silence (`stream::IDLE`), and
  chunk feeds only when they hold the export lane; otherwise a chunk feed waits until its body
  ends or is cancelled.
- Lichess's keep-alive blank lines are the only sign a quiet stream is alive; a request built
  with `Request::heartbeats` passes them to its reader as empty lines.
- The export lane is dropped once an NDJSON or chunk body is over, whatever its outcome
  (`Request::follow`, `Request::chunks`).

## Consequences
A new request names its `Lane`; a game action must use `Lane::Interactive` or a rate limit on
it would hold up syncs, and a sync must not use it or its 429 would hold up moves; nor must a
challenge, for the same reason. `Lane::Asked` is for one request the player pressed for and sees
answered; the reads it overtakes must be ones its page can take after it. They wait one answer
longer for each. After a 429 one read may go first, so such a request waits for one read at most.
Retrying a mutation would need a way to tell whether it happened. A new owned admission resource
must give itself back on drop. Cooldown tests pause and advance the Tokio clock.
The test that holds a lookup origin's cooldown to the Tokio clock also sets the lookups' wall
clock back an hour mid-cooldown and checks the cooldown neither lengthens nor ends, and that the
opening page's popularity is not asked during it either. Its 429 is answered in the test's
process by a `Transport` (`RateLimitedOnceInProcess`), never over a socket, so the paused Tokio
clock moves on only when the test advances it.

Running a broadcast (creating or changing a tournament or round, resetting a round, pushing
games) is never sent again on its own: a write Lichess may already have taken is the organiser's
to repeat.

## Where
- `crates/kchess-core-lichess/src/lichess/policy.rs`: `Policy`, `Lane`, `Lane::priority`, `Policy::admit`, `Policy::answered`, `Policy::cooldown_left`, `Policy::for_lookups`, `cooldown_for`, `monotonic_clock`, `pump`, `Slot`, `BulkWait`, `BulkHold`,
  `Policy::free_bulk`, `Policy::connection_broke`, `Hold::release`
- `crates/kchess-core-lichess/src/lichess/online/session/start.rs`: `post_form`, `challenge_post`
- `crates/kchess-core-lichess/src/lichess/online/session/play.rs`: `OnlineSession::send_chat`,
  `OnlineSession::times_said`
- `crates/kchess-core-lichess/src/lichess/teams.rs`: `join_team`
- `crates/kchess-core-lichess/tests/lichess/lichess_sends.rs`: what goes before the waiting reads
  and what does not
- `crates/kchess-core-lichess/src/lichess/services.rs`: `Services::new`, whose clients open a new connection after the computer moved ([0157](0157-lichess-asked-one-thing-at-a-time.md))
- `crates/kchess-core-lichess/src/lichess/client.rs`: `http_client_builder`, `Request::body_text`, `Request::heartbeats`, `Request::follow`, `Request::chunks`, `BODY_CEILING`, `MAX_BODY`
- `crates/kchess-core-lichess/src/lichess/bulk_pairing.rs`: `Lichess::start_game_clocks`
- `crates/kchess-core-lichess/src/lichess/watch/organise.rs`: `create`, `update`, `create_round`, `update_round`, `reset_round`, `push`
- `crates/kchess-core-lichess/tests/lichess/lichess_lookups.rs`: `a_lookup_429_pauses_its_origin_for_its_retry_after_on_the_tokio_clock`, `RateLimitedOnceInProcess`
- `crates/kchess-core-lichess/tests/lichess/lichess_small_lists.rs`: small lists, exports and
  broken connections against a stand-in that refuses a third download
- `crates/kchess-core-lichess/tests/lichess/lichess_policy.rs`:
  `ordinary_calls_accept_gzip_and_live_streams_ask_for_an_uncompressed_body`
