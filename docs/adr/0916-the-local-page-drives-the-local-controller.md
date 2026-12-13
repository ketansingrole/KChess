# 0916. The local page drives the local controller; the old path stays one switch away

Status: Accepted. 2026-12-13.

## Context
ADR 0913 added `LocalController`, and ADRs 0914 and 0915 gave it an owner and a simulator, but
no window used it. The plan's vertical slice asks for one real page driven by a controller,
with the old adapter still selectable between sessions while the new path proves itself.

## Decision
- The Over the board page plays through `driver::Driver`. By default it drives a
  `LocalController`: each move carries the revision the page last drew, and the page performs
  the effects the controller issues (sounds, session save, history reset and save) in order.
- Setting `KCHESS_LOCAL_LEGACY` when KChess starts selects the legacy path for that session:
  the page plays on `LocalGame` directly and saves after every action, as before.
- A resumed or replaced game keeps the path chosen and, on the controller path, gets a new
  session id.
- A test plays the same game through both paths and requires the same position, clock, result,
  saves and move sounds.

## Consequences
On the controller path a move from a board that has since changed is refused and logged, and
an action that changes nothing saves nothing. The legacy path and the switch are removed once
the controller path has shipped through a release without a regression.

## Where
- `crates/kchess-page-local/src/driver.rs`
- `crates/kchess-page-local/src/lib.rs`
