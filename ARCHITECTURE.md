# KChess workspace

The workspace's one map; the other documents link here.

```text
apps/
  gpui/                  The app: the window and its shell, the command palette, updates and
                         the end-to-end tests; every page is a crate of its own
                         (`crates/kchess-page-*`)
    assets/              Boards, pieces, sounds and icons embedded in the app
    build/               App icons (written by `cargo xtask app-icon`)
    src/e2e/             End-to-end tests that drive the whole app headless
  cli/                   `kchess-cli`, the command line
crates/
  kchess-domain/         Chess, PGN, review, training and library document rules, and what
                         pasted text is
  kchess-readers/        Pure readers of what Lichess and Chess.com send (stream events, error
                         responses, archive games), for their service crates and `fuzz/`
  kchess-games/          Sessions as frontends drive them: computer, over-the-board, puzzle
                         and rush, practice drills, watched games, what analysis searches,
                         archive and Game history, and the round a broadcast opens at
  kchess-contracts/      `CoreApi`, its typed calls, its events and the serde types frontends decode
  kchess-core-base/      What the core's services stand on: its task scope, clock, network and
                         downloads, the host it answers to, the profile lock and its secrets, and
                         Lichess's external-engine protocol
  kchess-core-store/     The core's store (`kchess.db` and the profile's documents), the endgame
                         tablebases it reads and the network usage counters; it names no service
  kchess-core-lichess/   The core's Lichess client: accounts, play, streams, studies, tournaments
  kchess-core-chesscom/  The core's Chess.com client: a player's profile, archives and game sync
  kchess-core-voice/     The core's voice input: the speech model it keeps and the helper it runs
  kchess-core-gamedb/    The core's game databases: imports, downloads, their explorer, Your
                         endgames' scans
  kchess-core-engine/    The core's engines: UCI processes, the scheduler, analysis, reviews and
                         engine downloads, beside the Lichess client
  kchess-core/           The headless core: `Core` and its facade over the services above, the
                         puzzles and the AI coach
  kchess-client/         The core as a frontend holds it, without the core: the handle, the
                         service's protocol and socket, the profile's layout
  kchess-service/        One core per profile, served to every KChess window and the CLI, and the
                         core a frontend embeds (`embed`)
  kchess-voice/          The speech recognition helper (libvosk)
  kchess-delta/          What a release and an installed app agree on: versions, release notes,
                         asset and install names, the signed checksums and update patches
  kchess-upstream/       What KChess fetches from others: every third-party address the core reaches,
                         the Stockfish release it ships and the endgame tables it downloads, which
                         xtask checks against upstream
  kchess-updater/        How the installed app updates itself, without its window: the release
                         feed, the package downloaded and checked, a patch rebuilt, the install
  kchess-host/           What the core and frontends read alike of their process: the `KCHESS_*`
                         switches, the App Store sandbox, log redaction, links a browser may open,
                         and the core's configuration (`config`)
  kchess-ui/             The app's design system over GPUI Kit: theme, motion, the line chart
  kchess-ui-app/         The app's services: the core as the app holds it, Settings, view
                         preferences, the log, a page's loading, quitting, the setting notice
                         with Undo, the accounts' Lichess engines
  kchess-ui-audio/       Move and game sounds, and voice through the microphone (beside the
                         board: on kchess-ui and kchess-ui-app alone)
  kchess-ui-data/        The app's lists and databases: the game and puzzle databases, finding
                         players, rating history, Lichess activity, tournaments' rows (beside the
                         board, which it never names)
  kchess-ui-board/       The board and what every board page shares: game sessions, notation,
                         what pages know of the live game, the puzzle board, exporting games
  kchess-ui-nav/         Pages as the shell drives them: what a page declares, opening one from
                         another, the board pages' layout (beside the board, which it never names)
  kchess-ui-explorer/    The opening explorer and tablebases, shown by Analysis, Openings and the
                         Computer page
  kchess-ui-reader/      Positions read from a picture of a board and from a chess book's pages,
                         for the app and the Books page alone, so no other page waits for the
                         recogniser or PDF renderer
  kchess-page-home/      The Home page
  kchess-page-analysis/  The Analysis page: the analysis board, its engine, reviews, studies,
                         practice and the study bar
  kchess-page-books/     The Books page: a chess book's PDF read beside a board, its diagrams set up
  kchess-page-computer/  The Play with computer page: a game against Stockfish, people of a rating
                         or a downloaded player
  kchess-page-history/   The History page
  kchess-page-insights/  The Insights page: an account's or a downloaded player's games broken down
  kchess-page-database/  The Database page: a game database's games, searched and opened
  kchess-page-editor/    The Board editor page: any position set up, in any variant, to analyse or play
  kchess-page-friends/   The Following page: the Lichess players followed, their games and timeline
  kchess-page-local/     The Over the board page and its chess clock
  kchess-page-online/    The Play on Lichess page: seeks, challenges, games in progress and the live
                         game, whose state (`state`) the whole app reads
  kchess-page-openings/  The Openings page: named openings browsed and searched, one on a board
  kchess-page-players/   The Players page: a Lichess, Chess.com or FIDE player and the leaderboards
  kchess-page-practice/  The Practice page: drills, endgames, openings, your mistakes, Guess the move
  kchess-page-puzzles/   The Puzzles page: training, the daily puzzle, Puzzle Rush, stats, history
  kchess-page-settings/  The Settings page: every setting by category, storage and downloads, and
                         updates through the app's updater
  kchess-page-studies/   The Studies page
  kchess-page-teams/     The Teams page: Lichess teams found, joined, left and led
  kchess-page-tournaments/ The Tournaments page: Lichess arenas and Swiss events joined and organised
  kchess-page-watch/     The Watch page: Lichess TV, followed players' games, broadcasts
  kchess-background/     What keeps KChess running without its window: the menu bar or tray icon
                         and its menu, and opening at login
  kchess-recognise/      A picture of a chess diagram to its position, on this computer alone
  kchess-books/          A chess book's pages: a PDF opened and each page drawn, on this computer
  kchess-testkit/        The loopback HTTP/1.1 server the tests' and xtask's stand-ins answer through
  kchess-core-testkit/   What the core crates' tests share (loopback server, wire recordings, host,
                         store, Lichess fixtures, engine surroundings); only a dev-dependency
  kchess-standin/        The stand-in Lichess the app's end-to-end tests and `cargo xtask bench` sign in to
  kchess-hack/           The workspace hack (`cargo hakari`): one feature set for every dependency
tooling/xtask/           `cargo xtask`: checks, the pre-push hook, release versions, packaging
fuzz/                    cargo-fuzz targets over the rules and readers (its own workspace; `check`
                         builds it)
vendor/gpui-pre/         GPUI with a window zoom (`KCHESS-PATCH.md`)
```

