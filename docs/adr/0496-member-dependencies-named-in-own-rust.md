# 0496. A member lists only the dependencies its own Rust names, names workspace crates through the workspace, and shares code only through crates

Status: Accepted. Recorded from code comments, 2026-12-11.

## Context
A dependency left in a manifest after the code using it moved still compiled and linked into every
build: the app kept `resvg`, `image` and `getrandom` after the code drawing a game's picture and
drawing a Chess960 start had moved to `kchess-ui-board` and `kchess-games`, and the command line
kept `kchess-core`. `cargo machete` finds the same from the same reading: a crate is used when its
name is a path's first segment (`serde::`, `use serde`) somewhere in the member's sources.

The core crates' tests once shared some ten helpers by including files from another crate's folder
with `#[path]` (the core's test support, then the engines', then the Lichess service's `waits.rs`).
Each crate's dependencies were then named only in another crate's Rust, so each needed an exception
(`kchess-testkit` for the loopback fixture, `kchess-host` for the wire recordings' check), until the
helpers moved into `kchess-core-testkit`. xtask likewise compiled the core's third-party addresses
and Stockfish pin by `#[path]` until they moved into `kchess-upstream`.

A member's `cfg(any(test, feature = "test-support"))` code builds both under its own tests and under
its `test-support` feature, and calls into what its dependencies build only under their own
`test-support`. `kchess-ui-board`'s puzzle board heard a phrase through `kchess-ui-audio`'s
test support, which `kchess-ui-board`'s tests never turned on. A workspace run unifies the features,
so only `cargo test -p kchess-ui-board` failed to compile.

## Decision
`tooling/xtask/src/dependencies.rs` holds four checks:
- Every dependency a member lists is named as a path's first segment in that member's Rust. A
  dependency it needs without naming it (a package whose library has another name, as the app's
  `gpui-pre-*` packages were named `gpui_apple`, `gpui_wgpu` and `gpui_windows` until GPUI Kit 1.0
  moved to `gpui_platform_*` and `gpui_renderer_*`, named as their packages) is listed in `KEPT`
  with why.
- A member names another workspace crate as `<crate>.workspace = true`, never by `path`, so a moved
  crate changes one line of the root manifest.
- No member includes a file from another member's folder by `#[path]` (resolved lexically: `..`
  steps out of the including file's folder). Helpers tests share go in a test-support crate; data
  the tooling checks goes in a crate both depend on.
- Whatever a member's `test-support` feature turns on in its dependencies, its own tests turn on
  too, through its `[dev-dependencies]`, following each dependency's own features through.

## Consequences
Moving code moves its dependencies with it, or the check fails. `KEPT` stays short: a shared helper
is a crate, not an exception. A new `test-support` feature that reaches into a dependency's test
support needs the same feature in the member's dev-dependencies.

## Where
- `tooling/xtask/src/dependencies.rs`: `KEPT`, `names_as_first_segment`, `every_dependency_is_named_in_its_members_rust`, `by_path`, `members_name_workspace_crates_through_the_workspace`, `outside_paths`, `no_member_includes_another_members_files`, `features_turned_on`, `a_members_tests_turn_on_what_its_test_support_does`
- `crates/kchess-core-testkit`
- `crates/kchess-upstream`
- `crates/kchess-page-watch/src/lib.rs`: `use kchess_hack as _`
