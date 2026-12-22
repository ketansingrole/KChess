# 0945. The app opens files, sockets and programs only in the files a rule lists

Status: Accepted, 2026-12-22.

## Context
AGENTS.md puts everything that touches the network, files, credentials or engines in the core. The
boundary rules held only names of crates (`kchess_core`, `kchess_service`, `reqwest`, `rusqlite`):
on 2026-12-22 a page calling `std::fs::read` and `std::net::TcpStream::connect` passed all 44 of
the boundary tests.

## Decision
`APP_RULES` refuses `std::fs`, `std::net` and `std::process::Command` in the app and its UI and
page crates, outside the files listed there. The app keeps what the core cannot do for it: the
file a person picked, its own log and crash marker, the look it starts with before the core
answers, the staged update, and the desktop's settings readers. `picture/tests/corpus.rs` is a test
module of its own name.

## Consequences
A new use fails with the file and line. Adding a file to a list is a decision a reviewer sees, and
a listed file that no longer needs its entry fails too.

## Where
- `tooling/xtask/src/boundaries.rs`: `APP_RULES`, `names`