One Cargo workspace, one `Cargo.lock`, one version (the release, in `[workspace.package]`).

## Crate names

`crates/` is flat, and each folder is its package's name, which is its Rust name with `_` for
`-` (no `[lib] name`). A crate's name says its layer:

| Layer | Name | Examples |
| --- | --- | --- |
| The headless core | `kchess-core`, `kchess-core-*` | `kchess-core-store`, `kchess-core-lichess` |
| What the core's tests share (only a dev-dependency, `Role::TestSupport`) | `kchess-core-testkit` | |
| What every page builds on (GPUI) | `kchess-ui`, `kchess-ui-*` | `kchess-ui-app`, `kchess-ui-board`, `kchess-ui-nav` |
| One page (GPUI) | `kchess-page-*` | `kchess-page-puzzles`, `kchess-page-database` |
| Anything else | `kchess-<what it is>` | `kchess-domain`, `kchess-contracts`, `kchess-service` |

So `kchess-page-puzzles` is the Puzzles page and `kchess-core/src/puzzles` the service under it;
`ls crates` lists each layer together. The layers depend downwards only: the rules and the
contracts, then the core, the service and its client, then the `kchess-ui*` crates, then the
pages, then the app (`apps/gpui`), and no page names another (`boundaries`). A new crate takes
its layer's prefix and its role in `tooling/xtask/src/members.rs` (`Role::Ui`, `Role::Page`, …);
`every_members_name_says_its_layer` fails on a name against its role, and
`each_crates_folder_is_its_name` on a folder holding another package. A crate that changes layer
is renamed with `git mv`.

Why prefixes in a flat folder: it is what ruff (`ruff_python_*`), uv (`uv-distribution-*`),
Bevy (`bevy_ui_*`), rust-analyzer (`hir-*`, `ide-*`) and cargo do, and what matklad's "Large Rust
Workspaces" recommends; a prefix keeps a layer together in `ls`, in one path glob
(`crates/kchess-page-*/**`) and in one `starts_with` check. Zed's suffix (`git` and `git_ui`)
marks a UI crate only where a base crate shares its name, so it cannot be checked; nested
folders (Deno's `ext/`, Servo's `components/shared/`) drifted from their package names there
(`ext/fetch` is `deno_fetch`). The programs installed apps update through keep their names
(`kchess-gpui`, `kchess-cli`, `kchess-service`, `kchess-voice`), as do the app's libraries
outside GPUI (`kchess-background`, `kchess-books`, `kchess-recognise`).

