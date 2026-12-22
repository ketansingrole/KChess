# Architecture scorecard

Where the workspace stands, scored 0–10. Scored on 2026-12-22 from the code and from
measurements made that day on macOS, not from earlier versions of this page: those gave 9.5 in
every row, some of it on figures that had stopped being true.

- **9.5**: a check holds the rule on every pull request, and no gap a player could meet is known.
- **9**: sound, with a known gap named below.
- **Under 9**: something named below holds it back, and it takes real work to change.

| Area | Score | What holds it there |
| --- | --- | --- |
| Layering and dependency direction | 9.5 | Held by the compiler and by checks |
| Modularity and cohesion | 9.5 | Held by a file limit and a function limit |
| Interfaces and wire contracts | 9.5 | One typed declaration per call |
| State ownership | 9.5 | Shared stores, answers guarded by turn |
| Concurrency and async | 9.5 | Guards held by a lint; queues fed from outside are bounded |
| Error handling | 9.5 | Every failure is translatable, with its cause kept for the log |
| Security | 9.5 | Updates refuse to run unsigned; the UI opens files and programs only where listed |
| Performance | 9.5 | CI budgets, measured far inside them |
| Build, tooling and CI | 9.5 | A failing check names its rule and the fix |
| Testability | 9.5 | Both halves over 80% of lines, with a floor for every UI crate |
| Documentation | 9.5 | Checks hold the paths, the map of crates and every ambiguous mention |
| Dependencies | 7 | Seven patched copies of GPUI crates to carry |

## Evidence

**Layering.** 54 crates: domain and contracts, then the core's services, the client and service,
the `kchess-ui*` crates, the `kchess-page-*` crates and the app. No page crate names another.
`tooling/xtask/src/boundaries.rs` refuses calls that cross a layer, and UI code that opens files,
sockets or programs anywhere but the places it lists (ADR 0945).

**Modularity.** A file under `crates/` or `apps/` ships at most 1,000 lines, not counting its
tests (ADR 0946); one file is exempt, a table of messages. Functions stay under 100 lines
(clippy's `too_many_lines`). The tooling is outside the file limit: `tooling/xtask/src/check.rs`
is 1,075 lines before its tests.

**Interfaces.** `core_api!` declares every core call once, typed, in one file of 968 lines and 17
traits. Values are parsed on arrival, so an id or a name that exists is a valid one.

**State and concurrency.** Of 244 tasks spawned in UI and page crates, five detached reads wrote
back with no named guard. One was a real hole, the Watch page's engine readiness; it is fixed, and
the lint that missed it now catches that shape. The one queue that took open-ended input from
outside, a slow Lichess engine upload, is bounded.

**Errors.** `CoreError` carries a translatable message, a detail for the log and its cause. The
app puts it into the player's language in one place (`crates/kchess-ui-app/src/core.rs`).

**Security.** The updater refuses a build with no release key. A tampered engine download is
refused and the old engine kept, held by a test. `cargo deny` runs on every pull request.

**Performance.** CI fails over these budgets (ADR 0943). Measured with no real window on macOS, in
a debug build:

| | Measured | Budget |
| --- | --- | --- |
| Launch to a window | 5 ms | 100 ms |
| Main thread at launch | 20 ms | 2,000 ms |
| A move, median | 1.3 ms | 50 ms |
| A move, slowest | 1.7 ms | 200 ms |
| A page switch, median | 2.7 ms | 150 ms |

In real windows, a release build on the same Mac, plugged in: 12 scenarios of 10 seconds, 3 runs each,
none covered (`cargo xtask bench --budgets`). Medians, for the scenario that measures each:

| | Measured | Budget |
| --- | --- | --- |
| Launch to a drawn window (`local-move`) | 163 ms | 500 ms |
| Launch to ready (`local-move`) | 197 ms | 2,000 ms |
| A move to its frame, 95th percentile (`local-move`) | 15 ms | 50 ms |
| A page opened, 95th percentile (`pages-tour`) | 15 ms | 100 ms |

The slowest launch, the first of the run, drew its window in 364 ms. The command still ends in an
error on macOS: `window-resize` shrinks the window from code, which skips the smallest size macOS
holds when a person drags the edge. That check is for Linux, where CI runs it.

**Testability.** Coverage of lines, on macOS:

| | Lines | Floor |
| --- | --- | --- |
| Everything but the app, its UI crates and the tooling | 82.17% | 80% |
| The UI crates | 85.80% | 78% |

A purge on 9 December removed about 100,000 lines of tests. Those that checked what a player
sees were brought back and fitted to today's code, and new ones cover what never had any: the
endgame hub, running an event, sending a broadcast, the databases' downloads. The UI crates' 1,020
tests run in 14 seconds. The UI floors stand about 7 points under the macOS figures because CI
measures on Linux: raise them from CI's own run (ADR 0095).

Three crates read lower than they are. `kchess-ui-nav` (68%) holds a table of pages the compiler
evaluates, which no test can run; `kchess-ui-reader` (59%) counts its hand-run measurements;
`kchess-ui-audio` (70%) opens microphones and speakers, which a test machine may not have.

**Documentation.** Tests check that the paths the documents name exist, that the architecture map
lists every crate, and that a mention of a decision number several records share links the one it
means (ADR 0947).

## What is left

- **Dependencies.** `vendor/` carries patched copies of seven crates, about 297,000 lines, most of
  it GPUI. Every upstream release has to be merged by hand. `deny.toml` also accepts seven
  "unmaintained" advisories that arrive through GPUI, the tray and the keyring. The score rises
  as patches are accepted upstream and the copies go.
- **Translations.** Not scored here, but owed to players: the German and Arabic catalogs were
  drafted by machine and need a native reader, and a few words are still English in every language
  ("once" and "their" or "your" in Insights, "loses" in an endgame drill's idea).
