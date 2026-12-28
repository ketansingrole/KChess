# 0249. Computer moves come from one warm engine, every search sets all its options, and a search takes its place in line when it is called

Status: Accepted. Recorded from code comments, 2026-12-10.

## Context
A computer game asks for one move after another, and starting an engine process for each costs
more than the search. A warm process keeps whatever the previous search left: its options (and
only changed values are sent), the Fairy-Stockfish variant it played last, a Chess960 setting
from an earlier game, the several lines a move people would play searched. The engine rejects
castling written king-takes-rook unless `UCI_Chess960` is on, while KChess's rules write it that
way. Searches are also asked for while the engine settings are still being read, and a stop or a
newer search can arrive before the asking future is first polled.

## Decision
- One warm engine process serves consecutive computer moves and is closed after two idle
  minutes (`WARM_IDLE`).
- That process starts before its first move is due. Once the player shows they are playing (they
  start a game, come back to one in progress, or first touch the board), the computer page asks
  for a move with the shortest search `BestMove` takes (50 ms) and drops the answer. It is an
  ordinary search, so the player's move supersedes it, and a stop, an engine update, a live online
  game or another variant ends it as they end any other. A page only looked at starts no engine,
  since one costs about 0.4 s of processor time and 260 MB.
- Every search sends all its options: threads, hash, `UCI_Chess960`, strength and `MultiPV`,
  with `UCI_Variant` first, so nothing a previous search set carries over.
- Moves of a standard or Chess960 game go to the engine as `kchess_domain::replay::engine_line`
  spells them for the `UCI_Chess960` mode; a Fairy-Stockfish variant's moves (drops among them)
  are replayed by its own rules to check them and go as they are.
- `best_move_with_settings`, `best_line_with_settings` and `human_move_with_settings` do their
  synchronous part (`Search::register`) as soon as they are called, before their future is polled:
  they supersede the search the same connection asked for, take a ticket and join the line. This
  happens before the engine settings are read, so a stop or suspend also cancels that wait, and the
  place in line is held even when the settings wait is cancelled. The search runs inside the
  returned future, and dropping that future ends it.
- A search's `Finish` is dropped before its `Place` (it is declared after it), so the search is
  removed from the active ones before the next search in line may start.
- A service's jobs run in the order they were asked for, through a `Line` of numbered tickets:
  a `Place` dropped once its turn has come passes the turn to the next place still in line; one
  dropped while it waits only leaves the line, so the place after it still waits for the job
  running now. `Place::turn` holds the line's sender, so its wait ends only when the turn comes.
- `job::configured` ends a job still waiting for its engine settings when it is stopped.
- Engines run a game without a Fairy-Stockfish variant in `UCI_Chess960` mode
  (`job::rules_option`), as the moves write castling king-takes-rook.

## Consequences
A failed early start is only logged: the page says so when the engine's own move fails. After two
minutes without a move the process is closed, and the next reply pays the start again.
Each search pays for sending a few options it might not need. A change that sends options only
when they differ must know what the warm process holds. Moving the registration into the future,
or reordering `place` and `_finish`, lets a late search run after a stop or lets the next search
start while the previous one still counts as active.

## Where
- `crates/kchess-core-engine/src/engine/search.rs`: `WARM_IDLE`, `search_options`,
  `search_under_lease`, `human_search`, `prepare`, `Search::register`,
  `Search::search_with_settings`, `Search::best_move_with_settings`, `Finish`
- `crates/kchess-games/src/computer.rs`: `search_that_opens_the_engine`
- `crates/kchess-page-computer/src/search.rs`: `ComputerPage::open_engine_early`
- `crates/kchess-domain/src/replay.rs`: `engine_line`
- `crates/kchess-core-engine/src/engine/job.rs`: `Line`, `Place`, `configured`, `rules_option`