A frontend reaches the core only through `core_api!` (`crates/kchess-contracts/src/core_api.rs`);
xtask's `boundaries` tests (`tooling/xtask/src/boundaries.rs`) hold each side to what it owns:
no frontend names the core, the service outside where it starts it, `reqwest` or `rusqlite`; no
headless library reaches GPUI, a `kchess-ui*` or page crate, the app or the service, directly or
through another library (`boundaries/headless.rs`); and no shipped `[dependencies]` entry turns
on `test-support` or `real-core` (`boundaries/test_hooks.rs`).

State that every window shares is answered with its revision (`Revised<T>`) and followed with
`Follow` (`crates/kchess-contracts/src/subscription.rs`): a client reads the snapshot, holds the
revisions that arrive meanwhile and applies only newer ones. Each new read has a local
subscription token. Reconnecting invalidates outstanding replies even when a new core starts
numbering its snapshots from zero (ADRs 0917, 0920, 0922, 0936). Background work
is a numbered job with an owner (`kchess_core_base::jobs`, ADR 0923), admitted within a share of
its resource (`kchess_core_base::admission`, ADR 0924).
What each page reads, shares, drafts and recovers is recorded in `docs/page-ownership.md`.

The chess and document rules are one Rust implementation (`crates/kchess-domain`), a library of
typed functions the core, the games, the app and the CLI call directly. `tests/rules_corpus.rs`
pins their answers through its own name-to-function table (`tests/corpus/`). The pure readers
of what Lichess and Chess.com send, each called by one service crate, are `crates/kchess-readers`:
not rules, and not in their services' crates, so that `fuzz/` runs them and their recorded corpus
cases are checked (`kchess-readers/tests/rules_corpus.rs`) without the core's network stack. Both
tests read the corpus and digest answers through one reader, `kchess_testkit::rules_corpus`. What
a service shows or sends (the sign-in page) is that service's.

The app holds positions as FEN strings answered by the rules, keeps view preferences in the core
(`viewPreferences`) so a page opens as it was left, and owns only presentation: drawing, input,
sounds, notifications and the microphone.

Inside the core, what its services stand on is `crates/kchess-core-base`, and the services stand
in layers over it: the store, with the tablebases it reads and the usage counters
(`kchess-core-store`); Lichess, Chess.com, voice input, the game databases and the engines side
by side over the store (`kchess-core-lichess`, `kchess-core-chesscom`, `kchess-core-voice`,
`kchess-core-gamedb`, `kchess-core-engine`); and `kchess-core`, the facade and the smaller
services, over all of them. Each is a crate, so the compiler holds the layers (the store names
no service). `kchess-core` uses them under the paths they always had (`crate::store`,
`crate::lichess`, …) but exports none of them: its own tests, and anything else, name the
service's crate (`kchess_core_store::store`). What the engines need of Lichess the core
hands them: Lichess's engine host, which its registered engines are served and asked
through, as `kchess_core_base::external_engine::ExternalEngineHost`, and Lichess's own reviews of
a game as a closure (`engine::bridge::FetchLichess`); `boundaries`'
`the_engines_never_build_the_lichess_client` keeps them apart. Their test helpers
(`store::in_memory`, `usage::UsageLog`) are built always, as `test_host` is: behind a feature the
core's tests built the store and every crate above it a second time. A one-line edit, then
`cargo build -p kchess-service` and `cargo test -p kchess-core --no-run` (a Linux container with 4
cores, 2026-12-03, the mean of two runs):

| Edit | Service, one crate | Service, split | Core's tests, one crate | Core's tests, split |
| --- | --- | --- | --- | --- |
| `core.rs` | 6.4 s | 2.7 s | 6.6 s | 5.8 s |
| The game databases | 6.0 s | 3.0 s | 6.0 s | 7.3 s |
| Lichess | 6.3 s | 5.0 s | 6.6 s | 7.2 s |
| The store | — | 5.6 s | — | 6.6 s |

An edit above the store now rebuilds the service in half the time or less; the core's tests,
which name every service, cost about what they did. Split further only after measuring the same
edits again.
