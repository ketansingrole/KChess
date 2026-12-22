# 0177. The app's end-to-end tests start it over a fresh profile, against stand-ins, roomy and without motion

Status: Accepted. Recorded from code comments, 2026-12-10.

## Context
Each end-to-end test starts the app as `main` does, in one test process, and nothing it does may
leave the machine or depend on the machine running it:
- Dialog and popover entrances run on the real clock; once dependencies were optimized the tests
  outran the 250 ms slide and clicks landed on a dialog still sliding in.
- A download asks first when it would leave the disk almost full (`room`), and the disk is the
  one running the tests: one filled by a build made
  `the_broadcast_games_are_downloaded_and_listed` wait for that question until it timed out.
- On a runner without a route out, the app read the machine as offline
  (`e2e::shell::the_app_starts_on_home` found Connect Lichess disabled).
- Menu shortcuts act on the active window, and a launched app's window is in front.
- A restart opens the profile again in the same process, where the earlier core may still be
  letting it go (quit waits for it only so long); a relaunched app would be a new process.
- `#[gpui_kit::test]` drains the shared scheduler after the test, which runs the tasks of an app
  a test restarted, so that app must stay alive until the test's thread ends.
- Tests run side by side in one process, so a switch set for the process would be every test's
  ([0157](0157-tests-pass-their-switches-in.md)).

## Decision
`use_layout` gives each app its own `Layout` of switches: the scripted engine (`kchess-fake-uci` in
`search` mode, chosen by the copy's name `engine-search`, always answering `e2e4`) for both the
engine and the variant engine, never a Fairy-Stockfish this checkout built; `KCHESS_STORE_DEBUG`,
so credentials live in a key file in the profile rather than the OS store and the test Lichess
origin is honoured; a stand-in Lichess of the test's own (`fake_lichess`, which answers only a test that
signed in, kept over a restart) and the stand-in Chess.com (where only `e2e…` players exist); a voice model that cannot be
had, so voice fails at once; and no update feed, so Settings → Updates shows one state everywhere.
`Harness::boot` gives each test its own profile, lets the executor park while the core answers,
turns motion off, pins free space to `ROOMY` (1 TiB) unless a test pins less, retries opening the
profile while the earlier core still holds it (a restart only, up to `TIMEOUT`), and activates the
window. Dropping a harness quits the app (saves flushed, core closed)
before the profile is removed, and an app a harness made is kept in `KEPT_APPS` until the
thread ends.

## Consequences
A test that needs less room or motion sets it itself after start. A new online
service needs a stand-in and a switch in `layout` before a test can reach it. `KEPT_APPS` keeps every
restarted app alive for the rest of the test thread.

## Where
- `apps/gpui/src/e2e/mod.rs`: `use_layout`, `layout`
- `apps/gpui/src/e2e/mod.rs`: `engine`
- `apps/gpui/src/e2e/mod.rs`: `Harness::boot`
- `apps/gpui/src/e2e/mod.rs`: `ROOMY`
- `apps/gpui/src/e2e/mod.rs`: `KEPT_APPS`
- `apps/gpui/src/e2e/mod.rs`: `impl Drop for Harness`
