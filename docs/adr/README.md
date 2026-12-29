# Architecture decision records

Why the code is the way it is, where the code alone cannot say. Rust code carries no comments
([0001](0001-code-carries-no-comments.md)): a decision a reader could not recover from the code is
recorded here, naming the files it governs. The documents test checks that every path an ADR
names exists, so move or supersede a record when its code moves.

To add one, copy the template in `.claude/skills/delete-comment/SKILL.md`, number it after the last,
and list it below. To change a decision, write a new record that supersedes the old one and mark
the old one's status `Superseded by NNNN`.

| ADR | Decision |
|---|---|
| [0001](0001-code-carries-no-comments.md) | Rust code carries no comments; decisions live in ADRs |
| [0002](0002-kchess-background-app-side-crate.md) | The tray icon and the login entry live in an app-side crate without GPUI |
| [0003](0003-kchess-background-login-entry.md) | The login entry is a file in the folder each system reads at login |
| [0004](0004-kchess-background-tray-linux.md) | The Linux tray is a StatusNotifierItem over D-Bus, without its bus name in a sandbox |
| [0005](0005-kchess-background-tray-macos.md) | The macOS menu bar item shows an 18-point template image and its own enabled states |
| [0006](0006-kchess-background-tray-menu-and-events.md) | The tray menu is data rebuilt whole, and its events arrive on any thread |
| [0007](0007-kchess-background-tray-windows.md) | The Windows tray icon lives on a hidden top-level window and is added again when Explorer restarts |
| [0008](0008-kchess-books-hayro-guarded.md) | Books are read and drawn with hayro, and a panic in it is a refusal, not a crash |
| [0009](0009-kchess-books-page-size.md) | Book pages are drawn on opaque white, at most 2,400 pixels wide and 6,000 tall |
| [0010](0010-kchess-core-chesscom-archive-months.md) | A Chess.com sync reads months newest first, and a month or index without its list is an error |
| [0011](0011-kchess-core-chesscom-removal-wins.md) | Removing a Chess.com player wins over an add or sync in flight |
| [0012](0012-kchess-core-chesscom-requests.md) | Chess.com requests are sent one at a time, retried after a rate limit, and conditional |
| [0013](0013-kchess-core-chesscom-spelling.md) | A Chess.com player's name is spelled as their profile URL spells it |
| [0014](0014-kchess-core-chesscom-test-binary.md) | The Chess.com client's integration tests are one test binary in its own crate |
| [0015](0015-kchess-games-clock-id.md) | A Game history id falls back to the clock when the system has no randomness |
| [0016](0016-kchess-hack-one-feature-set.md) | Every workspace package depends on kchess-hack so dependencies build with one feature set |
| [0017](0017-kchess-host-app-store.md) | The Mac App Store build is recognised by its sandbox, and its updater and Stockfish download stay off |
| [0018](0018-kchess-host-core-config.md) | The core's configuration lives in kchess-host, with host-agnostic field names |
| [0019](0019-kchess-host-dev-overrides.md) | A packaged build ignores development overrides and test switches |
| [0020](0020-kchess-host-env-overrides.md) | Tests set KCHESS_* switches as in-memory overrides, never in the process environment |
| [0021](0021-kchess-host-kchess-cores.md) | Work sized by core count reads KCHESS_CORES, which CI-like runs set to 2 |
| [0022](0022-kchess-host-opens-in-browser.md) | Frontends open only https pages, or plain http on 127.0.0.1 |
| [0023](0023-kchess-host-poisoned-lock.md) | A poisoned mutex is used, not propagated |
| [0024](0024-kchess-host-redact.md) | Every log a user may hand over passes through redact, which keeps usernames |
| [0025](0025-kchess-host-rustls-ring.md) | Every HTTP client is built through kchess-host, with ring as the rustls provider |
| [0026](0026-kchess-host-wall-clock.md) | Saved and shown times read the wall clock in kchess-host; deadlines use a monotonic clock |
| [0027](0027-kchess-host-write-private.md) | Private files are written to a temporary file beside them and renamed over |
| [0028](0028-kchess-page-editor-board-draws-unfinished-position.md) | The editor's board draws the pieces as they stand, not a legal position |
| [0029](0029-kchess-page-editor-castling-unticked.md) | A castling right whose king or rook leaves the standard start is unticked |
| [0030](0030-kchess-page-editor-chosen-cell-border.md) | Every spare cell has the border, clear but on the chosen one |
| [0031](0031-kchess-page-editor-fields-refreshed-after-update.md) | The editor refills its FEN box and selects once the update under way ends |
| [0032](0032-kchess-page-editor-pages-open-through-links.md) | A page opens another page through the shell's links, never naming it |
| [0033](0033-kchess-page-editor-picture-turn-around.md) | A position read from a picture can be turned around until another is set up |
| [0034](0034-kchess-page-editor-preset-unchosen.md) | Set the board shows no choice once a preset is set up |
| [0035](0035-kchess-page-editor-spare-light-square.md) | Spare pieces sit on a fixed light square |
| [0036](0036-kchess-page-editor-spare-pieces-keyboard.md) | A spare piece is chosen on mouse down and on click |
| [0037](0037-kchess-page-editor-undo-fen-box-first.md) | The editor's Undo and Redo are page actions the FEN box takes first |
| [0038](0038-kchess-page-editor-voice-bar-row-start.md) | The editor's voice bar sits at the start of its row |
| [0039](0039-kchess-page-friends-latest-answer-only.md) | Following shows only the latest presence poll's and record read's answers |
| [0040](0040-kchess-page-friends-latest-profile-read.md) | A later profile read replaces the one under way |
| [0041](0041-kchess-page-friends-order-kept.md) | Following keeps its list's order while you use it |
| [0042](0042-kchess-page-friends-presence-poll.md) | Following polls presence every 20 seconds while it is shown |
| [0043](0043-kchess-page-friends-profiles-reread.md) | Following reads every profile afresh every five minutes, to tell whose games are new |
| [0044](0044-kchess-page-friends-search-lists-recent.md) | Following's search lists recent players, not the ones followed |
| [0045](0045-kchess-page-friends-text-button-target.md) | A text button is at least a 24 px target |
| [0046](0046-kchess-page-insights-choice-only-on-player-change.md) | Insights refills its account choice only when the accounts or downloaded players change |
| [0047](0047-kchess-page-insights-content-in-card.md) | Insights draws its headline figures and breakdowns in cards, as every page's content is |
| [0048](0048-kchess-page-insights-filters-above-headline.md) | Insights' filters keep their own line above the headline, shown only once there are games |
| [0049](0049-kchess-page-insights-four-hour-blocks.md) | Insights breaks results down by time of day in four-hour blocks, not by hour |
| [0050](0050-kchess-page-insights-player-prefix.md) | Insights names a downloaded player in the account choice by "db:" and their database's id |
| [0051](0051-kchess-page-openings-explorer-first.md) | An opening's explorer comes before its description and popularity |
| [0052](0052-kchess-page-teams-loading-one-line.md) | The account's teams load as one line, the height of their empty state |
| [0053](0053-kchess-page-teams-team-view-loadings.md) | A team's loads outlive the team open, and its writes report a reconnect through the team's load |
| [0054](0054-kchess-readers-chesscom-bounded-dates.md) | A Chess.com archive game's date is bounded, so one bad header cannot fail a month's sync |
| [0055](0055-kchess-readers-chesscom-lichess-rows.md) | Chess.com games are kept as the rows Lichess games become, in Lichess's words |
| [0056](0056-kchess-readers-chesscom-speed.md) | A Chess.com game's speed comes from its time control, with Chess.com's class for daily games and unreadable controls |
| [0057](0057-kchess-readers-lichess-ai-opponent.md) | A Lichess game event's opponent id may be null |
| [0058](0058-kchess-readers-lichess-html-errors.md) | An HTML page from Lichess never becomes an error's detail |
| [0059](0059-kchess-readers-pure-crate.md) | The readers of what Lichess and Chess.com send are a pure crate of their own |
| [0060](0060-kchess-testkit-failures-are-answers.md) | Library and program code answers a failure instead of panicking |
| [0061](0061-kchess-testkit-loopback-client-hangs-up-first.md) | A loopback stand-in waits for its client to hang up before closing |
| [0062](0062-kchess-testkit-memory-smallest-batch-growth.md) | A memory benchmark judges bytes kept per cycle by the smallest batch's growth |
| [0063](0063-kchess-testkit-ndjson-stream-notices-hang-up.md) | A stand-in's NDJSON stream checks for a hung-up client before each line |
| [0064](0064-kchess-testkit-seeded-random-tests.md) | Random tests run fixed seeds with a SplitMix64 generator, replayable by SEED |
| [0065](0065-kchess-testkit-workspace-binaries-built-once-per-run.md) | Tests build a workspace binary once per test run, under a lock in Cargo's profile folder |
| [0066](0066-kchess-ui-reader-book-page-resolutions.md) | A book page is drawn at 2.5 pixels per point to show and 4 to read a diagram, read with 12% of its size around it |
| [0067](0067-kchess-ui-reader-corpus-image-crate-optimized.md) | The picture corpus scales and encodes JPEG through the image crate's own compiled code |
| [0068](0068-kchess-ui-reader-drawn-image-texture-release.md) | Whoever drops a drawn book page or cover releases its texture |
| [0069](0069-kchess-ui-reader-off-main-thread.md) | Reading a picture and drawing or reading a book's page run off the main thread |
| [0070](0070-kchess-ui-reader-picture-reading-measured.md) | Picture reading is held to 99% of each set's squares and 95% of positions, measured on the app's own pictures |
| [0071](0071-kchess-ui-reader-reader-crate-beside-board.md) | Reading positions from pictures and books lives in its own crate beside the board crate |
| [0072](0072-kchess-voice-helper-process.md) | Vosk runs in its own helper process, loading libvosk at run time |
| [0073](0073-kchess-voice-library-outlives-functions.md) | libvosk stays loaded for as long as the functions taken from it |
| [0074](0074-kchess-voice-pipe-protocol.md) | The voice helper answers framed requests on stdin with one JSON line each on stdout |
| [0075](0075-kchess-ui-spacing-scale.md) | Space takes a step of one spacing scale |
| [0076](0076-a11y-spoken-text-contrast-floors.md) | Page text is spoken, notices go through one live region, and every theme meets contrast floors |
| [0080](0080-platform-menus-dialogs-and-keys.md) | One set of menus, dialogs and key names, each in the platform's own form |
| [0081](0081-window-minimum-follows-interface-size.md) | The smallest window follows the interface size, and one size class lays out every page |
| [0082](0082-privacy-permissions-policy-and-deleting-data.md) | Lichess permissions are asked when a feature needs them, the privacy policy is made from the core's sources, and Delete all data removes the profile and its keychain key |
| [0083](0083-launch-window-before-the-core.md) | The window opens before the core, files are written off the main thread, and long lists draw only what shows |
| [0084](0084-system-locale-formats-through-icu4x.md) | Dates, times and numbers follow the system's region, through ICU4X |
| [0085](0085-colour-roles-elevation-and-text-roles.md) | Colours are roles, shadows are two elevation levels, and a heading takes its weight from its role, held by lints |
| [0086](0086-page-names-fixed-registry-per-app.md) | Page names are fixed in the shell; what pages do is registered on each App |
| [0087](0087-kchess-contracts-gamedb-wire-meanings.md) | The game database's wire types carry fixed units, orders and meanings of absence |
| [0088](0088-lichess-sim-own-generators.md) | The Lichess simulation draws each request's and each actor's luck from a generator of its own |
| [0089](0089-lichess-sim-arena-wall-clock.md) | The simulated arena's start is sent on the wall clock so it ends a minute after its pairing stops |
| [0090](0090-lichess-sim-follows-lila.md) | The Lichess simulation reproduces lila's own rules where KChess depends on them |
| [0091](0091-kchess-recognise-square-silhouettes.md) | A square is read as the silhouette of what differs from its own colour, compared with the bundled pieces drawn the same way |
| [0092](0092-xtask-check-fast-selection.md) | `check-fast` tests every package a changed file can reach |
| [0093](0093-xtask-tests-under-nextest.md) | Tests run under cargo-nextest, but the app's under `cargo test`, and no doctests run |
| [0094](0094-xtask-app-tests-in-gpui-job.md) | The app's and its UI crates' tests run in CI's Linux `gpui` job, not in `check` |
| [0095](0095-xtask-coverage-floors.md) | Tests run under coverage floors measured on Linux, which only ratchet up |
| [0096](0096-xtask-clippy-runs.md) | Clippy runs twice: every target with the benchmarks, then the app as it ships |
| [0097](0097-xtask-fuzz-targets-checked.md) | `check` compiles the fuzz targets on stable Cargo |
| [0098](0098-xtask-gpui-libraries-first.md) | On Linux, `check` refuses at once when GPUI's system libraries are missing |
| [0099](0099-xtask-ci-changes-scope.md) | CI runs its code jobs only for more than documents, and its packaging jobs only for what packaging reads |
| [0100](0100-lichess-account-epochs.md) | A logout or account removal ends the work started before it, through login and account epochs |
| [0101](0101-lichess-export-game.md) | A single Lichess game is exported anonymously through the ids export, and kept once finished |
| [0102](0102-lichess-login-fallbacks.md) | A Lichess request uses a stored login when it helps, falls back to anonymous when refused, and never makes signing out wait |
| [0103](0103-lichess-path-segment-dot-segments.md) | A Lichess path segment that is `.` or `..` is sent as the literal text `%2E` |
| [0104](0104-lichess-profile-cache.md) | Lichess profiles are kept in memory for five minutes and served from the persisted copy when Lichess cannot be reached |
| [0105](0105-core-api-engine.md) | The engine's methods: one search per window, superseded and stopped by request, and reviews reported as they are stored |
| [0106](0106-core-api-game-databases.md) | Game database writes leave every database as it was when they fail or are cancelled, and Your games is never written by hand |
| [0107](0107-core-api-lichess-and-chesscom.md) | Reads from Lichess and Chess.com answer as those sites order and bound them, and each write says whose login it needs |
| [0108](0108-core-api-local-library.md) | The local library answers what a change left, so a frontend never reads it again, and refuses a save over a change made elsewhere |
| [0109](0109-core-api-method-contract.md) | A core method's meaning beyond its signature is recorded by area, under shared conventions |
| [0110](0110-core-api-online-and-spectate.md) | Online play's writes never repeat, and watching answers a session that stops only itself |
| [0111](0111-puzzle-results-follow-lichess.md) | Puzzle results are sent to Lichess as Lichess itself scores them |
| [0112](0112-puzzle-session-reply-tokens.md) | The puzzle session decides in the domain, and a host reply counts only while its token is current |
| [0113](0113-split-pgn-lichess-games.md) | A multi-game PGN is split where a blank line comes before a tag, outside comments and strings |
| [0114](0114-study-chapters-rows-with-distinct-ids.md) | A study's chapters are rows of their own, and no two chapters of a study share an id |
| [0115](0115-study-cloud-download-compares-names-and-structure.md) | Download latest replaces a cloud study only when its moves, names and chapter order are unchanged since |
| [0116](0116-study-command-reads-target-writes-changes.md) | A study command reads only its target and writes only what changed |
| [0117](0117-study-saves-based-on-what-the-window-read.md) | A chapter save is refused once the chapter holds moves the window did not read |
| [0118](0118-core-bridge-test-delays.md) | In tests, the app's core bridge delays answers and events in order, and closing it ends and waits for that work |
| [0119](0119-newest-read-and-cancelled-lookups.md) | Only a surface's newest profile read is shown, and a lookup a newer one replaces is cancelled in the core |
| [0120](0120-time-out-is-final.md) | A time-out in a computer game is final and cannot be taken back |
| [0121](0121-gamedb-position-lookup-at-any-depth.md) | A database position lookup sums the opening tree and the position index, and replays games when filtered |
| [0122](0122-gamedb-position-search-cache.md) | The games a position search found are kept for its pages, keyed by the search and the last finished import |
| [0123](0123-gamedb-replay-reading.md) | A lookup's replay reads a few games by their index and many in file order, on every core, a batch at a time |
| [0124](0124-earlier-database-import-deferred.md) | An earlier database that cannot be read defers its import to later starts, which add only what the profile lacks |
| [0125](0125-earlier-database-logins-sealed-then-removed.md) | The earlier database's plaintext logins wait to be sealed, at most three starts, then are removed with secure_delete |
| [0126](0126-earlier-release-import.md) | An earlier release's data is imported once into an empty profile, read as that release read it |
| [0127](0127-online-challenges-kept-until-listed.md) | A challenge opened by its link or just received stays listed until Lichess lists or answers it |
| [0128](0128-online-check-again-after-restart-or-connect.md) | A restarted core or a newly connected account checks for a live game afresh |
| [0129](0129-online-engine-help-held-until-checked.md) | Engine help stays off while a Lichess game is live, sought or not yet known to be over |
| [0130](0130-online-game-follows-lichess-cues.md) | The live game sounds, opens and warns as lichess.org does |
| [0131](0131-online-latest-answer-wins.md) | The live game's state keeps only the latest answer to each kind of request |
| [0132](0132-online-lost-connection-asked-once.md) | A game connection lost for good is put to the player in one dialog per loss |
| [0133](0133-online-notice-after-update.md) | A notice from the live game is pushed once the current update is over |
| [0134](0134-online-presence-poll.md) | Players' presence is polled every five seconds during a real-time game only |
| [0135](0135-online-start-options-checked-as-core.md) | A game asked for is checked by the core's own validators before it is started |
| [0136](0136-screenshot-tests-wait-on-app-state.md) | Screenshot tests advance the app's own clock and wait on its state before each picture |
| [0137](0137-gamedb-import-all-or-nothing.md) | A game database import leaves the database as it was when it fails or is cancelled |
| [0138](0138-packed-pgn-reading.md) | Packed PGN files are read as one stream of PGN text, with archive limits set by what 7-Zip, zip and bzip2 tools write |
| [0139](0139-what-a-game-adds-to-the-indexes.md) | The opening tree leaves out unfinished games, and the position index records each pawn structure of a game once |
| [0140](0140-insights-grouping-hash-index.md) | Insights groups games in first-seen order through a hash index |
| [0141](0141-insights-report-cache-key.md) | An Insights report is kept by its filter, tablebases and time zone, and its games are replayed off the database |
| [0142](0142-insights-standard-leaves-out-variants.md) | Standard chess Insights leave out the games Lichess files under a variant |
| [0143](0143-review-brilliant-moves.md) | A brilliant move is a deep, sound, accepted piece sacrifice in standard rules, shown only |
| [0144](0144-review-end-check-skipped.md) | A review's analysis skips the game-end check when every position has a score |
| [0145](0145-review-figures-match-v8.md) | Review figures are computed bit for bit as V8 computes them |
| [0146](0146-review-follows-lichess.md) | A review judges moves by Lichess's curve, and reads Lichess's own analysis where it exists |
| [0147](0147-xtask-sweep-superseded-units.md) | The build sweep deletes a compiled unit only when Cargo's own records say no current build may use it |
| [0148](0148-move-tree-bounded-and-flat.md) | The analysis move tree is addressed by UCI paths, bounded, and never walked by recursion |
| [0149](0149-tree-pgn-round-trip.md) | A move tree written as PGN reads back as the same tree |
| [0150](0150-asc-pinned.md) | Workflows install asc only through the repository's action, at its pinned release |
| [0151](0151-release-commit-builds.md) | A push to main of an untagged version is a release commit, and only its push builds with the release profile, thin LTO on macOS |
| [0152](0152-rust-caches.md) | A job restores its Rust cache itself through the repository's action, keyed by the build, and only main saves one |
| [0153](0153-workflow-files-checked.md) | Every workflow and repository action is checked by xtask's tests before it reaches GitHub |
| [0154](0154-xtask-program-cache.md) | CI's `changes` job and the release tag's jobs run xtask's program from a cache keyed by every source it is built from |
| [0155](0155-executables-written-and-started-under-one-lock.md) | An executable is written and a child process started under one lock |
| [0156](0156-core-caches-on-tokios-clock-not-moka.md) | The core's caches and shared runs are its own, on Tokio's clock, not moka |
| [0156](0156-kchess-ui-board-cached-view.md) | The board is drawn as a cached view |
| [0157](0157-tests-pass-their-switches-in.md) | Tests pass their switches in; nothing sets a switch for the whole process |
| [0157](0157-kchess-ui-board-follows-chessground.md) | The board's pointer, own moves and premoves behave as Chessground and lila do |
| [0157](0157-lichess-asked-one-thing-at-a-time.md) | Lichess is asked one thing at a time, and a dead HTTP/2 connection is found by a ping |
| [0158](0158-kchess-ui-board-move-kept-until-answered.md) | The board keeps the player's move until the page answers it |
| [0159](0159-kchess-ui-board-outside-coordinates-gutter.md) | Coordinates drawn outside the board sit in a gutter inside its own bounds |
| [0160](0160-kchess-ui-board-piece-slides.md) | Pieces slide as Chessground animates, and only when a slide can keep up |
| [0161](0161-lesson-castling-as-king-takes-rook.md) | Lesson moves are UCI with castling written as the king taking its rook |
| [0162](0162-lesson-steps-judged-in-domain.md) | Lesson steps are judged in the domain, mate steps by an exhaustive solver held to three moves |
| [0163](0163-joined-tournaments-per-account.md) | Joined tournaments belong to an account, and a signed-out account's are forgotten |
| [0164](0164-library-documents-kept-when-unreadable.md) | A library document that is damaged or from a newer release is kept, not replaced |
| [0165](0165-library-saves-refuse-a-changed-base.md) | A save of a session or a study names what it was based on, and is refused when the profile changed since |
| [0166](0166-mistake-drills-follow-insights.md) | Mistake drills name tactics as Insights counts them, and a tactic adds at most 30 at a time |
| [0167](0167-played-games-one-row-each.md) | Played games are stored one row each, within the limits the single archive document had |
| [0168](0168-settings-close-action-default-kept.md) | Choosing the platform's own close action keeps the setting at Default |
| [0169](0169-settings-latest-read-wins.md) | Settings keeps only the latest answer to its storage size and engine reads |
| [0170](0170-settings-test-notification-delay.md) | A test notification is sent five seconds after it is asked for |
| [0171](0171-lichess-spectator-one-session.md) | The spectator runs one watch at a time, its token cancelled in the lock that moves it on |
| [0172](0172-lichess-tv-move-list-line-up.md) | A TV game's move list is lined up with Lichess's export and never shows a wrong move |
| [0173](0173-lichess-watch-feeds.md) | Watching a Lichess feed asks again when it goes quiet or its connection drops |
| [0174](0174-kchess-standin-lichess-per-test.md) | Each test owns its stand-in Lichess, telling sign-ins apart by their login |
| [0175](0175-core-calls-take-turns.md) | Core calls start one at a time in the order they came, after the import, and a panic is an answer |
| [0176](0176-core-clients-share-state-under-locks.md) | State several clients change is changed under one lock, and a client is asked only what it can answer |
| [0177](0177-e2e-app-started-fresh-and-at-rest.md) | The app's end-to-end tests start it over a fresh profile, against stand-ins, roomy and without motion |
| [0178](0178-e2e-harness-waits-on-app-state.md) | The app's end-to-end tests wait on what the window shows, in real time, for up to 30 s |
| [0179](0179-home-names-games-as-the-game-page-and-rows-do.md) | Home's board card names its game as the game page and the Recent games row do |
| [0180](0180-home-reads-only-what-its-card-needs.md) | Home reads only the computer session, caches its newest games by revision, and keeps its card when a read fails |
| [0181](0181-board-squares-on-whole-device-pixels.md) | A board's side is rounded down so each square is a whole number of device pixels |
| [0182](0182-play-layout-panel-ends-level-with-board-column.md) | A panel beside a board ends level with the board's column |
| [0183](0183-play-layout-sized-in-the-frame-it-draws.md) | A board page sizes its board and panel in the frame it draws, from the shell's page area |
| [0184](0184-lichess-request-admission.md) | Lichess requests are admitted through shared lanes, separate 429 cooldowns and a deadline, and only reads are sent again |
| [0185](0185-page-area-cached-view.md) | The page is drawn as a cached view, told of the shared models it reads |
| [0186](0186-pages-made-ahead.md) | Local play and the analysis board are made a moment after the window shows |
| [0187](0187-sidebar-rail-and-narrow-window.md) | The sidebar collapses to a rail on the icons' column, and a narrow window opens it only for the moment |
| [0188](0188-window-title-bar.md) | The window's title bar answers each press once, and leaves room for each platform's own controls |
| [0200](0200-one-component-per-role-keys-in-tooltips-and-help-in-place.md) | Each role has one component, keys show where their control is, every page has help, and a problem is reported from the app |
| [0201](0201-lichess-cloud-eval-cache.md) | A cloud evaluation is cached for ten minutes, a missing one too, and keeps only its legal moves |
| [0202](0202-lichess-position-lookups.md) | Position lookups are validated, saved under stable keys, shared while in flight and shown stale when a refresh fails |
| [0203](0203-managed-stockfish-guards-outlive-dropped-call.md) | Replacing or removing the downloaded Stockfish holds its lock, the engines' suspension and the core's tracker until the files are done |
| [0204](0204-managed-stockfish-verified-replacement.md) | The downloaded Stockfish comes only from the official release, is verified and probed before it replaces the working one |
| [0205](0205-stockfish-universal-builds.md) | The downloaded Stockfish is the official universal build for the platform |
| [0206](0206-page-hooks-on-the-entity.md) | Page hooks that may reach other views run on the entity, outside any update |
| [0207](0207-quick-pick-ids-kept.md) | A page action's id and a tab place's id are stored names, kept fixed |
| [0208](0208-tab-place-kept-before-shown.md) | A tab chosen in Quick Pick is kept before its page is shown |
| [0209](0209-watch-remembers-page.md) | A watch restart reopens the page it was on, on a best effort |
| [0210](0210-linux-window-keeps-its-smallest-size.md) | Linux's window keeps the smallest size too, through a vendored Linux backend |
| [0210](0210-pgn-reading-follows-chessops-and-never-panics.md) | PGN is read as chessops reads it, by a hand-written lexer that cannot panic and holds one bounded game at a time |
| [0211](0211-delete-all-data-erases-before-quitting.md) | Delete all data erases the profile before KChess quits |
| [0211](0211-pgn-writing-follows-chessops.md) | PGN is written as chessops writes it, with variant names other PGN readers know |
| [0212](0212-f1-opens-help.md) | F1 and ⌘? open KChess Help |
| [0212](0212-sqlite-close-without-checkpoint.md) | Closing a SQLite file leaves its write-ahead log for the next open |
| [0213](0213-auto-interface-size-follows-system-text-size.md) | Auto interface size follows the system's text size on Windows and Linux |
| [0213](0213-sqlite-lane.md) | Each SQLite file of the core is used through one lane: one connection, one call at a time |
| [0214](0214-menu-access-keys.md) | Menus have access keys on Windows and Linux: Alt and a letter, and Alt alone on Windows |
| [0214](0214-sqlite-migrations-user-version.md) | A SQLite file's migrations are counted by its user_version, each in its own transaction |
| [0215](0215-sidebar-more.md) | Five rarely used pages fold under More in the sidebar; every page stays in the Go menu and Quick Pick |
| [0215](0215-study-change-time-is-lichess-last-modified.md) | A study's change time is Lichess's own `Last-Modified`, never this computer's clock |
| [0216](0216-performance-budgets-and-the-real-window.md) | Launch, move and page-switch budgets held on every CI runner; a real window at 200% keeps its smallest size under Xvfb |
| [0216](0216-study-upload-checks-baseline-and-resumes.md) | A study upload takes turns per study, writes only over the baseline, and resumes where an earlier one stopped |
| [0217](0217-system-notifications-through-gpui.md) | System notifications go through GPUI as KChess, except from a bare macOS binary |
| [0218](0218-when-kchess-alerts.md) | KChess alerts inside the window while in front, by the system while away, and never about the board in view |
| [0219](0219-recognise-sprites-read-together.md) | Squares that show one drawing are read as one sprite, and the sprites together within what a position allows |
| [0220](0220-kchess-db-files-private.md) | A database and its `-wal` and `-shm` files are made readable by their owner alone |
| [0221](0221-kchess-db-one-connection-kept-reads.md) | `kchess.db` has one connection, owned by the core, and its expensive reads are kept until a table they came from changes |
| [0222](0222-kchess-db-unreported-writes-announced.md) | A write no client's call reported is announced to the windows showing the tables it changed |
| [0223](0223-missed-tactic-follows-coach-and-has-an-answer.md) | The tactic behind a mistake is read in the coach's order, and counted only where there is an answer to practise |
| [0224](0224-tactics-credited-only-when-the-line-collects.md) | A tactic is named only when the engine line goes on to collect from it |
| [0225](0225-kchess-page-tournaments-arena-results.md) | A finished arena's results are read from the top down to the page shown, at most 1,000 |
| [0226](0226-kchess-page-tournaments-header-layout.md) | Tournaments' header keeps its controls in place and its key at least two entries wide |
| [0227](0227-kchess-page-tournaments-joining.md) | A tournament is joined only when Lichess would accept it, with the account's battle team, and a failure is a notification |
| [0228](0228-kchess-page-tournaments-latest-answer.md) | Tournaments shows only the latest answer to each of its reads |
| [0229](0229-kchess-page-tournaments-refresh-cadence.md) | An open tournament is read again every 15 seconds while it runs, every minute before it starts, and only while Tournaments is shown |
| [0230](0230-updater-download-resumed-and-retried.md) | An update's small requests are tried three times, and its package is resumed byte for byte |
| [0231](0231-updater-downloads-kept-and-held.md) | Update downloads are kept per version between starts, and held while another KChess may clean up |
| [0232](0232-updater-downloads-private-and-signed.md) | An update is downloaded into a private folder and checked against signed checksums |
| [0233](0233-online-chat-read-merges-with-stream.md) | A chat read's answer is merged with the lines the game stream brings, each line shown once |
| [0234](0234-online-check-holds-seeks-and-openings.md) | While Lichess is asked for a game in progress, a seek is refused and a game asked for waits |
| [0235](0235-players-account-scoped-reads.md) | Players shows only answers to its latest lookup, read as the online account |
| [0236](0236-players-what-sites-withhold.md) | Players works around what Lichess and Chess.com do not give |
| [0237](0237-antichess-ends-on-side-to-move.md) | Antichess ends only when the side to move has no pieces left, and that side wins |
| [0238](0238-fen-problems-follow-chessops-and-stockfish.md) | A FEN is refused as chessops refuses it, and a standard position with more than 16 pieces a side is refused for Stockfish |
| [0239](0239-pgn-empty-fen-and-clock-comments.md) | An empty FEN header means the usual start, and a clock comment is read as Lichess writes it |
| [0240](0240-tablebase-covers.md) | A tablebase covers a position with at most its pieces and no castling rights, asked in one place |
| [0241](0241-online-board-never-replaced.md) | A real-time game on the board, protected or being opened is never replaced by opening another |
| [0242](0242-online-challenge-listing.md) | Challenges are listed in the background, one listing per account, and a retried listing starts afresh |
| [0243](0243-online-recovery-check.md) | A check for games in progress takes the board only for a real-time Board API game, and every other real-time game locks engine help |
| [0244](0244-online-session-end.md) | Ending an online session is one step under the state lock, and withdraws its own challenge by id |
| [0245](0245-board-page-tests-scripted-or-real-core.md) | Board and page tests run over a scripted core on GPUI's clock, or a real core waited for in real time |
| [0246](0246-online-core-engine-help-lock.md) | The core locks engine help while a Lichess game is on the board, played elsewhere or about to open, and reports each change at once |
| [0247](0247-analysis-newest-request-wins.md) | An analysis ends with one final update, the newest request wins, and a late start or stop changes nothing |
| [0248](0248-analysis-lichess-registered-engine.md) | Analysis by an engine registered on Lichess reads as this computer's engine's lines |
| [0249](0249-computer-search-warm-engine.md) | Computer moves come from one warm engine, every search sets all its options, and a search takes its place in line when it is called |
| [0250](0250-player-search-pointer-and-layout.md) | A player search's list is drawn deferred and picks on mouse down, and a name link stops its click |
| [0251](0251-view-preferences-read-one-by-one.md) | Each view preference is declared once and read on its own, so one unreadable value never loses the others |
| [0252](0252-library-documents-read-as-written.md) | Library documents are read as the earlier release wrote them, and written back in the form they were read |
| [0253](0253-contract-arguments-are-parsed-by-their-deserialize.md) | A contract argument is parsed by its type's `Deserialize`; there is no separate check |
| [0253](0253-service-answer-too-large-sent-as-error.md) | An answer too large for a frame is sent as an error and the connection lasts |
| [0254](0254-argument-fields-are-made-through-their-check.md) | An argument with fields is a checked newtype over a public fields type |
| [0254](0254-service-calls-started-in-order-and-awaited.md) | A client's calls start in the order sent and are awaited when it leaves |
| [0255](0255-service-closing-under-admission-lock.md) | The shared core decides to close under the lock that admits clients |
| [0256](0256-service-discovery-files-removed-under-profile-lock.md) | The service removes `core.json` and `core.token` only while it holds the profile's lock |
| [0257](0257-service-log-one-write-per-line.md) | The service log writes each line in one write and starts afresh beyond 5 MiB |
| [0258](0258-service-slow-client-cut-off.md) | A client that falls behind loses only progress events, or is cut off and reconnects |
| [0259](0259-service-welcome-then-alert-owner.md) | A new client is sent `welcome`, then the alert owner, then every event |
| [0260](0260-watch-games-streams.md) | Watch's games streams follow Lichess's limits, reopen to drop a board, and keep early updates |
| [0261](0261-rules-keep-chessops-semantics.md) | Chess rules keep the semantics earlier releases had with chessops, on top of shakmaty |
| [0262](0262-explorer-databases-by-variant.md) | The explorer looks up a variant position only in a database that holds that variant, and falls back to Lichess's |
| [0263](0263-explorer-preview-boards-pruned.md) | The explorer's grid lets go of preview boards when a result arrives, not while drawing |
| [0264](0264-settings-saves-and-undo.md) | Settings edits are saved after a pause, one write at a time against what they were edited from, and Undo takes back a burst of changes to the same settings |
| [0265](0265-uci-controller-owns-the-engine-process.md) | A UCI controller owns its engine process, answers each line to the oldest matching command, and never reuses a process whose answer is still on the way |
| [0266](0266-realtime-game-holds-online-board.md) | A real-time game holds the online board; a correspondence game gives way to one |
| [0267](0267-voice-model-cache-trusted-by-its-marker.md) | The voice model is trusted only while its marker lists every file's size and SHA-256 |
| [0268](0268-voice-model-one-shared-preparation.md) | Voice model preparation is one shared task that only its limits or the core closing stops |
| [0269](0269-kchess-recognise-reading-a-board-picture.md) | A board picture is read on this computer alone: grid, squares against drawn pieces, then a position the rules settle |
| [0270](0270-core-work-in-its-scope.md) | Every task the core spawns belongs to its scope, and closing the core stops it |
| [0271](0271-one-keyed-lock-map.md) | The core keeps one map of async locks by key |
| [0272](0272-single-flight-and-drop-guards.md) | Runs of one key are joined, and bookkeeping around an await is undone on drop |
| [0273](0273-spawned-panics-end-as-failures.md) | Spawned work that panics ends the way failed work does |
| [0274](0274-started-keeps-call-order.md) | Work that must keep its caller's order starts before it is spawned |
| [0275](0275-xtask-sweep-other-worktrees.md) | Every sweep also deletes the idle build folders of the repository's other worktrees |
| [0276](0276-app-updates-checked-staged-and-installed-after-saving.md) | The app checks for updates itself, retries soon after a failed check, and installs a staged update only once every document is saved |
| [0277](0277-update-release-page-own-repository.md) | An update's release page opens only on KChess's own repository |
| [0278](0278-update-patches-rebuild-installed-files.md) | An update patch rebuilds the new release's files from the installed ones, each checked by its digest |
| [0279](0279-lichess-failed-answers-worded.md) | A failed Lichess answer reaches people as a worded error of a kind, and its technical form only the log |
| [0280](0280-lichess-web-page-answers.md) | Lichess requests name KChess and ask for JSON, and a redirect to a web page is a failure |
| [0281](0281-database-room-three-times-download.md) | A download or import needs free disk space of three times its size |
| [0282](0282-game-db-list-read-again-after-every-change.md) | The game database list is read again whenever an import, download or edit ends, and deletes and renames go through `Live::write` |
| [0283](0283-game-list-reads-through-indexes.md) | The game list and its overview read through indexes, and keep their counts until the games change |
| [0284](0284-store-keeps-logins-sealed.md) | kchess.db stores Lichess logins only sealed; the caller seals them with the system's credential store |
| [0285](0285-account-removal-deletes-what-was-downloaded.md) | Removing or clearing an account deletes what was downloaded for it, and only a removed friend is remembered |
| [0286](0286-kchess-updater-bridge-folder.md) | An installation left in the Electron bridge's folder moves to KChess.app |
| [0287](0287-kchess-updater-install-lock.md) | One installer at a time holds an installation, until the install is done |
| [0288](0288-kchess-updater-replacing-an-installation.md) | An update replaces only a packaged installation, never leaving no app to open |
| [0289](0289-stored-game-encodings-outlive-shakmaty.md) | A database's move, line and position encodings depend on nothing a shakmaty upgrade could change |
| [0290](0290-stored-game-columns-and-extra.md) | A stored game keeps its kept headers as columns and only what they cannot hold in `extra` |
| [0291](0291-kchess-contracts-tournament-wire-meanings.md) | The tournament wire types carry fixed units, Lichess's keys and meanings of absence |
| [0292](0292-xtask-runner-retry.md) | A CI, App Store publish or scheduled run that failed only for want of a runner is run again, or its merge queue batch queued again |
| [0293](0293-players-wire-meanings.md) | The players' wire types carry Lichess's units, key forms, orders and scales |
| [0294](0294-kchess-cli-failures-are-answers.md) | kchess-cli answers every failure with a message and an exit code, never a panic, and opens the core only for commands that need it |
| [0295](0295-kchess-cli-analysis-sends-history.md) | kchess-cli sends a game's moves to the engine with their starting position, and a variant's to Fairy-Stockfish |
| [0296](0296-gpui-lints-read-from-syntax.md) | GPUI mistakes that compile are caught by lints over the app's syntax, run by xtask |
| [0297](0297-guess-engine-looks-while-you-think.md) | Guess the move asks the engine while you think, and a guess waits for the engine's answer |
| [0298](0298-online-find-a-game-form.md) | The find-a-game form asks Lichess AI games as a direct challenge, and keeps Start in view |
| [0299](0299-online-held-and-queued-moves.md) | A correspondence move waits for Confirm, and a premove is allowed on the player's own turn |
| [0300](0300-online-game-link-opens-on-open-page.md) | A link to a live Lichess game acts on the page the shell has already opened |
| [0301](0301-local-resumes-from-its-sessions.md) | Over the board resumes from its sessions alone, and takes no move or new game before they are read |
| [0302](0302-local-turned-faces-release-textures.md) | The chess clock's turned faces release their textures when replaced, unturned or let go with the page |
| [0303](0303-voice-phrases-read-strictly.md) | Spoken phrases are read as the JavaScript reader read them, correcting only known mishearings, never by fuzzy matching |
| [0304](0304-voice-board-settles-choices-before-the-board-changes.md) | A voice board records what was heard and the move then meant, and settles a waiting choice before the board changes |
| [0305](0305-voice-board-tests-use-a-scripted-core.md) | The voice board's tests run against a scripted core |
| [0306](0306-study-library-one-writer-retries-refused-saves.md) | The study library sends its commands through one writer, and sends refused chapter saves again before quitting |
| [0307](0307-studies-grid-rows-in-view.md) | The Studies page makes, lays out and draws only the rows of cards in view |
| [0308](0308-studies-header-actions-under-tabs.md) | The Studies page's header actions sit under its tabs |
| [0309](0309-studies-summaries-kept-by-id.md) | The Studies page keeps each study's summary by its id, and lets go only of what is no longer listed or found |
| [0310](0310-tablebase-download-checked-and-resumed.md) | The offline tablebases download file by file, kept only when they match a pinned hash, and resume from the files on disk |
| [0311](0311-tablebase-probe-answers-as-lichess.md) | A probe of the offline tablebases answers as Lichess's tablebase does, and leaves to others what it does not cover |
| [0312](0312-lichess-answers-read-loosely.md) | Every field of a Lichess answer is read loosely |
| [0313](0313-lichess-social-requests-follow-lichess.md) | Following, notes, bookmarks, imports and player lists follow what Lichess's endpoints do |
| [0314](0314-lichess-timeline-from-public-activity.md) | The Following timeline is built from each followed player's public activity, worded in the core |
| [0315](0315-watch-wire-meanings.md) | Watching's wire types carry fixed units, sessions and meanings of absence |
| [0316](0316-watch-live-board-ahead-of-moves.md) | The watched game's board follows the feed, and its move list never names a move Lichess has not |
| [0317](0317-watch-past-boards-let-go.md) | A TV channel's earlier-game boards live only while the channel lists the game |
| [0318](0318-core-handle-connection.md) | A frontend's core handle queues calls at once, reconnects with a growing wait and reports focus again |
| [0319](0319-core-runtime-stack.md) | Every thread a core runs on has an 8 MiB stack |
| [0320](0320-client-connection-order-cancel-close.md) | A client sends each call as it is made, cancels one dropped unanswered, and fails every waiting call when its connection closes |
| [0321](0321-client-starts-core.md) | A client starts the core detached, from this release's runtime copy except in the App Sandbox, within 30 seconds |
| [0322](0322-kchess-ui-board-drag-followed-across-window.md) | A drag is followed across the whole window, and a release that slips past ends it |
| [0323](0323-kchess-ui-board-drawn-as-lichess-draws.md) | The board is drawn as Chessground draws it on Lichess |
| [0324](0324-kchess-ui-board-keys-and-screen-reader.md) | The board takes the keys only by Tab, and a screen reader hears what it shows |
| [0325](0325-puzzles-daily-checked-when-shown.md) | The puzzle of the day is checked again whenever Puzzles is shown |
| [0326](0326-puzzles-latest-progress-read.md) | Puzzles keeps only the latest progress read or recorded attempt |
| [0327](0327-history-list-reads-played-games-by-reference.md) | The History list borrows the played games and keeps each game's opening |
| [0328](0328-challenge-inbox-first-sighting-and-newer-word.md) | The challenge inbox keeps a challenge's first sighting, and the newest word on it wins over a listing |
| [0329](0329-core-downloads-retried-resumed-and-counted.md) | Core downloads retry a brief server failure, resume only what is provably the same file, and count all their traffic |
| [0330](0330-tournament-simulation-finds-arena-fixes.md) | The tournament simulation finds each arena help-lock fix within its first hundred seeds |
| [0331](0331-analysis-engine-and-cloud-follow-the-board.md) | The analysis board asks Lichess's cloud only once the board rests, and offers Stockfish only after the core says it is missing |
| [0332](0332-analysis-study-link-by-navigation-turn.md) | The analysis board stays linked to a study only while no other document took it, and counts its last written moves as saved |
| [0333](0333-your-games-keeper.md) | Your games follows the player's games in the background, once they go quiet, writing only the games that changed |
| [0334](0334-xtask-sweep-unused-objects.md) | On macOS the build sweep deletes every loose object file no program's debug map names |
| [0335](0335-core-close-order.md) | A closing core stops its writers before the files they write, and lets go of the profile last |
| [0336](0336-engine-path-only-when-trusted.md) | A saved engine path must have been picked by the person, downloaded by KChess or already saved |
| [0337](0337-puzzle-board-reports-and-its-page-decides.md) | The puzzle board plays one puzzle and reports it; its page keeps score |
| [0338](0338-watch-feeds-decoded-strictly-without-panics.md) | Lichess's watch feeds are decoded without panicking, keeping only the shapes Lichess sends |
| [0339](0339-domain-failures-are-a-refusal.md) | A rule of the domain that refuses answers a `Refusal`, and what cannot fail returns no `Result` |
| [0340](0340-online-start-checked-before-anything-ends.md) | A game asked for is refused by Lichess's rules before anything running ends, and a correspondence game is left to the idle stream |
| [0341](0341-online-start-withdraws-its-challenge.md) | A challenge a start created is withdrawn when the start is cancelled or dropped |
| [0342](0342-protocol-fingerprint.md) | Two builds share a core only when their protocol fingerprints match, and the fingerprint covers every shape that crosses |
| [0343](0343-shared-core-frames.md) | Shared-core frames are length-prefixed JSON within fixed limits, and a failure crosses as its words |
| [0344](0344-xtask-commands-run-without-input-and-stop-when-silent.md) | xtask runs commands with no input and stops one that prints nothing for too long |
| [0345](0345-xtask-downloads-give-up-retry-and-check-a-pin.md) | xtask downloads with curl, gives up on a stalled server, retries any failure and checks a pinned digest |
| [0346](0346-xtask-git-ignores-a-hooks-location.md) | Git run by xtask finds its repository from its own folder, not a hook's variables |
| [0347](0347-xtask-repository-from-gh-repo.md) | xtask's release tooling works on the repository `GH_REPO` names |
| [0348](0348-gamedb-player-insights-from-headers.md) | A downloaded player's insights are made from their database's PGN headers into an account's report rows, without an engine |
| [0349](0349-fake-uci-scripted-engine.md) | The engine tests run one scripted UCI engine whose modes reproduce what real engines and the tests rely on |
| [0350](0350-core-requests-through-http-and-transport.md) | Every request of the core goes through an Http, which sends through its host's transport when there is one |
| [0351](0351-retry-after-read-once.md) | Every Retry-After the core reads is read by one function, as seconds that may hold a fraction |
| [0352](0352-settings-wire-meanings.md) | The settings' wire types carry meanings their names do not show |
| [0353](0353-crate-roots-warn-unreachable-pub.md) | Every library root the app or a program is built from warns of an unreachable `pub` |
| [0354](0354-workspace-member-roles.md) | Each workspace member's role is named in one table, and a member it does not name is a headless library |
| [0355](0355-hack-follows-dependabot.md) | Dependabot holds the hack-only packages, and `cargo xtask hack` rewrites everything the hack's check reads |
| [0356](0356-hack-leaves-app-out.md) | The hack leaves the app's own dependencies out, and the check holds the app to the workspace's feature sets |
| [0357](0357-core-simulation-plays-as-a-player.md) | The core's seeded simulations play as a person would, on what the core reports |
| [0358](0358-puzzle-database-download-one-at-a-time.md) | One puzzle database download runs at a time, and its end reaches the windows before the next one starts |
| [0359](0359-puzzle-database-own-file-sampled-from-lichess.md) | The offline puzzles are a sample of Lichess's puzzle file, kept in `puzzles.db`, which the puzzle service alone writes |
| [0360](0360-chatgpt-plan-requests.md) | ChatGPT plan requests run only when asked, never retry, and count only a completed stream |
| [0361](0361-chatgpt-sign-in-and-renewal.md) | ChatGPT sign-in follows OpenAI's agent registration, and a token renewal always ends with its save |
| [0362](0362-recognise-board-grid-from-square-edges.md) | A board's grid is found from edges that both rise and fall along their length, seven evenly spaced |
| [0363](0363-xtask-app-scratch-profile-stopped-by-pid.md) | `cargo xtask app` runs the app only on a checked scratch profile, and stops it by its process ID |
| [0364](0364-xtask-app-watch-keeps-the-running-app.md) | `cargo xtask app --watch` restarts the app after a settled save, and a failed build leaves it running |
| [0365](0365-practice-rates-moves-beside-the-computer-game.md) | Practice is the computer game at full strength, with a look at each of the player's positions rating their moves |
| [0366](0366-online-event-stream-ends-and-accepts.md) | The account's event stream removes an accepted challenge at its game's start and ends the board's game at its finish |
| [0367](0367-online-streams-reconnect-on-progress.md) | A live Lichess stream reconnects while it makes progress, counting keep-alives and not refused lines |
| [0368](0368-xtask-source-check-asks-each-download-a-small-part.md) | `cargo xtask source-check` asks each third-party download for a small part, weekly and never in `ci.yml` |
| [0369](0369-online-game-reads-board-api-state-as-lichess-shows-it.md) | An online game's state is read as lichess.org shows it, inferring what the Board API leaves out |
| [0370](0370-merged-games-make-a-move-tree.md) | Merged games make a move tree, the most played move first, with only the notes that belong to a move |
| [0371](0371-gamedb-service-files-and-imports.md) | Each game database is its own SQLite file read through its own lane, and one import at a time writes |
| [0372](0372-online-accepted-challenge-opens-by-its-id.md) | An accepted real-time challenge opens by its id at once, and challenge answers are read as JSON |
| [0373](0373-release-assets-only-on-a-draft.md) | A tag-push build attaches its files only to a draft release, and only the latest release's checked Snap reaches the store |
| [0374](0374-release-verify-requires-the-commits-push-ci.md) | `release-verify` requires the release commit's push CI to have run and passed every job but the nightly-only ones |
| [0375](0375-release-version-writes-notes-then-every-lock.md) | `release-version` refuses before it changes anything, then moves the notes and every Cargo.lock to the new version |
| [0376](0376-xtask-ci-times-flaky-tests.md) | `ci-times` finds flaky tests in every failed job's log, not only in runs of one commit that failed and then passed |
| [0377](0377-xtask-ci-times-reads-github.md) | `ci-times` reads GitHub eight at a time, asks a read again on a server error, and leaves out a run it still cannot read |
| [0378](0378-voice-confidence-of-real-words.md) | A phrase's confidence is the average over its real words, noise markers left out |
| [0379](0379-voice-history-best-effort.md) | The voice history is saved best effort and never disturbs play |
| [0380](0380-voice-input-one-recognizer-by-utterance-epoch.md) | Voice input is one recognizer for the app, fed in order by one task, and answers to an earlier utterance are dropped |
| [0381](0381-watch-listings-follow-lichess-addressing.md) | Broadcast players, round links, game chats and simul lists follow how Lichess addresses and answers them |
| [0382](0382-analysis-board-search-asks-and-releases.md) | The analysis board keeps a search running until its request changes, and releases the engine only when analysis is turned off |
| [0383](0383-analysis-engine-lines-played-from-panel.md) | An engine line played from the panel sounds once, a threat is never played, and the cloud's play is its best move alone |
| [0384](0384-guess-scored-against-the-engine.md) | Guess the move scores a guess against the engine, not only against the move played |
| [0385](0385-release-notes-items-one-file-each.md) | The next release's notes are one file per item, in three groups, each item a short line |
| [0386](0386-package-identity-never-changes.md) | Every package installs as the identity every KChess installation updates through |
| [0387](0387-package-linux-strips-debug-info-only.md) | Linux packages drop only the debug info and keep the symbol table |
| [0388](0388-package-one-build-checked-before-release.md) | `cargo xtask package` builds once, adds the Snap and the App Store's package beside, and refuses a development build or a missing package |
| [0389](0389-mistakes-learned-streak-follows-schedule.md) | A mistake drill counts as learned after three right answers in a row, when its next wait reaches four days |
| [0390](0390-mistakes-newest-drill-read-wins.md) | The mistakes trainer shows only its newest read or answer of the drills, and a tactic's first drill waits for the read that holds it |
| [0391](0391-gamedb-repertoire-check-and-build.md) | A repertoire is checked by position lookups across databases, and against Your games by replaying each game once |
| [0392](0392-puzzle-shape-and-solving.md) | A puzzle starts on the player's move, its solution alternates from there, and any mate solves it |
| [0393](0393-accounts-wire-meanings.md) | The accounts' wire types carry meanings, units and Lichess's numbering their names do not show |
| [0394](0394-analysis-board-opens-latest-game-asked.md) | A game fetched to open on the analysis board opens only while it is the latest asked for |
| [0400](0400-one-scripted-loopback-server.md) | Tests serve HTTP through one scripted loopback server, faults included |
| [0401](0401-owner-pull-requests-kept-in-the-merge-queue.md) | The owner's pull requests are kept in the merge queue: main merged into them where only generated or append-only files conflict, and queued again once after a batch's failure |
| [0402](0402-a-reqwest-client-is-never-made-by-default.md) | A reqwest client is never made by `Default`, which takes no TLS provider; a source check refuses it |
| [0403](0403-analysis-board-holds-still.md) | The analysis board holds still as the opening name, the engine and won material come and go |
| [0404](0404-lichess-engine-provider-serving.md) | Serving a Lichess-registered engine yields to the person and always ends its answer |
| [0405](0405-release-patches-from-recent-releases.md) | Release CI patches each package from the three newest earlier releases, and publishes a patch only up to three quarters of the package |
| [0406](0406-windows-installer-read-by-installing.md) | A Windows installer's files are read by installing it silently into a folder of its own |
| [0407](0407-move-list-scrolls-the-shown-move-into-view.md) | A move list scrolls the shown move into view the least, once per move, and asks for the next frame |
| [0408](0408-side-panel-narrow-by-its-content-box.md) | A side panel is narrow when its content box is at most 400 px, and then puts two actions per row |
| [0409](0409-app-quit-saves-then-closes-then-installs.md) | Quitting saves every open surface before the core closes, and runs installers only after both |
| [0410](0410-windows-bluetooth-playing-signal.md) | On Windows, KChess tells a Bluetooth speaker it is playing before a sound |
| [0411](0411-engine-line-preview-board.md) | An engine line's move previews its position in a board that stays under the lines |
| [0412](0412-engine-panel-holds-still.md) | The engine panel holds still while the search updates it |
| [0413](0413-eval-bar-stripes-clear-of-rounded-ends.md) | The evaluation bar's waiting stripes stop short of its rounded ends |
| [0414](0414-own-broadcasts-organised-from-what-lichess-answered.md) | Your own broadcasts are organised only from what Lichess last answered for that account |
| [0415](0415-repertoire-latest-misses-read.md) | Repertoire keeps only the latest read or write of its misses and schedule |
| [0416](0416-puzzle-database-sample.md) | The puzzle database keeps a seeded reservoir sample per rating bucket, theme and opening family |
| [0417](0417-gamedb-notes-format.md) | A game's headers and annotations are packed as numbers in a format that only grows, and a game the notes cannot hold exactly is kept as text |
| [0418](0418-lichess-synced-play-time.md) | A Lichess account remembers its play time at the last sync, and a larger one means games to sync |
| [0419](0419-lichess-team-writes-sent-once-and-settled.md) | Team writes are sent once, and a lost answer is settled from what Lichess holds |
| [0420](0420-lichess-teams-read-as-lichess-answers.md) | Teams are read as Lichess answers them: logins where Lichess requires them, both leader fields, at most 5,000 members |
| [0421](0421-microphone-access-per-platform.md) | Microphone access is read from each platform's own switches: macOS's authorization, Windows' three registry switches, none on Linux |
| [0422](0422-microphone-access-read-before-drawing-and-pinned-in-tests.md) | The system's microphone access is read before drawing, never in a frame, and tests pin it |
| [0423](0423-settings-revealed-row-pinned-until-scrolled.md) | A row revealed in Settings stays pinned in view until the person scrolls |
| [0424](0424-settings-rows-and-options-keep-their-place.md) | Settings switches stay beside their title, and a chosen option keeps its size and corners |
| [0425](0425-repertoire-lines-scheduled-by-sm2.md) | Repertoire lines are scheduled by SM-2, one card per named line, in a versioned document |
| [0426](0426-challenge-event-read-to-lichess-schema.md) | A challenge event is read to Lichess's challenge schema, and a malformed one is no challenge |
| [0427](0427-online-options-meanings.md) | A game asked for online leaves out what it does not set, and each absence has one meaning |
| [0428](0428-language-model-only-phrases-the-facts.md) | A language model only phrases the facts it is given, and a reply that names anything else is refused |
| [0429](0429-updater-tools-stand-ins.md) | An update runs each platform's programs through `Tools`, which tests replace |
| [0430](0430-earlier-release-files-become-view-preferences.md) | A setting an earlier release kept in its own profile file becomes its view preference, and the file goes only once the profile kept it |
| [0431](0431-view-preferences-written-through-and-shared.md) | The app shows its own view preference changes at once, saves them through one writer, and takes another app's changes unless it changed them since |
| [0432](0432-accounts-reads-latest-answer-and-login-checks.md) | The accounts show only their latest reads, ask Lichess about logins at start and on connect, and count syncs apart from actions |
| [0433](0433-coordinates-best-per-mode-length-and-voice.md) | A coordinates run keeps a best per mode, length and voice, and only when timed over the whole board |
| [0434](0434-coordinates-prompt-over-the-board.md) | Coordinates shows the square to find over the board, its run first, and answers keys once |
| [0435](0435-opening-drill-replies.md) | An opening drill expects the most played move and answers with the popular replies |
| [0436](0436-opening-lookup-placement-filter.md) | An opening lookup writes a FEN only for a position placed as a named one |
| [0437](0437-opening-names-follow-lichess.md) | Opening names, the openings tree, Wikibooks titles and puzzle keys follow Lichess |
| [0438](0438-editor-position-follows-the-javascript-editor.md) | The board editor's position is edited as the JavaScript editor edited it and written with X-FEN castling |
| [0439](0439-gamedb-file-schema.md) | A game database file names its players and events by id, indexes their words, and stores a game as one byte a move |
| [0440](0440-board-surfaces-painted-on-device-pixels.md) | A flat board is painted in one pass on whole device pixels, a textured board is a stretched image |
| [0441](0441-looks-catalogue-compiled-in.md) | The board looks and piece sets are a catalogue compiled into the app |
| [0442](0442-piece-images-rasterized-at-shown-size.md) | Pieces are rasterized at the size they are shown, off the main thread, and their textures released |
| [0443](0443-lichess-plain-link-may-be-a-challenge.md) | A plain Lichess link with no game behind it opens as the challenge it may name |
| [0444](0444-gamedb-pattern-counts-once-it-lasts.md) | A game database pattern counts once it lasts four plies, or when the game ends with it |
| [0445](0445-tournament-memberships-newest-change-wins.md) | The core keeps an account's tournament membership only when no newer change to it came meanwhile |
| [0446](0446-app-icon-drawn-from-shapes.md) | The app icon is drawn in code from a few shapes, and xtask writes every size the platforms show |
| [0447](0447-progress-bar-glides.md) | A progress bar's fill glides to each new share at an even pace |
| [0448](0448-status-banner-holds-still.md) | The status banner keeps its height, and the turn line is a plain line that holds still |
| [0449](0449-low-time-shown-by-tenths.md) | A clock is low exactly when its text shows tenths |
| [0450](0450-javascript-value-semantics.md) | JavaScript's value semantics are kept, in one module, where stored data and Lichess depend on them |
| [0451](0451-puzzle-queries-random-over-rating-index.md) | Offline puzzles are picked at random in Rust over seeks of the rating index, never by SQL `RANDOM()`, `COUNT`, `OFFSET` or a sort |
| [0452](0452-puzzle-database-columns-added-at-open.md) | A column added to `puzzles.db` is added at open when missing, and stays empty until the next download |
| [0453](0453-store-fixture-profile.md) | Store tests drive a temporary profile through the store's typed calls, with a fake keychain and a second connection to seed and inspect the file |
| [0454](0454-lichess-tournament-answers-read-by-shape.md) | Tournament answers are read strictly per listing entry, loosely for an arena on its own, with texts cut and dates read as Lichess's site reads them |
| [0455](0455-review-scheduling.md) | Game review runs in its own engine: requested reviews at once, quick then deep; automatic ones only while the computer is otherwise idle |
| [0456](0456-isolated-profile-keeps-its-own-engine.md) | A profile other than the app's own keeps its own engine and imports no earlier database |
| [0457](0457-books-page-engine-and-layout.md) | The Books page keeps Stockfish off until asked for, and its board column and engine panel keep their size |
| [0458](0458-people-of-a-rating.md) | Playing like people of a rating copies their opening moves, then draws among engine lines by the review curve |
| [0459](0459-broadcast-archive-download.md) | Broadcast games are fetched month by month by file name from Lichess's archive, checked, bounded and recorded by the file each import read |
| [0460](0460-electron-installations-step-through-a-frozen-release.md) | Electron installations update through one frozen stepping-stone release |
| [0461](0461-gamedb-player-games-download.md) | A player's games download into a database of their own, replaced whole, from a `.partial` file |
| [0462](0462-bar-segments-round-at-the-bars-ends.md) | A share of a rounded bar rounds itself at the bar's ends |
| [0463](0463-card-placeholders-a-step-up-in-dark.md) | Placeholders on a card take a step up in dark |
| [0464](0464-corner-radii.md) | Every box takes one of Lichess's two corner radii, and nested corners stay concentric |
| [0465](0465-gpui-kit-theme-config.md) | KChess's colours reach GPUI Kit as a JSON theme of a few keys, with a darker dialog overlay |
| [0466](0466-session-saver-saves-only-after-the-read.md) | A page's unfinished session is saved only once it has been read, and never over one that could not be read |
| [0467](0467-microphone-opened-off-the-main-thread.md) | The microphone opens on its own thread, waited for off the main thread, and closes if it answers after the wait |
| [0468](0468-microphone-level-in-decibels.md) | The microphone level meter reads in decibels, and a microphone test names a silent or quiet input |
| [0469](0469-selects-refilled-as-their-sources-change.md) | A Select is refilled as its source changes, never while drawing |
| [0470](0470-studies-lichess-downloads-keep-their-account.md) | A Lichess study download keeps the account it started with, and Download all stops at the first refused save |
| [0471](0471-lichess-month-read-as-it-downloads.md) | A month of Lichess games is read as it downloads, filtered by its headers and checked as it arrives |
| [0472](0472-your-endgame-drill-id-is-its-position.md) | A drill made from an endgame of your games is identified by its position, not its game |
| [0473](0473-analysis-move-sounds.md) | On the analysis board, only a move played or a step one move forward sounds, as on Lichess |
| [0474](0474-puzzle-outcomes-streak-and-review.md) | Puzzle attempts are scored per move locally, counted into a day streak, and missed puzzles return the next day |
| [0475](0475-broadcast-alerts-polled-around-round-starts.md) | Broadcast alerts are polled around each round's start, and a tournament's alert lasts until every round has ended |
| [0476](0476-lichess-puzzle-draws.md) | A Lichess puzzle draw takes a batch and shows one not drawn recently; running out is empty |
| [0477](0477-calls-corpus-samples.md) | Each core method keeps one recorded call that must read back from its JSON unchanged |
| [0478](0478-xtask-bench-alternates-builds-and-gates-on-medians.md) | The frame benchmark alternates builds run by run, reports medians, and gates on a least rise |
| [0479](0479-live-call-keeps-a-profile-read-current.md) | A live call keeps one profile read current, and a change made here wins over reads started before it |
| [0480](0480-settings-storage-one-bar-of-what-kchess-takes.md) | Settings → Storage shows one bar of what KChess takes, never the disk |
| [0481](0481-visualise-questions-answered-by-the-rules.md) | A Visualise round's moves come from a real game, and its question has one answer by the rules |
| [0482](0482-gamedb-position-index-by-structure.md) | A game database finds positions past the opening tree through their pawn structure, one row a bucket |
| [0483](0483-gamedb-opening-tree-sorted-runs-and-lone-rows.md) | An import builds the opening tree in bounded memory from sorted runs, and stores a move one game played as that game's id |
| [0484](0484-battery-reading-never-waits.md) | The battery reading never makes an engine lease wait |
| [0485](0485-computer-opponent-from-standard-start.md) | The computer plays as people or a player only from the standard start, and Stockfish's strength follows whom it plays as |
| [0486](0486-analysis-review-latest-answer-only.md) | The review panel takes only the latest answer to a review request and to a practice list read or write |
| [0487](0487-analysis-review-memo.md) | The analysis page works out a review's analysis and marks once per review and main line, keyed by the review's identity |
| [0488](0488-xtask-check-fast-slow-runs-as-a-ci-runner.md) | `check-fast --slow` runs the tests as on a CI runner, on a share of this machine |
| [0489](0489-frontends-keep-out-of-the-core.md) | A frontend's shipped code names no core crate and makes no HTTP request, and a source check holds it there |
| [0490](0490-pill-bars-sized-before-layout.md) | A pill bar's rows and height are worked out as it draws, at one fixed pill size |
| [0491](0491-export-saving.md) | A saved export keeps its extension, and each export answers only to its own cancel token |
| [0492](0492-game-file-reading.md) | A game file is read off the main thread, only from a regular file, up to 2 MB |
| [0493](0493-puzzle-history-loading.md) | Puzzle history shows its loading line until the first progress answer, and drops Lichess activity once no account is shown |
| [0494](0494-home-account-card-saved-first-then-each-answer.md) | Home's account card paints what was saved first, shows each Lichess answer on its own, and builds a Chess.com player's card from the synced games |
| [0495](0495-puzzle-run-clock-charged-first-and-save-answer-per-run.md) | A puzzle run's clock is charged before a move is scored, and a save's answer shows only in its own run |
| [0496](0496-member-dependencies-named-in-own-rust.md) | A member lists only the dependencies its own Rust names, names workspace crates through the workspace, and shares code only through crates |
| [0497](0497-profile-credentials-sealed-under-an-os-store-key.md) | A profile's Lichess tokens are sealed with AES-256-GCM under a key the OS credential store keeps, named after the profile |
| [0498](0498-lichess-sign-in-loopback-callback.md) | The Lichess sign-in answers only its own callback, once, on a bounded loopback server |
| [0499](0499-visualise-best-per-level-and-length-timed-only.md) | A Visualise run keeps a best per level and length, and only when timed |
| [0500](0500-visualise-board-names-squares.md) | The Visualise board always names its squares |
| [0501](0501-practice-tab-trainers-made-when-chosen.md) | Practice makes a tab's trainer when the tab is chosen, and the page holds the keys |
| [0502](0502-opening-description-and-popularity.md) | An opening's Wikibooks description and popularity are fetched when asked, read loosely and saved for a week |
| [0503](0503-sound-device-reopened-after-its-stream-ends.md) | The sound device is opened at the first sound and opened again once its stream ends |
| [0504](0504-game-end-sounds-once-as-it-happens.md) | A game's end sounds once, as it happens, and as a win when both sides play at the board |
| [0505](0505-played-games-one-writer-retries-refused-saves.md) | The played games are written in order by one writer, which keeps refused writes for the quit and tracks each session's base |
| [0506](0506-game-sessions-are-state-machines-driven-by-the-host.md) | Game sessions are typed state machines the frontend drives with what it knows now |
| [0507](0507-game-clock-units-and-range.md) | A game clock is minutes plus an increment in seconds, each 0 to 180, and times are milliseconds |
| [0508](0508-game-board-worked-out-once-and-resumes-from-legal-moves.md) | A game's board is worked out once per change of its moves, and a saved game resumes from its last legal move |
| [0509](0509-lichess-game-sync-walks-back-from-the-cursor.md) | The Lichess game sync walks back from its cursor a page at a time, and re-reads unfinished games by ID |
| [0510](0510-core-socket-location.md) | A profile's core is named by its plain canonical path, and its socket sits in a short private folder |
| [0511](0511-core-token-compared-in-constant-time.md) | The core's token is compared in time that does not depend on where it differs |
| [0512](0512-game-pictures-opaque-with-lichess-pockets.md) | A game picture is drawn opaque, with Crazyhouse pockets in Lichess's order on light tiles |
| [0513](0513-watch-page-streams-only-while-shown.md) | The Watch page streams only while it is shown, and opens its streams again after a reconnect |
| [0514](0514-watch-clock-ticks-every-half-second.md) | The Watch page looks at its clocks every 500 ms and redraws only the clock face that changed |
| [0515](0515-variants-follow-lichess.md) | Variants are Lichess's: its keys, its picker order and its draw rules |
| [0516](0516-puzzle-auto-next-keeps-one-countdown.md) | Train's automatic next puzzle keeps one countdown and moves on only from its own puzzle |
| [0517](0517-domain-wire-unions-and-lichess-tables.md) | The domain's wire unions carry fixed meanings, and its Lichess tables are Lichess's own |
| [0518](0518-stored-review-wire-meanings.md) | A stored review's fields and key carry meanings their names do not show |
| [0519](0519-tcec-latest-release-download.md) | TCEC's engine games come as its latest GitHub release, fetched by tag, checked by GitHub's digest and replaced whole |
| [0520](0520-clickables-press-and-focus-as-kit-buttons.md) | A clickable element that is not a kit button presses and takes the keyboard as a kit button does |
| [0521](0521-broadcast-board-clocks-restart-only-on-change.md) | A broadcast board's clock restarts only when its position, clocks or state change |
| [0522](0522-mac-app-signed-from-the-inside-out.md) | The Mac app is signed from the inside out, with only the microphone excepted from the hardened runtime |
| [0523](0523-mac-zip-and-disk-image.md) | The Mac zip is made with ditto and checked, and the disk image is retried and staged in a temporary folder |
| [0524](0524-famous-games-from-wikipedia-list.md) | Famous games are the games of Wikipedia's "List of chess games" that have their own article |
| [0525](0525-broadcast-one-engine-for-board-and-grid.md) | The broadcast page runs one engine: the open board's search first, else short grid estimates one board at a time |
| [0526](0526-computer-failed-search-retried-once-then-waits.md) | A failed computer search is searched again once, after an engine check; a second failure waits for Try again |
| [0527](0527-real-engine-tests-gated-at-build.md) | The tests that need a real engine run only when its path was set as they were built |
| [0528](0528-rating-history-card-holds-still.md) | The rating history card keeps its height whether or not it has points |
| [0529](0529-lichess-rating-points-utc-days.md) | A Lichess rating history point is a UTC day whose month counts from 0 |
| [0530](0530-rating-speeds-chart-colours-ranges-and-height.md) | The rating speeds chart colours each speed by a fixed slot, offers ranges by rating source, and keeps its height in every state |
| [0531](0531-practice-record-names-keep-the-original-length.md) | A practice run at its drill's original length keeps the drill's original record name |
| [0532](0532-engine-slot-open-checks-cancel-under-lock.md) | An engine slot asks whether its work is cancelled under its lock, and closes when dropped |
| [0533](0533-puzzle-stats-dashboard-first-and-holds-still.md) | Puzzle stats answer with the dashboard, fill in the rest beside it, and hold still while they load |
| [0534](0534-local-mode-tabs-above-both-modes.md) | The Over the board page's mode tabs sit above the page in both modes |
| [0535](0535-lichess-game-status-meanings.md) | Lichess's game status is read by its own names and meanings, keeping one KChess does not know |
| [0536](0536-setup-draw-counts-replayed-moves-as-given.md) | A setup's repetition and fifty-move count reads its replayed moves as given |
| [0537](0537-validator-patterns-hand-written.md) | The validators' patterns are hand-written matchers, with generated Unicode tables |
| [0538](0538-contracts-wire-conventions.md) | The contracts' types follow one set of wire conventions, and the domain owns the unions it reads |
| [0539](0539-account-call-reply-or-needs-reconnect.md) | A call made as a Lichess account answers its result, or `{ needsReconnect: true }` |
| [0540](0540-clock-speed-from-lichess-estimate.md) | Every clock's speed comes from Lichess's estimate and bounds in one domain module |
| [0541](0541-core-connections-current-alert-owner-and-routing.md) | A call carries its connection in a task-local; one window owns alerts and host requests go to a client that declared the capability |
| [0542](0542-windows-installer-upgrades-in-place.md) | The Windows installer upgrades any earlier KChess installation in place, under the Electron app's names |
| [0543](0543-recognise-picture-decoding.md) | A board picture is decoded by each named format's own decoder, within limits, and scaled to 1,600 pixels |
| [0544](0544-theme-presets-and-derived-colours.md) | Theme presets are OpenChamber's palettes reduced to KChess's colours, and a palette's missing colours are mixed from its background, text and primary |
| [0545](0545-nested-scroll-swipe-decided-once.md) | A scroll area inside a scrolling page decides each swipe once, as it begins |
| [0546](0546-services-write-through-one-ordered-writer.md) | Each service writes to the core through one ordered writer off the UI thread, whose quit flush retries refused writes and whose read flush does not |
| [0547](0547-lichess-pages-sharing-a-link-shape.md) | A Lichess page whose address has a link's shape is named and read as no link |
| [0548](0548-bulk-simulation-finds-pairing-fixes.md) | The bulk pairing simulation schedules as the app's page does and finds each pairing fix within its first hundred seeds |
| [0549](0549-json-read-through-domain-decode-blocks.md) | JSON is read into typed records through the domain's `decode` building blocks |
| [0550](0550-mac-app-store-package-sandboxed.md) | The Mac App Store package is the Developer ID app run in the App Sandbox, its programs only inheriting it |
| [0551](0551-kchess-cli-review-waits-on-the-cores-key.md) | kchess-cli's `review` waits for the review under the key the core stores it under, and ends on its failure or cancellation |
| [0552](0552-update-signed-as-the-running-app.md) | An update must be signed as the running app is: same signer, same app, through Apple's chain on macOS |
| [0553](0553-auto-interface-size-designed-for-a-1440p-workspace.md) | Auto interface size is 100% up to a 1440p-sized workspace, then the step that keeps the interface's share of the screen |
| [0554](0554-http-compression-benchmark.md) | The gzip benchmark compares the client without and with gzip on a Lichess-shaped stand-in and on lichess.org |
| [0555](0555-build-downloads-pinned-by-version-and-digest.md) | Every file the build downloads is pinned by version and SHA-256 in one list that a weekly check compares with upstream |
| [0556](0556-page-tests-import-by-name.md) | A page's test module imports the page's items by name, not with `super::*` |
| [0557](0557-event-editions-and-fide-performance.md) | An event's edition is its games no 60-day gap separates, and performance follows FIDE's table |
| [0558](0558-wire-schema-checked-in-shapes-only.md) | The wire schema is checked in, holds shapes only, and lists the written form only where it differs |
| [0559](0559-fairy-stockfish-built-from-pinned-source.md) | Fairy-Stockfish is built from its pinned source, for the app's macOS minimum, with Git's Bash and MinGW on Windows |
| [0560](0560-time-use-from-clock-comments.md) | Time use counts no increment on a side's first move, and short of time is under a tenth of the start |
| [0561](0561-updater-tests-serialise-processes-and-lock-checks.md) | Updater tests that start processes or check a lock is free run one at a time |
| [0562](0562-core-answers-compared-with-recorded-bytes.md) | Core tests compare a method's answer with its recorded JSON bytes |
| [0563](0563-page-opened-after-a-wait-leaves-the-keys.md) | A page opened after a wait leaves the keys where the person has put them since |
| [0564](0564-puzzle-attempt-log.md) | The puzzle attempt log is append-only, outlives the puzzles, derives its totals on read, and is read through its indexes |
| [0565](0565-line-between-search.md) | The moves between an export and the TV position are found by a bounded search that offers one line or none |
| [0566](0566-correspondence-reply-from-a-notification.md) | A correspondence move typed in its notification is confirmed before it is sent |
| [0567](0567-local-transport-admits-this-user-alone.md) | The core's local connection admits this user alone, and a client refuses a pipe another user owns |
| [0568](0568-saved-runs-latest-request-wins.md) | A page's saved runs keep only the latest read or save's answer |
| [0569](0569-run-detail-drops-non-finite-numbers.md) | A run's detail drops a number that is not finite before it is saved |
| [0570](0570-study-command-wire-meanings.md) | A study command's optional `id` chooses between a new study and a stored one, and its undo commands take back what the removal answered |
| [0571](0571-store-notes-plain-text-app-store-connect-takes.md) | Release notes reach App Store Connect as plain text it takes, checked before the tag |
| [0572](0572-archive-unpacking-refuses-whole.md) | Downloaded archives unpack only regular files and folders, inside the target and a budget, or not at all |
| [0573](0573-shipped-crates-attributed-and-licensed.md) | Every shipped dependency is named in the notices, and every package carries the license text of each crate compiled into it |
| [0574](0574-rules-corpus-pins-typescript-answers.md) | Every rules method answers as the TypeScript suites recorded, pinned by a digest corpus |
| [0575](0575-xtask-reads-and-writes-deb.md) | The release tooling writes and reads `.deb` packages itself, root-owned, with xz program files |
| [0576](0576-two-finger-swipe-between-pages.md) | A two-finger swipe goes back or forward a page, decided by the trackpad's touch phases |
| [0577](0577-uci-info-lines-read-without-panicking.md) | A UCI `info` line is read without panicking, and only an exact score with a PV is taken |
| [0578](0578-puzzles-wire-meanings.md) | The puzzles' wire types carry meanings, units and Lichess's behaviour their names do not show |
| [0579](0579-whats-new-shown-once-per-profile.md) | What's new shows each release's notes once per profile, tracked by a forward-only view preference |
| [0580](0580-running-in-the-background.md) | Closing the last window keeps KChess running only where something shows it runs |
| [0581](0581-sidebar-lichess-game-mark.md) | The Lichess game's mark is a dot in a round halo beside Play, and a ringed dot on the rail icon's corner |
| [0582](0582-frame-benchmark-drives-and-measures-the-app.md) | The frame benchmark drives the app through its own methods and measures what a person meets |
| [0583](0583-core-error-message-detail-and-cause.md) | A core error tells a person its message, the log its detail, and keeps its cause in-process only |
| [0584](0584-core-host-requests-bounded-and-answered-by-the-asked-client.md) | A core's host request is bounded, refused once the core closes, forgotten however its wait ends, and answered only by the client it was sent to |
| [0585](0585-engine-wire-meanings.md) | Engine lines are scored from White's side, an analysis sends its history, and the engine status's empty fields have a meaning |
| [0586](0586-lookups-wire-meanings.md) | The position lookups' wire types carry Lichess's verdicts, each database's filters and meanings of absence |
| [0587](0587-app-shortcuts-follow-each-platform.md) | The app's shortcuts take each platform's own keys, bound through `KeyBinding::load` |
| [0588](0588-window-actions-run-after-dispatch.md) | An action on the window in front runs just after the dispatch that brought it |
| [0589](0589-closing-a-window-saves-first-and-only-kchess-quits.md) | Closing a window saves first, and only KChess decides that closing the last one quits |
| [0590](0590-title-bar-update-button.md) | The title bar's update button stays out of a real-time game and keeps its right edge still |
| [0591](0591-study-commands-newer-than-the-rules-corpus.md) | Study commands added after the rules corpus was recorded are told apart before the recorded ones |
| [0592](0592-database-guess-latest-game-wins.md) | The Database page opens only the game asked for last to guess its moves |
| [0593](0593-app-follows-each-platforms-app-lifecycle.md) | The app opens no console on Windows and lives on without a window on macOS |
| [0594](0594-app-models-start-in-dependency-order.md) | The app's models start in the order they read each other |
| [0595](0595-tablebase-tables-opened-on-a-blocking-thread.md) | The offline tablebases are opened on a blocking thread |
| [0596](0596-corpus-sessions-replay-recorded-read-protocol.md) | The corpus drives the typed game sessions through the recorded read-by-read protocol |
| [0597](0597-analysis-move-list-scoresheet.md) | The analysis move list is a scoresheet, its variations in blocks under the row they branch from |
| [0598](0598-books-pages-drawn-near-the-page-read.md) | A book's pages are drawn just around the page read, mostly ahead, and kept a little further |
| [0599](0599-broadcast-organising-wire-meanings.md) | Broadcast organising and standings types carry Lichess's units, formats and meanings of absence |
| [0600](0600-voice-recognizer-one-helper-serialized-requests.md) | The core keeps one voice helper, started on demand, and drops it when a request goes wrong |
| [0601](0601-arena-schedule-laid-out-as-on-lichess.md) | The arena schedule lays out its bars the way Lichess does |
| [0602](0602-clock-press-key-starts-a-standing-clock-as-start-does.md) | The chess clock's press key starts a standing clock as Start does |
| [0603](0603-knight-paths-best-per-level-and-length-timed-only.md) | A knight-paths run keeps a best per level and length, and only when timed |
| [0604](0604-analysis-practice-lasts-while-its-game-or-review-is-on-the-board.md) | Practice on the analysis board lasts while its game, or the review shown, is on the board |
| [0605](0605-database-search-waits-for-typing-and-drops-the-last-games.md) | The database page searches once typing settles and drops the last search's games at once |
| [0606](0606-engine-identity-keeps-cached-analyses-apart.md) | An engine's identity keeps analyses cached by one engine from another's |
| [0607](0607-explorer-failure-recovery.md) | The explorer's failure line offers the way out where the player is |
| [0608](0608-game-history-entry-lifecycle.md) | A session's Game history entry starts at its first move, and is closed, stopped or removed by the archive |
| [0609](0609-lichess-stream-bodies-read-in-bounded-lines.md) | Lichess stream bodies are read in bounded lines, without panics, releasing the connection on every exit |
| [0610](0610-voice-history-ranks-ties-newest-first.md) | Voice history ranks equal mishearings newest first, in the order the log is read |
| [0611](0611-one-game-read-from-the-table.md) | A game or a position is looked up by its key without planning the read again |
| [0612](0612-restore-defaults-keeps-the-chosen-engine.md) | Restore defaults puts a category's settings back as a new profile has them, with Undo rather than a question, and keeps the chosen engine |
| [0613](0613-app-review-store-reconciles-reads-with-events.md) | The app keeps the reviews seen lately in memory and re-reads them after a reconnect without overwriting what streamed in |
| [0614](0614-headless-page-benchmarks-over-a-full-profile.md) | The headless page benchmarks run over a profile filled to the library's limits |
| [0615](0615-bulk-pairing-scheduled-once-and-settled.md) | A bulk pairing is scheduled once with its players' own logins, and a lost answer is settled from the account's pairings |
| [0616](0616-stockfish-download-asks-for-room.md) | A Stockfish download asks the disk for 200 MB of room |
| [0617](0617-review-store-reads-unreadable-rows-leniently.md) | A stored review that cannot be read reads as none, and a summary that cannot be read is worked out again |
| [0618](0618-online-board-stream-events-read-once-and-sent-typed.md) | An online game's stream events are read once, leniently, and sent on typed |
| [0619](0619-controls-caught-up-after-the-update.md) | Controls that need the window are caught up once the update under way ends |
| [0620](0620-icon-names-written-as-literals.md) | An icon's name is written as a whole string literal |
| [0621](0621-kchess-ui-logs-through-the-apps-logger.md) | kchess-ui logs through the logger the app gives it, and to stderr without panicking |
| [0622](0622-part-cached-view.md) | A part of a view is drawn as a cached view of its own |
| [0623](0623-pasted-position-castling-chess960.md) | A position that castles from unusual squares starts a Chess960 game |
| [0624](0624-crashes-leave-a-line-in-the-log.md) | A panic is logged with its backtrace, and a run that ended without quitting is found by a marker no running app holds |
| [0625](0625-game-row-columns-one-line.md) | A game row's columns keep their text on one line, at widths that fit their longest label |
| [0626](0626-recognise-diagrams-found-on-a-book-page.md) | A book page's diagrams are found as roughly square patches of ink, each then located as a picture of its own |
| [0627](0627-watch-page-asks-for-one-feed-at-a-time.md) | The Watch page asks for a feed only once the one before has answered, and stops only the sessions it knows of |
| [0628](0628-lichess-keys-kept-as-sent.md) | A key Lichess names a value by is kept as Lichess sent it, known or not |
| [0629](0629-chatgpt-connection-written-over-what-is-stored.md) | The ChatGPT connection is changed on the copy stored now, under the renewal lock, and an unreadable one is never written over |
| [0630](0630-palette-page-commands-read-when-shown.md) | The palette reads the page's commands each time it shows its results, and keeps the rest while choosing |
| [0631](0631-study-bar-chapter-changes-wait-for-the-board.md) | A chapter change from the study bar waits for the board's save, and opens its result only over a board that has not moved on |
| [0632](0632-lichess-external-engine-secrets-and-host.md) | A Lichess external engine's secrets stay in the core, and the engine host is reached through a trait with no login |
| [0633](0633-tournament-timeline-keeps-finished-arenas-and-team-events-once.md) | The tournament timeline keeps recently finished arenas, lists a team's arena once and names a failing team once |
| [0634](0634-otb-clock-monotonic-milliseconds.md) | The chess clock counts milliseconds on a monotonic time its caller passes in, its top face the player across the table |
| [0635](0635-studies-table-migration-and-whole-read.md) | Studies move to the `studies` table once, marked by version 3, and a read that cannot read every row refuses them all |
| [0636](0636-select-choice-known-by-value.md) | A select's entry is known by its value, not its label |
| [0637](0637-study-card-picture-and-rows.md) | A study card rounds its own picture and keeps a fixed number of detail rows |
| [0638](0638-online-add-time-where-lichess-gives-it.md) | A live game offers "+15 seconds" only where Lichess gives time |
| [0639](0639-online-live-row-holds-still.md) | Takeback and Offer draw keep their places in the live game's row |
| [0640](0640-computer-player-lines-show-the-live-turn.md) | On the computer page, the running clock shows the live game's turn, and the avatar's outline only in an untimed game |
| [0641](0641-history-account-lists-read-as-their-account.md) | The History page's bookmarks and imported games belong to the account they were read as |
| [0642](0642-release-checksums-read-by-one-parser.md) | The release tooling and the app read checksums, their signature and the release key through one parser, which accepts exactly `sha256sum`'s two line forms |
| [0643](0643-lichess-pictures-from-either-picture-host.md) | Pictures are taken from either of Lichess's picture hosts, over https only |
| [0644](0644-usage-counted-in-memory-and-written-every-five-seconds.md) | Network usage is counted in memory per account and kind, and written at most every five seconds |
| [0645](0645-icons-drawn-for-each-size.md) | Icons are Fluent UI System Icons drawn for each size, and KChess's own drawings are filled 16 px outlines |
| [0646](0646-snap-packed-on-the-ci-runner.md) | CI packs the Snap on its own Ubuntu 24.04 runner, as root, in snapcraft's destructive mode |
| [0647](0647-quick-pick-ranks-word-starts-and-whole-names.md) | Quick Pick ranks word starts, whole names and labels first, and highlights the text's own characters |
| [0648](0648-settings-host-hooks.md) | Settings reaches what only the app has through a `Host` global the app sets |
| [0649](0649-online-idle-stream-account.md) | The idle event stream is kept for a tournament's player first, and an unknown tournament list leaves it as it is |
| [0650](0650-arena-summary-fills-what-lichess-leaves-out.md) | An arena's summary fills in what Lichess leaves out: its status from Lichess's numbers, a whole FEN for its featured game, its end from its start and length |
| [0651](0651-engine-budget-one-lease.md) | The engine budget is one lease at a time, and a higher priority takes it at once |
| [0652](0652-novelty-first-move-no-game-played.md) | A line's novelty is its first move no game of the databases played, its own game left out |
| [0653](0653-window-reopens-where-its-title-strip-shows.md) | The window reopens where it was left while a display still shows its title strip, and saves its place half a second after it settles |
| [0654](0654-app-look-held-by-source-scans.md) | Ticking times use tabular figures, selects are named where built, and the look and feel is read in one call |
| [0655](0655-app-store-review-left-alone.md) | A Mac App Store release is not submitted while App Review still holds another version |
| [0656](0656-app-log-never-fails-the-app-and-logs-dropped-failures.md) | The app's log never fails the app, and a failure nobody returns is logged with its cause and caller |
| [0657](0657-database-page-leaves-download-notices-to-the-asking-page.md) | The Database page says nothing of a tournament or broadcast download: the page that asked does |
| [0658](0658-watch-chat-read-on-a-timer.md) | The Watch page reads a watched game's chat every 15 seconds while it goes on and once after it ends, and only the latest read counts |
| [0659](0659-fide-players-read-from-lichess-and-cached-outside-accounts.md) | FIDE players are read from Lichess's encoding and cached outside every account |
| [0660](0660-computer-random-draw-falls-back-to-clock.md) | The computer player's random draw falls back to the clock when the system has no randomness |
| [0661](0661-core-source-scans.md) | The core's source scans read every core crate by name, leave out its tests' helpers, and read a split method chain as one |
| [0662](0662-gamedb-opening-report-lines-and-strongest-games.md) | The opening report follows each main line while its top move is common, and finds the strongest games through the opening tree |
| [0663](0663-notification-centre-wire-meanings.md) | The notification centre keeps each notification once by its key, and its panel opens over the page |
| [0664](0664-teams-wire-meanings.md) | The teams' wire types carry Lichess's units, numbering and meanings their names do not show |
| [0665](0665-voice-runtime-staged-beside-the-helper.md) | The voice runtime is staged as one folder beside the helper, thinned and completed for each platform, and restaged only when the helper is newer |
| [0666](0666-broadcast-directory-cards-and-rows.md) | The broadcast directory shows live and coming tournaments as cards with Lichess's covers, and finished ones as compact rows |
| [0667](0667-analysis-import-opens-lichess-links-as-lichess-and-drops-dismissed-fetches.md) | A Lichess link imported onto the analysis board opens as Lichess shows it, and a fetch the player dismissed is dropped |
| [0668](0668-analysis-threat-is-a-null-move-searched-on-its-own.md) | The analysis threat is the best line after a null move, searched as a position of its own |
| [0669](0669-game-result-written-as-its-pgn-string.md) | A game's result is one type written as its PGN string, so fields that were strings read and write as before |
| [0670](0670-calendar-ecmascript-dates.md) | Dates are read and written in ECMAScript's date-time format, proleptic Gregorian, in years -9999 to 9999 |
| [0671](0671-one-core-per-profile-claim.md) | One core per profile: a claim in this process and an OS lock on a file in the profile, freed as the core closes |
| [0672](0672-settings-dialog-below-the-top-bar.md) | Settings is a dialog below the top bar, and its rounded corners are kept by what it holds |
| [0673](0673-cli-adds-its-fix-to-core-advice.md) | The command line follows a core error's advice with its own way to the same fix |
| [0674](0674-dialogs-centred-at-once-from-a-key.md) | A dialog opens centred over the dimmed page, at once from a key, and an error never moves its buttons |
| [0675](0675-palette-closes-on-blur.md) | The palette closes when it loses the keys, and typing opens it only while it has them |
| [0676](0676-figures-written-as-lichess-and-small-shares.md) | Time controls name fractions of a minute as Lichess does, and a share under 10% keeps one decimal |
| [0677](0677-arena-form-start-and-name.md) | The arena form offers a start at least an hour ahead, rounded up, and edits the name without Lichess's " Arena" |
| [0678](0678-guess-db-list-holds-still.md) | Guess the move's list of database games keeps one height whatever it holds |
| [0679](0679-pasted-text-read-in-one-place.md) | Pasted or dropped text is read in one place, as a link first, then moves, then a position |
| [0680](0680-today-counts-only-what-can-be-practised.md) | Today's practice counts only what can be practised now, from studies still saved and drills the app still has |
| [0681](0681-lichess-engine-provider-edits.md) | A Lichess engine provider's secret is saved before Lichess hears of it, and its state changes one at a time |
| [0682](0682-scripted-voice-helper.md) | The scripted voice helper takes its behaviour from its model folder and logs each request in one write |
| [0683](0683-following-alerts-read-players-status.md) | Following alerts read the followed players' status every minute and tell only games started since |
| [0684](0684-synced-games-wire-meanings.md) | The synced games' wire types carry meanings their names do not show |
| [0685](0685-account-menu-opens-above-its-button.md) | The account menu opens above its button, across the sidebar or centred on the rail, and lists accounts only when there are several |
| [0686](0686-pager-shows-a-window-of-pages.md) | A pager shows the first, last and neighbouring pages with gaps, so any number of pages keeps one short row |
| [0687](0687-release-key-made-once-and-checked-before-signing.md) | The release key is made once, its secret kept outside the repository, and a signature is checked against the committed key before it is written |
| [0688](0688-game-sounds-drawn-in-code.md) | The game-end, berserk and explosion sounds are drawn in code, the same at every start, as loud as the move clips |
| [0689](0689-drill-row-under-the-board-keeps-its-height-and-its-clicks.md) | A drill's row under the board keeps its height when empty, and its square box keeps its clicks from the page |
| [0690](0690-analysis-edit-history.md) | The analysis board's Undo records the tree as it settles after each change |
| [0691](0691-analysis-move-notes.md) | A move's notes sit under the move list and show its comment without the commands it keeps |
| [0692](0692-core-download-addresses.md) | The core's large downloads are addressed in one place, which a test origin replaces whole |
| [0693](0693-online-session-epoch-and-events.md) | The online session follows Lichess's streams, drops what an older session sends, and debounces its ongoing-games event |
| [0694](0694-windows-executable-resources-and-stack.md) | The Windows executable carries its icon and version resources, written by number, and an 8 MiB main-thread stack |
| [0695](0695-board-size-handle-measures-from-the-press.md) | The board's size handle measures a drag from the press and takes no press from the square under it |
| [0696](0696-host-callbacks-never-block-and-failures-logged-once.md) | The core's host callbacks never block, and a service's failures reach the log once through `logged` |
| [0697](0697-gamedb-scale-measured-by-hand.md) | The game database's scale test runs by hand on a real Lichess file and samples memory beside each import phase |
| [0698](0698-session-document-meanings.md) | A page's saved session is one document per session kind, and its fields keep these meanings |
| [0699](0699-lichess-unknown-write-settled-by-reading.md) | A Lichess write whose outcome is unknown is settled by reading Lichess, never by sending it again |
| [0700](0700-voice-log-keeps-newest-5000.md) | The voice log keeps its newest 5,000 entries |
| [0701](0701-reduced-motion-follows-the-system.md) | Reduced motion follows the system's setting, read at start and whenever a window becomes active, unless the app has fixed it |
| [0702](0702-xtask-engines-answers-a-kept-stockfish.md) | `cargo xtask engines` fetches Stockfish through the core's installer, and answers a folder that holds the pinned release without building it |
| [0703](0703-ai-wire-meanings.md) | An AI explanation request names the move played and the engine's lines around it, and the ChatGPT connection's empty fields have a meaning |
| [0704](0704-analysis-board-follows-one-path.md) | A change and a reopened session bring the analysis board's views up to date through one step |
| [0705](0705-online-page-side-lists.md) | The online page's side lists read Lichess's challenge colour from the challenger, show ratings without a fraction and keep the bots last |
| [0706](0706-local-run-scores.md) | Local run scores stay on this computer, kept as earlier builds wrote them |
| [0707](0707-online-wire-meanings.md) | Online play's wire types say what a start began, see a game in progress from the account's side, and seat a game link's openers |
| [0708](0708-electron-leftovers-cleaned-by-name.md) | Clean up removes only Chromium's own files, by name, from the profile the Electron app shared |
| [0709](0709-layout-audit-checks-reachable-controls.md) | The layout audit checks every control a person can reach, at three window sizes |
| [0710](0710-recognise-tests-encode-png-directly.md) | kchess-recognise's tests write PNG through the PNG encoder itself, not `write_to` |
| [0711](0711-client-clock-follows-lila.md) | The online clock follows lila's clockCtrl: the server's times rule, the client counts from them, and every step takes `now` |
| [0712](0712-endgame-drill-wire-meanings.md) | Endgame drills' wire types carry fixed meanings |
| [0713](0713-no-slow-call-while-a-frame-draws.md) | No call that waits outside the main thread runs while a frame draws, and the end-to-end tests fail on one |
| [0714](0714-sounds-and-voice-crate-beside-the-board.md) | Sounds and voice live in their own crate beside the board crate |
| [0715](0715-battery-power-read-from-each-os.md) | Battery power is read from each OS's own source, and a computer that cannot tell reads as plugged in |
| [0716](0716-player-names-group-only-when-sure.md) | A database's spellings of one player's name are grouped only when the first given names cannot belong to two players |
| [0717](0717-figurine-notation-changes-only-what-is-shown.md) | Figurine notation changes only what is shown, drawing the board's piece set in the text's colour |
| [0718](0718-online-chat-docked-over-the-game.md) | The online game chat is a dock over the page's bottom corner, its unread count kept outside drawing |
| [0719](0719-voice-attempt-wire-meanings.md) | A logged voice phrase's wire fields carry fixed meanings |
| [0720](0720-database-page-download-row.md) | The Database page's download row keeps three weights, and Manage is always in it |
| [0721](0721-shell-and-lists-build-beside-the-board.md) | The shell and the lists build beside the board, so whether a page has the keys is decided without it |
| [0722](0722-reentrant-update-lint-skips-async.md) | The reentrant-update lint ignores async closures and blocks inside an update |
| [0723](0723-setting-undo-notice-autohides.md) | A setting's Undo notice hides on its own |
| [0724](0724-xtask-test-only-items.md) | A crate the app's tests build holds no test-only item but a test module |
| [0725](0725-watch-page-retry-and-toolbar-row.md) | The Watch page offers a retry only for a feed that dropped, and gives an open broadcast's toolbar its own row |
| [0726](0726-lichess-race-results-reload.md) | A running Lichess race's results are read again a second after it ends |
| [0727](0727-kchess-page-analysis-chart-rounded-corners.md) | The evaluation chart rounds its own corners |
| [0728](0728-library-delete-chapter-on-lichess.md) | A chapter is deleted on Lichess only while the study is as it was downloaded, and the study is linked again afterwards |
| [0729](0729-release-version-format.md) | A release version is YEAR.MONTH.COUNTER without zero padding, and only that form is read |
| [0730](0730-store-json-text-keeps-earlier-bytes.md) | Stored JSON text keeps the bytes earlier releases wrote |
| [0731](0731-speech-model-download-asks-for-250-mib.md) | The offline speech model download asks the disk for 250 MiB of room |
| [0732](0732-test-waits-ceiling.md) | The tests' shared waits poll every 10 ms and fail after a generous ceiling |
| [0733](0733-team-text-limits.md) | Team text arguments carry Lichess's limits |
| [0734](0734-uci-handshake-deadline-tests.md) | UCI lifecycle tests wait for the engine's handshake with the core's own deadline |
| [0735](0735-zstd-decodes-every-frame.md) | Zstandard streams are decoded over ruzstd, frame by frame, with checksums verified |
| [0736](0736-gpui-dock-icon-set-at-runtime.md) | The macOS Dock icon is set at runtime, and other systems take it from the package |
| [0737](0737-gpui-profile-test-data-dir.md) | A test's profile is a thread-local, not KCHESS_USER_DATA_DIR |
| [0738](0738-the-engines-never-build-the-lichess-client.md) | The engines never build the Lichess client: `kchess-core` hands them what they need of it |
| [0739](0739-challenge-answered-not-found-leaves-the-inbox.md) | An answer to a challenge that Lichess no longer has takes it out of the inbox |
| [0740](0740-kchess-core-lichess-test-binary.md) | The Lichess service's integration tests are one test binary in its own crate |
| [0741](0741-panics-reach-the-host-log.md) | Panics are sent to the host's log through a weak, try-locked host |
| [0742](0742-the-core-and-store-integration-tests-are-one-binary-each.md) | The core's and its services' integration tests are one test binary each |
| [0743](0743-library-documents-live-in-the-domain-and-built-in-data-panics.md) | Library documents live in the domain, and unreadable built-in data panics |
| [0744](0744-setting-a-team-battles-teams-sends-every-team.md) | Setting a team battle's teams sends every team |
| [0745](0745-release-executables-archive-is-checked-whole-before-any-is-replaced.md) | The release executables archive is unpacked aside and checked whole before any executable is replaced |
| [0746](0746-an-analysis-is-cached-under-its-root-position-and-its-moves.md) | An analysis is cached under its root position and its moves |
| [0900](0900-fluent-message-catalog-and-pseudo-locale.md) | The interface's words live in one Fluent catalog, with a pseudo-locale the layout audit runs |
| [0901](0901-right-to-left-layout.md) | The layout reads right to left through logical edges and direction-following rows |
| [0902](0902-german-and-arabic-drafts-and-the-language-setting.md) | German and Arabic ship as machine drafts, chosen from the system or in Settings |
| [0903](0903-pages-relabel-themselves-when-the-language-changes.md) | Pages relabel themselves when the language changes |
| [0904](0904-core-messages-carry-ids.md) | Core messages carry ids the app words |
| [0905](0905-domain-sentences-and-kept-failures-are-said.md) | kchess-domain's sentences and the pages' kept failures are `Said` |
| [0906](0906-argument-check-refusals-are-said.md) | The contracts' argument-check refusals are `Said` |
| [0907](0907-a-lesson-visit-search-stops-at-20000-positions.md) | A lesson's visit search stops at 20,000 positions, and says so |
| [0908](0908-managed-stockfish-suspends-every-core-using-its-folder.md) | Replacing managed Stockfish suspends every core that uses its folder |
| [0909](0909-the-game-import-name-cache-is-bounded-by-memory.md) | The game database import's name cache is bounded by 32 MiB, first come first kept |
| [0910](0910-the-explorer-replays-games-in-batches-of-1024.md) | The explorer hands its replaying threads 1,024 games at a time, as measured |
| [0911](0911-a-check-for-a-game-leaves-an-open-seek-alone.md) | A check for a game in progress leaves an open seek or challenge alone |
| [0912](0912-choosing-the-engine-changes-only-the-engine-path.md) | Choosing the engine changes only the engine path, under the settings writer |
| [0913](0913-a-game-controller-steps-on-typed-inputs-and-numbers-its-effects.md) | A game controller steps on typed inputs and numbers the effects it issues |
| [0914](0914-a-session-owner-revokes-intake-before-it-cancels.md) | A session owner revokes intake before it cancels, and closes once |
| [0915](0915-controllers-are-replayed-by-a-seeded-synchronous-simulator.md) | Controllers are replayed by a seeded, synchronous simulator |
| [0916](0916-the-local-page-drives-the-local-controller.md) | The local page drives the local controller |
| [0917](0917-a-subscription-is-a-revised-snapshot-followed-by-newer-revisions.md) | A subscription is a revised snapshot followed by newer revisions |
| [0918](0918-a-client-bounds-its-events-and-pending-calls.md) | A client bounds its events and its pending calls |
| [0919](0919-a-live-move-names-the-position-it-was-made-from.md) | A live move names the position it was made from |
| [0920](0920-an-observer-reads-the-online-state-and-joins-a-running-check.md) | An observer reads the online state and joins a running check |
| [0921](0921-windows-share-a-live-read-of-the-same-call.md) | Windows share a live read of the same call |
| [0922](0922-the-online-page-follows-numbered-online-states.md) | The online page follows numbered online states |
| [0923](0923-background-work-is-a-numbered-job-with-an-owner.md) | Background work is a numbered job with an owner |
| [0924](0924-background-work-is-admitted-within-a-share-of-each-resource.md) | Background work is admitted within a share of each resource |
| [0925](0925-a-scored-result-is-saved-under-a-key-and-resent.md) | A scored result is saved under a key and resent |
| [0926](0926-the-online-page-reads-its-phase-from-the-online-model.md) | The online page reads its phase from the online model |
| [0927](0927-the-core-follows-the-online-game-and-numbers-its-facts.md) | The core follows the online game and numbers its facts |
| [0928](0928-a-client-joining-a-live-game-starts-no-recovery.md) | A client joining a live game starts no recovery |
| [0929](0929-the-computers-turn-is-planned-in-the-domain.md) | The computer's turn is planned in the domain |
| [0930](0930-the-core-runs-the-online-game-and-windows-only-show-it.md) | The core runs the online game and windows only show it |
| [0931](0931-a-saved-document-is-checked-by-its-content.md) | A saved document is checked by its content, and a repeated save is accepted |
| [0932](0932-the-computer-game-runs-in-a-controller.md) | The computer game runs in a controller, and only its own search can answer it |
| [0933](0933-pages-keep-drawing-and-the-games-crate-keeps-rules-of-a-session.md) | A page draws a session; what the session does lives in kchess-games |
| [0934](0934-upgrade-steps-keep-the-order-they-shipped-in.md) | Upgrade steps keep the order they shipped in |
| [0935](0935-client-queues-reserve-recovery-and-cancellation.md) | Client queues reserve recovery and cancellation |
| [0936](0936-live-moves-and-subscriptions-survive-delayed-replies.md) | Live moves and subscriptions survive delayed replies |
| [0937](0937-dependabot-pull-requests-join-the-merge-queue.md) | Dependabot's pull requests join the merge queue by themselves, except gpui-kit's |
| [0938](0938-macos-runs-in-the-merge-queue-and-main-trusts-its-tests.md) | A pull request's macOS jobs run in the merge queue, and main does not test the queue's tree again |
| [0939](0939-the-queue-runs-one-batch-and-packages-nothing-again.md) | The merge queue tests one batch at a time and packages nothing again, and a change outside the build runs no platform tests |
| [0940](0940-a-scheduled-checks-issue-names-what-failed-and-stress-closes-after-five-passes.md) | A scheduled check's issue names what failed, and Stress's closes after five passes in a row |
| [0941](0941-xtask-ci-times-says-why-a-green-run-took-another-attempt.md) | `ci-times` says why a green run took another attempt |
| [0942](0942-a-new-lockfile-warms-no-package-cache.md) | A push to main warms the package caches only when it leaves them nothing to restore |
| [0943](0943-ci-holds-the-main-threads-share-of-launch.md) | CI holds the main thread's share of launch to its budget, and reports the wall clock without one |
| [0944](0944-linux-packages-build-on-ubuntu-22-04.md) | Linux packages build on Ubuntu 22.04, and the Snap packs from the same executables on 24.04 |
| [0945](0945-the-app-opens-files-sockets-and-programs-only-where-listed.md) | The app opens files, sockets and programs only in the files a rule lists |
| [0946](0946-a-source-file-ships-at-most-1000-lines.md) | A source file ships at most 1,000 lines outside its tests |
| [0947](0947-a-shared-decision-number-is-linked.md) | A mention of a decision number that several records share links the record it means |
| [0948](0948-similar-games-and-playing-style.md) | Similar games are ranked by men and pawns, and a playing style is measured against others' games |
| [0949](0949-deep-analysis-and-training-questions-live-in-the-game.md) | Deep analysis and training questions are written into the game itself |
| [0950](0950-a-pdf-draws-its-text-as-outlines.md) | A game's PDF draws its text as outlines and holds only what KChess wrote |
| [0951](0951-moves-are-spoken-by-the-systems-voice.md) | Moves are spoken by the system's voice, played by KChess, with the microphone deaf meanwhile |
| [0952](0952-fsrs-schedules-lines-runs-and-puzzles.md) | FSRS schedules repertoire lines, endgame runs and puzzles |
| [0953](0953-skewers-and-discovered-attacks-are-detected.md) | Skewers and discovered attacks are detected, named and counted |
| [0954](0954-games-are-sorted-by-how-exciting-they-are.md) | Games are sorted by how exciting they are, without an engine |
| [0955](0955-five-more-languages-ship-as-machine-drafts.md) | Spanish, French, Portuguese, Russian and Hindi ship as machine drafts |
| [0956](0956-linux-packages-start-on-glibc-2-34.md) | The Linux packages start on glibc 2.34, so on RHEL 9 and its rebuilds |
| [0957](0957-maia-plays-and-explains-like-people-of-a-rating.md) | Maia plays like people of a rating, and says how many of them find a move |
| [0958](0958-the-analysis-panel-can-have-its-own-window.md) | The analysis panel can have its own window, beside one main window |
| [0959](0959-repertoire-holes-are-ranked-by-how-often-they-are-met.md) | Repertoire holes at a rating are looked up most likely first |
| [0960](0960-puzzle-sets-keep-their-puzzles-and-their-rounds.md) | A puzzle set keeps its own puzzles, and its rounds stay out of puzzle progress |
| [0961](0961-cloud-containers-start-from-mains-build.md) | A cloud container starts from main's build |
| [0961](0961-the-analysis-move-list-makes-only-the-moves-in-view.md) | The analysis board's move list makes only the moves in view |
| [0962](0962-the-page-in-view-loads-again-once-lichess-answers.md) | The page in view loads again once Lichess answers |
| [0963](0963-own-boards-and-pieces-are-pictures-the-core-keeps.md) | A player's own board and pieces are pictures the core keeps, named by what they hold |
