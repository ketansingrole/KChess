# 0136. Screenshot tests advance the app's own clock and wait on its state before each picture

Status: Accepted. Recorded from code comments, 2026-12-10.

## Context
The offscreen screenshot tests drive the whole app headless. Several pictures came out wrong when
they were taken on time rather than on the app's state:
- Over the board resumes its saved game when the page opens. A game set up before that was
  replaced by the resumed one, and the pictures showed an empty board.
- A replaced over-the-board game starts on the page's next turn: moves played in the same update
  were played on the game it replaced.
- The stand-in Lichess answers while the app runs, not while the test thread sleeps, so a single
  wait does not see a sync's results.
- A row revealed in Settings is lit for two seconds (`REVEAL_LIT`); a picture taken after that
  shows no light.
- Connecting the showcase account opens a login page; a second account's login is the one
  opened after those already listed.
- A page must look the same when only the shell redraws and the page's last frame is reused, as
  it is on screen.

## Decision
`settle` lets the core answer and animations end by advancing the app's clock by about a second
(60 steps of 16 ms) and drawing a frame; it is the only wait before a picture. Tests settle
repeatedly while the app works (the timeline's sync), wait until Over the board has resumed its
saved game before replacing it, settle once after replacing a game before playing moves on it,
and take the revealed row's picture after one settle, inside its light. Every wait on the app's
state is bounded and fails the run (`expect`, `assert!`) rather than taking a picture of a state
that never came, and a click on a control that is not drawn fails it too. `capture` draws each
page again after `redraw_only_the_shell` and fails when the reused frame differs.

## Consequences
A longer `settle` would take the Settings reveal's picture after its light has gone; keep it
under `REVEAL_LIT`. A page that changes when its state is restored or replaced needs a wait on
that state, not more settles. A failure names the state that never came instead of leaving a
wrong picture to be found by eye.

## Where
- `apps/gpui/src/e2e/screens.rs`: `settle`, `redraw_only_the_shell`, `capture`, `settings_reveal`, `the_timeline`, `low_clock`, `wait_until_the_saved_game_is_resumed`, `over_the_board`, `connect_showcase_with`
- `crates/kchess-page-settings/src/rows.rs`: `REVEAL_LIT`
