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
| Testability | 9 | Some UI crates are still thinly tested |
| Documentation | 9 | Shared decision numbers; two translations unreviewed |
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

These say how long the main thread works, not how long a real window takes to appear. The windowed
benchmark (`cargo xtask bench --budgets`) was not run for this score.

**Testability.** Coverage of lines, on macOS:

| | Lines | Floor |
| --- | --- | --- |
| Everything but the app, its UI crates and the tooling | 82.14% | 80% |
| The UI crates | 78.81% | 71% |

A purge on 9 December removed about 100,000 lines of tests. Those that checked what a player
sees were brought back and fitted to today's code; those of timers, appearance and wiring were
not. The UI crates' 719 tests run in 12 seconds. The UI floors stand about 7 points under the
macOS figures because CI measures on Linux: raise them from CI's own run (ADR 0095).

## What is left

- **Dependencies.** `vendor/` carries patched copies of seven crates, about 297,000 lines, most of
  it GPUI. Every upstream release has to be merged by hand. `deny.toml` also accepts seven
  "unmaintained" advisories that arrive through GPUI, the tray and the keyring. The score rises
  as patches are accepted upstream and the copies go.
- **Testability.** Lowest covered: `kchess-ui-reader` (29%), `kchess-ui-nav` (50%),
  `kchess-ui-audio` (53%), `kchess-page-local` (64%) and `kchess-page-teams` (66%).
- **Documentation.** 11 decision numbers are used twice; ADR 0401 leaves them, since renumbering
  would break mentions no tool can find. The updater's German and Arabic messages need a native
  reader.
