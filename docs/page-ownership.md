# Page ownership ledger

What each page reads, whether that read is shared with other windows, what it keeps as its own
draft, and how each listener it holds ends. It is the J1 record of the KChess 2.0 plan; update
it when a page starts or stops following shared state.

A read is one of:

- **Query**: a one-shot `AppCore::request`, answered once and kept by the page until it asks
  again. Used for bounded data read when the page opens, or when `profile:changed` names one of
  the areas the call reads (`#[reads(..)]` in `core_api!`).
- **Shared**: state every window sees, followed as a revised snapshot (`Follow`, ADR 0917) or a
  live read shared by every window showing it (`Live`, ADR 0921).
- **Connection**: state the core keeps for this window's connection only (engine searches,
  watched games), started by the page and stopped when it lets go or the connection ends.
- **Derived**: worked out in the page from what it already holds (`kchess-domain`).
- **Draft**: the page's own unsaved edit, saved through a call that names what it was based on.

Every listener a page holds is a GPUI subscription made from the page's own `Context`, so it
ends when the page entity is released. Opening every page again and again leaves no more of them:
`pages_revisited_leave_nothing_more_listening`, run with leak detection, counts what is alive. The state shared by every window is held once per app,
in a global entity whose listeners are made once at start-up and live as long as the app: the
online state (`kchess_page_online::state`), the network state (`kchess_ui_app::network`),
background jobs (`kchess_ui_app::jobs`) and the live game.

| Page | Shared | Connection | Query | Draft | Recovery hook |
| --- | --- | --- | --- | --- | --- |
| analysis | — | engine search (`Analysis`), what it searches decided by `kchess_games::analysis` (ADR 0933) | studies, explorer, cloud evaluation, game imports | the move tree and annotations until saved to a study | `Reconnected` restarts the search; tested |
| books | — | engine search (`Analysis`) | the book's chapters | — | `Reconnected` restarts the search through `PositionEngine::retry`, tested there |
| computer | — | engine moves | saved session slot, history | the game in play, through the computer controller (ADR 0932), saved with `saveSession` naming its base | — |
| database | — | — | databases, games, searches (`gameDbGames`) | an edited game until `gameDbReplaceGame` | — |
| editor | — | — | — | the edited position | — |
| friends | — | — | followed players, their games and timeline | — | — |
| history | — | — | played games (`PlayedGames`) | — | — |
| home | `Live` read of the saved computer game (the continue card) | — | puzzle and run summaries | — | — |
| insights | — | — | the insight report | — | — |
| local | — | — | saved session slot | the game in play, through the local controller (ADR 0916) | — |
| online | the game (`watchOnlineGame`, ADR 0930), online state (`watchOnline`, ADR 0922), lobby, challenges, assistance | — | account data, ongoing games | the seek form, the premove | `Reconnected` keeps the board, follows again and checks; tested |
| openings | — | — | repertoire and misses | — | — |
| players | — | — | player profiles and games | — | — |
| practice | — | engine search (`Analysis`) | drills, mistakes, runs | the drill in play, timed and scored by `kchess_games::drill` (ADR 0933); results saved under a key (ADR 0925) | — |
| puzzles | — | — | puzzles, progress, schedule, sets and their rounds (ADR 0960) | the attempt in play, a rush through its controller (ADR 0933); results saved under a key (ADR 0925) | — |
| settings | `Live` read of the tablebase status; tablebase and voice model progress | — | settings, engines, accounts, storage | changed settings until saved field by field | — |
| studies | — | — | studies and chapters | a chapter edit, saved with the PGN it was based on (`studyCommand`) | — |
| teams | — | — | teams and members | — | — |
| tournaments | `Live` reads of joined tournaments | — | tournament lists and standings | the tournament form | — |
| watch | `Live` read of broadcast alerts | watched games and broadcast rounds (`WatchFrame`, `WatchState`), held by `kchess_games::watch` (ADR 0933); engine search | broadcasts, channels | — | `Reconnected` restarts the watched game, the boards and the search; tested |

## Open items

- The recovery hooks of analysis, books and watch restart per-connection work the new
  connection does not have; they are kept, and a test holds each to restarting it once.
- Settings observes the shared downloads view. It reads active jobs when first opened and
  follows later revisions. Voice input can also prepare a model outside a job, so the
  downloads view keeps that progress event as a second source (ADR 0923).
- Pages with no shared state keep their queries: each reads bounded data once and reads it
  again on `profile:changed` for the areas it shows.
