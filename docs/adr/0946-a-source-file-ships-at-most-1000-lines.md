# 0946. A source file ships at most 1,000 lines

Status: Accepted, 2026-12-22.

## Context
The scorecard said no module held over 1,250 lines, and nothing checked it. On 2026-12-22 Settings'
`lib.rs` held 1,308, and 22 files of the crates and the app shipped over 1,000. They were page
files that held a page's state, its requests and its drawing together.

## Decision
The boundaries test refuses a file of `crates/` or `apps/` with over 1,000 lines outside its tests.
The files over it were split by job, as child modules, so a page's parts still reach its private
fields without a wider interface. `said/words.rs` is exempt: it is one table of messages, and a cut
through it would name nothing. `core_api.rs` stays whole for the same reason: it is one declaration
under the limit, in a trait per area.

## Consequences
A file that grows past the limit fails with its line count. The answer is a module for one of its
jobs, not a place on the list.

## Where
- `tooling/xtask/src/boundaries.rs`: `SHIPPED_LINES`, `LONGER`, `too_long`
