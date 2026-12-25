# 0155. An executable is written and a child process started under one lock

Status: Accepted, 2026-12-10.

## Context
The core writes programs it then runs: a downloaded Stockfish staged beside the working one and
probed, and the app copies the service into the runtime folder before starting it; the tests copy
their scripted engine. On Linux, a child forked by another thread while such a file is open for
writing holds that descriptor until it execs, and starting the program meanwhile fails with
`ETXTBSY` ("Text file busy"). `kchess_core_base::process::spawn` used to sleep on the thread and try
again for up to a second, which hid the race and blocked an async worker.

Child processes the core starts (the engine, its probe, the voice helper) are console programs. On
Windows one started by a process with no console of its own, such as the detached service, gets a
new console window.

## Decision
One process-wide `RwLock` (`kchess_host::executables`). Whoever writes a file that will be run holds
its write side from opening the file to closing it (`copy_executable`); every child the core or the
client starts is spawned under its read side (`spawn_child`), which `Command::spawn` holds only
until the child has exec'd. So no child is ever forked while a program is open for writing, and a
spawn waits only while one is being copied.

`spawn` in `crates/kchess-core-base/src/process.rs` sets `CREATE_NO_WINDOW` on Windows before
starting the child, so that window stays hidden.

## Consequences
A new place that writes a file to run it, or starts a child, goes through `kchess_host::executables`;
one that does not brings the race back. Spawns elsewhere in the app (a browser opened, the updater)
are outside the lock and could still hold a copy the client makes.

## Where
- `crates/kchess-host/src/executables.rs`: `copy_executable`, `spawn_child`, and the test that
  starts copies while others are written
- `crates/kchess-core-base/src/process.rs`: `spawn`
- `crates/kchess-core-engine/src/engine/managed.rs`: the staged Stockfish
- `crates/kchess-client/src/runtime.rs`: `install_into`
- `crates/kchess-client/src/client.rs`: `launch`
- `crates/kchess-core-testkit/src/engines.rs`: `copy_of`
