# 0157. Lichess is asked one thing at a time, and a dead HTTP/2 connection is found by a ping

Status: Accepted, 2026-12-10.

## Context
Lichess's API documentation (the "Rate limiting" section of the introduction, `lichess-org/api`
`doc/specs/lichess-api.yaml`) says: "Only make one request at a time." After a 429, "waiting one
minute before retrying will be sufficient" in most cases. Its explorer and tablebase
(`explorer.lichess.org`, `tablebase.lichess.org`) are part of the same API and state no rule of
their own.

KChess did not follow the first rule:

- two ordinary requests ran at once, and each gave its place up when its headers arrived, so more
  bodies could be downloading at the same time;
- a read Lichess had not answered after 5 s was sent again beside itself, up to three copies at
  once (added for bad networks the same day, PR #1011);
- each lookup origin took sixteen requests at once.

The second copy was also no fix on the real site. Lichess answers over HTTP/2, so every request
shares one connection, and the copy went down the same dead connection as the request it
replaced. A request that timed out left that connection in the pool, so after a silent drop
(hotel Wi-Fi roaming, a captive portal) every later request failed after 30 s. On Linux this lasted
until TCP gave up, and on macOS for minutes. The benchmark over HTTP/2
(`docs/benchmarks/2026-12-10-slow-networks.md`) left reads unanswered for over a minute.

An export can run for minutes, and a small list a page shows (a profile's recent games, a TV
channel's games) used to wait for all of it. Lichess's own limit on downloads (`api.download` in
lila's `Limiters.scala`, read in December 2026) lets 2 run at once for each address with no login,
3 for a player and 8 for a verified one, and answers 429 past that. It counts exports of games and
studies, the games asked by id, and the lists of bookmarks, broadcasts, arenas, results and team
members. It lowers its count when it sees a download end, which for a connection that died can be
long after KChess gave it up.

## Decision
- One ordinary request at a time on `lichess.org`, holding its place until its body has been read
  (`ORDINARY_AT_ONCE`). One action the player is waiting on may go beside it (`ACTIONS_BESIDE`):
  a game action (a move, resign, draw, takeback), so a slow read never costs a player their clock,
  or the login revoked on sign-out, which otherwise gave up behind a slow read and left the token
  valid. This is the one exception taken to the rule, on purpose. A challenge, a chat line and a
  request to join a team are not: they go before the reads waiting, never beside the one running
  (`Lane::Asked`, 0184).
- Live streams (the event, game and seek streams, TV) and an engine provider's long poll take no
  place: the Board API is built on a stream that stays open while moves are sent, and a stream
  waiting for Lichess's headers, or a long poll waiting for work, must not hold up every other
  request. They still wait out a 429's cooldown. An export takes a place until Lichess answers,
  then streams beside the rest; exports still run one at a time (the bulk lane).
- A small list (`Lane::List`) does not wait for a running export: it goes beside it as an ordinary
  request, holding the one ordinary place until its body is read. So at most two downloads are open
  at once, one export and one ordinary request, whatever the number of accounts, as was already so
  for a read such as a team's arenas. For a minute after a connection broke, when Lichess may still
  count the download it carried, a small list waits its turn among the exports.
- One lookup at a time on each of the explorer and the tablebase (`LOOKUPS_AT_ONCE`). The
  explorer panel already drops a lookup its position has moved on from.
- The explorer panel, when it follows the board, asks at once for a position shown after
  `FOLLOW_DELAY` (350 ms) without another change of position. A position shown sooner than that
  after the last one, and a changed filter, wait until nothing has changed for `FOLLOW_DELAY`.
  The quiet time counts from the last change of position, so neither a lookup nor a filter
  extends it, and a lookup made at once replaces a waiting one. The Player database always waits:
  Lichess indexes a player's games while the request's stream is open, and stops, or gives up
  the player's place in its queue, when the stream is abandoned, which the next move of a burst
  would do to a lookup made at once.
- A page that asks for many things (a player is about eleven reads) keeps the ones not sent yet
  itself (`PageReads`): it hands the core two at a time in the order they were asked for,
  the one on its way and the next, so Lichess is not left idle between them. Hidden, the page takes the next one back and hands over
  nothing, so the page opened next waits for at most the one on its way. What was read stays, and
  coming back goes on with the next read.
- No request is sent beside itself. A read whose connection broke before any answer is sent again
  after it failed, at most twice (`RESENDS`), within its deadline.
- Every client pings an HTTP/2 connection that has been silent for 10 s while a request is open,
  and drops it if the ping is not answered within 10 s (`kchess_host::http`). The request on it
  fails as never answered and is sent again on a new connection. Lichess's streams send a
  keep-alive every 7 s, so a healthy event stream is never pinged.
- The ping is the last resort for a computer that slept or changed network: for up to 20 s every
  request, a move among them, waited on a connection nothing would answer. `Connectivity::glance`
  asks the computer instead, before each request, whenever the way out is looked at, and every
  `GLANCE` (2 s) while a game's stream is open (`Connectivity::follow`); with no game open it
  sets no timer of its own. It counts a move of the computer, and requests after one go out on a
  new client (`Http::on_a_new_connection_after_a_move`). What is already open or in flight is
  never cut off: only the ping ends it, so no write is abandoned on a guess, and none is sent
  again. A move of the computer is any of:
  - the address it reaches the internet from changed, unless the old one is an IPv6 address of
    the same /64 that is still its own (privacy addresses rotate, and connections keep theirs);
  - it had no way out and has one again;
  - it slept for more than `NAP` (5 s) (`kchess_host::sleep`).
- Sleep is never read from the wall clock, which time sync, daylight saving and people set. What
  the systems' documentation says of the monotonic clocks, checked 2026-12-26:
  - Rust's `Instant` reads `CLOCK_MONOTONIC` on Linux, `CLOCK_UPTIME_RAW` on macOS and
    `QueryPerformanceCounter` on Windows, and promises neither the clock nor whether it counts
    sleep;
  - Linux's `CLOCK_MONOTONIC` stops during a suspend and `CLOCK_BOOTTIME` does not
    (`clock_gettime(2)`); macOS's `CLOCK_UPTIME_RAW` stops and `CLOCK_MONOTONIC` does not
    (`clock_gettime(3)`). `slept` is how far the second has run ahead of `Instant`. Were
    `Instant` ever to count sleep there, it would read zero and the ping would remain;
  - Windows' `QueryPerformanceCounter` counts sleep, hibernation and connected standby ("Acquiring
    high-resolution time stamps"), so there a glance that comes more than `NAP` after it was due
    is a sleep. A program held up that long looks the same, which costs one new connection.
- The 429 handling stays: a minute when Lichess names no wait, its `Retry-After` otherwise.

## Consequences
Waiting on every move held back even an answer already saved. Asking at once costs one more
lookup in a quick burst of moves (its first position as well as its last), and one more again when
a held key starts repeating later than `FOLLOW_DELAY`. The move table now goes ahead of the
opening's popularity, so a chart that is not saved arrives about one lookup later.

A player left half read is not finished in the background: coming back later, the rest arrives
then.

On a slow link, a large read (an opening tree, a long game list) now holds up the next one until
its body is in, and so does a small list read beside an export: 100 bookmarks take Lichess about
3 s to send. A dead HTTP/2 connection is found after at most 20 s, and usually after 10 s.

A timeout inside HTTP/2 (its ping going unanswered) counts as a connection that died, so the read
on it is sent again (`NetError::never_answered`); a timeout of the request's own still is not.

A VPN going up or down, or a second network card taking over, counts as a move even where the old
connection would have lived on, since the computer cannot tell; the cost is a new connection. A
request already in flight when the computer moved still waits for the ping, up to 20 s, and so
does an incoming challenge when no game is open and nothing else is asked of Lichess.

Over HTTP/1.1, which Lichess only speaks behind a proxy that downgrades the connection, nothing
pings: a read on a dead connection waits out its 30 s deadline, where the copy beside it used to
answer after 5 s. Abandoning a read after a few seconds and sending it again would keep to one at
a time, but would send Lichess every slow read twice; that was not taken.

## Where
- `crates/kchess-core-lichess/src/lichess/policy.rs`: `ORDINARY_AT_ONCE`, `ACTIONS_BESIDE`,
  `LOOKUPS_AT_ONCE`, `BROKEN_DOWNLOAD_STILL_COUNTED`, `Lane::List`, `Hold`, `answered`
- `crates/kchess-ui-explorer/src/lib.rs`: `FOLLOW_DELAY`, `PositionExplorer::show`,
  `PositionExplorer::follow_lookup`
- `crates/kchess-ui-app/src/loading.rs`: `PageReads`, `PageCore::lookup`, which the Players page's
  Lichess reads go through
- `crates/kchess-host/src/http.rs`: `SILENT_CONNECTION_PINGED_AFTER`,
  `UNANSWERED_PING_DROPS_CONNECTION_AFTER`
- `crates/kchess-core-base/src/connectivity.rs`: `Connectivity::glance`, `Connectivity::follow`,
  `Surroundings`, `Seen::moved`, `Moves`
- `crates/kchess-core-base/src/net.rs`: `Http::on_a_new_connection_after_a_move`
- `crates/kchess-host/src/sleep.rs`: `slept`, `INSTANTS_COUNT_SLEEP`
- `crates/kchess-core-lichess/tests/lichess/lichess_bad_networks.rs`: the HTTP/2 scenarios
- `crates/kchess-core-lichess/src/lichess/social.rs`: `Lichess::timeline`, which reads each
  followed player's activity one after another
- `crates/kchess-core-lichess/src/lichess/tournaments/list.rs`: `team_events`, `TIMELINE_TEAMS`,
  which read each team's Swiss events and arenas one after another, for at most `TIMELINE_TEAMS`
  teams
- `crates/kchess-core/examples/http_compression.rs`: `live`, `LICHESS_PAUSE_BETWEEN_REQUESTS`,
  which waits 1.5 s after each request the benchmark makes to lichess.org
- `crates/kchess-core/tests/core/facade_online_play.rs`: `a_live_games_calls_reach_lichess_until_it_is_left`,
  whose fixture keeps the event and game streams open and quiet (`Reply::Stream`), as Lichess
  does, since a request left waiting for its answer would hold up the account's next one
