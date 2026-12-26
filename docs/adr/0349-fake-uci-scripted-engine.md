# 0349. The engine tests run one scripted UCI engine whose modes reproduce what real engines and the tests rely on

Status: Accepted. Recorded from code comments, 2026-12-11.

## Context
The engine services, `kchess-core`, the command line and the GPUI app's end-to-end tests all need
an engine whose answers are known. One program serves them all: `kchess-core-engine` builds it as
`kchess-engine-fake-uci` and `kchess-core` as `kchess-fake-uci`. Its mode is its first argument
(`handshake` by default); its second, optional, is a command log. Several facts the tests depend
on cannot be read from the program:

- An app starts its engine with no arguments, so a copy of the program (`engine-search`, made by
  `kchess-core-testkit`'s `copy_of` and used by the GPUI app's end-to-end tests) takes its mode
  from its file name and logs beside itself (`engine-search.log`).
- A test that has read a reply must know the command behind it was received, so every line is
  appended to the log before any reply.
- `writeln!` on an unbuffered file writes a line and its newline separately; an engine closing as
  the next one started once logged `stop` and `uci` as `stopuci`.
- SIGTERM is ignored by running the program again through `sh` after `trap '' TERM`: an ignored
  signal stays ignored across `exec`, and the process keeps its PID and pipes, so only SIGKILL
  stops the `ignore-term` engine.
- `mute` closes its output at the first search and keeps running, answering nothing.
- `long-line` sends a line past the controller's line limit (`LINE_LIMIT`, a million bytes) before
  any reply, so the controller gives up before `uciok`.
- `review` scores 0 until six moves are played and +900 for White after, reported from the side to
  move as UCI scores are; a review of the Scholar's mate game therefore sees Black's `Nf6` as a
  blunder. `slow-review` waits 20 ms per search so reviews overlap.
- `stall` and `stall-late` hold only searches of depth 18 and up, so a quick pass finishes;
  `stall-late` answers `stop` only after 300 ms, as a busy engine does.
- `quick` caps `go movetime` at 20 ms for tests that need the computer's move, not its clock (a
  level's move takes a second or more). Every search ends with `bestmove`, the first move
  of its principal variation, as Stockfish's does.
- The scripted engine is a program of the testing package, so its path is known only as that
  package's tests are built (`env!("CARGO_BIN_EXE_<name>")`). The testkit's helpers therefore take
  the path (`fake_command`, `copy_of`, `context_of`), and the `fake_engine!` macro writes `FAKE_UCI`,
  `fake`, `fake_path`, `engine_copy` and `context` into the testing crate with its own path. The
  macro names its types through the testkit's hidden `expanded` module, so the testing crate needs
  no dependency of its own on `kchess-core-engine` or `tokio` for them.
- The two packages build it under different names (`kchess-engine-fake-uci`, `kchess-fake-uci`) so
  the two builds never write the same file in the target folder.
- `copy_of` copies the executable rather than writing a shell script that runs it, so the copy runs
  on Windows too.
- The built executable's path passes the engine checks, so a request can name it (`fake_path`) as
  its configured engine.

## Decision
`fake_uci.rs` is one program with these modes. The log is written with one `write_all` per line
before anything is answered; `ignore-term` and `mute` re-exec through `/bin/sh` on Unix.

## Consequences
A change to the program must keep the log-before-reply order, the single write per log line, the
mode-from-copy-name fallback, the review script's scores and the stall depth, or the tests built on
them pass or fail for the wrong reason. A change to the controller's line limit must move
`CONTROLLER_LINE_LIMIT` with it.

## Where
- `crates/kchess-core-engine/tests/support/fake_uci.rs`: `main`, `scripted`, `run_search`, `CONTROLLER_LINE_LIMIT`
- `crates/kchess-core-engine/src/engine/uci.rs`: `LINE_LIMIT`
- `crates/kchess-core-testkit/src/engines.rs`: `copy_of`
- `crates/kchess-core-testkit/src/engines.rs`: `fake_engine!`, `expanded`, `fake_command`, `context_of`
- `crates/kchess-core-engine/Cargo.toml`
- `crates/kchess-core/Cargo.toml`
- `crates/kchess-core/tests/core/facade_accounts.rs`:
  `a_chesscom_review_runs_and_stops_when_its_player_is_removed` (waits for the depth-18 full pass,
  since the `stall` engine lets the quick pass finish and holds only the full pass until `stop`)
