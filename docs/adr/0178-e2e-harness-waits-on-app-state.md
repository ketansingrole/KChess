# 0178. The app's end-to-end tests wait on what the window shows, in real time, for up to 30 s

Status: Accepted. Recorded from code comments, 2026-12-10.

## Context
The end-to-end tests drive the whole app (embedded core, models, workspace window) in a headless
GPUI window. The core answers on its own Tokio threads, in real time, while the app's own timers
(a save 400 ms after a change, animations) run on GPUI's test clock. A step therefore cannot be
taken after a fixed delay or a fixed number of frames:
- A loaded CI runner took over 10 s for an import (2026-10-15).
- A fixed number of looks saw a page still loading on a loaded machine and loaded on a quiet one,
  so a layout check saw a different page from run to run. A page may also keep a call open on
  purpose (a seek on a server that never answers), which waited out the whole timeout.
- Sleeping in real time through every look of every settle was 96% of the layout audit's time;
  sleeping only while the app waits on a core call took the audit from 17.7 s to 0.7 s.
- A control is disabled until the core answers what it needs (the engine switch, until the
  engine's status is known); clicked at once on a loaded machine the click did nothing
  (`the_engine_can_be_switched_off_and_on`, Stress 2026-11-11, and under 48 threads 2026-11-17).
  Kit controls report only being disabled, never being enabled.
- A dialog waiting on the core (naming a study) stays up until the core answers; a click on the
  sidebar under it landed on the dialog's overlay and the page never opened
  (`studies_are_found_by_name`, Linux CI, 2026-11-10).
- A page can open after Quick Pick has closed: the analysis board opens only once it has read
  the session it was left with, so a check right after the palette closed saw the page before
  (2026-11-11).
- A sign-in asked for while the accounts are busy (an earlier one still syncing) is dropped, as
  the disabled button would drop it: Windows CI timed out
  `switching_accounts_moves_the_event_stream` this way.
- A sign-in's "Lichess games synced" toast covers the window's top right; arriving after a test
  had cleared the toasts, it took the click on a team member's Remove button
  (`a_leader_removes_a_member_once_confirmed`, when slower recorded calls ended the sync late).
- What the stand-in Lichess holds must be set before the app first asks for it: set after
  signing in, it could miss the sign-in's own requests.
- `render_frame` redraws every view, which hides a view that caching leaves stale.

## Decision
Every step waits, polling every 5 ms in real time while advancing the test clock, until the
window shows what it needs, and fails after `TIMEOUT` (30 s) naming what never came and every
registered element. A passing step never waits the timeout out. `draw` draws as the screen does:
the platform's next-frame callbacks, then only the views that changed, cached ones reused, and
asks nothing outside the main thread. `settle` takes at least 20 looks, then waits until every
element's bounds hold still for 10; `settle_tick` sleeps only while the core bridge has a call
waiting. A click waits until its target is shown, has stopped moving and is not disabled
(`settled`). Opening a page from the sidebar first waits for any dialog to close; `wait_for_page`
waits on the shell's current page. A sign-in waits until the accounts are free, the stand-in
session is prepared before it, and `signed_in` returns only after the sign-in's sync has ended;
a test that watches that sync connects itself.

A test that signs in closes the sign-in's notifications explicitly (`clear_notifications`) before a
click near the window's corner, since waiting for them to go cannot be relied on.

## Consequences
A test that needs a state waits on it, not on time. Raising `TIMEOUT` only slows failures. A
helper that clicks must go through `settled` or an equivalent wait. Settling must not sleep in
real time when no call is waiting, or the audit's time returns.

A signed-in test that clicks near the window's corner calls `clear_notifications` first.

## Where
- `apps/gpui/src/e2e/mod.rs`: `TIMEOUT`
- `apps/gpui/src/e2e/mod.rs`: `draw`
- `apps/gpui/src/e2e/mod.rs`: `Harness::settle`
- `apps/gpui/src/e2e/mod.rs`: `Harness::settle_tick`
- `apps/gpui/src/e2e/mod.rs`: `Harness::settled`
- `apps/gpui/src/e2e/mod.rs`: `Harness::enabled`
- `apps/gpui/src/e2e/mod.rs`: `Harness::open`
- `apps/gpui/src/e2e/mod.rs`: `Harness::wait_for_page`
- `apps/gpui/src/e2e/mod.rs`: `Harness::connect`
- `apps/gpui/src/e2e/mod.rs`: `Harness::synced`
- `apps/gpui/src/e2e/social.rs`: `clear_notifications`
