# 0202. Position lookups are validated, saved under stable keys, shared while in flight and shown stale when a refresh fails

Status: Accepted. Recorded from code comments, 2026-12-10.

## Context
The opening explorer, masters, player and tablebase databases are Lichess services whose answers
are not trusted: a move in them may be illegal from the position, and a list may be longer or
stranger than expected. The opening explorer and master games answer only to a Lichess login; the
tablebase is public. The player database answers with a stream of ever more complete results, one
JSON object per line, and can take far longer than the other lookups. Lichess reads only the first
of repeated query parameters. Saved lookups (`LookupCache`, the `store::lookups` table in
production) outlive releases, and lookups saved before filters existed used keys with no filters
in them. Several windows' explorers can ask for the same position at once, and a caller can go
away (its explorer moved on) while others still want the answer.

## Decision
- Every answer is checked before it is trusted or saved: each move's SAN comes from
  `kchess_domain::replay` (`legal_san`), and a move that is not legal from the position fails the
  whole lookup. A saved lookup is used only if it still decodes (`decode_cached`) and each of its
  moves still has the SAN it was saved with; one the store cannot give back (missing, too large to
  read, or text that is not JSON) reads as missing, so the explorer asks Lichess again
  (`DbLookups::read`). `RawExplorer` reads `topGames` and `recentGames`
  loosely and only the twelve games kept are decoded (`explorer_game`), so a malformed game past
  them does not fail the lookup.
- The explorer and the tablebase each have their own `LichessClient` and policy, so a 429 from one
  pauses only it. The explorer is asked with the login `DbExplorerLogin` gives; without a token it
  is not asked at all and the lookup asks to connect an account (`CONNECT_EXPLORER`). Tablebase
  lookups never carry a login, and Wikibooks is asked through a plain client with no Lichess login.
- A tablebase lookup of a Chess960 position goes to the standard tablebase: a tablebase position
  has no castling rights, so it is a standard one (`has_tablebase`, `tablebase_path`).
- `normalize_options` keeps only the filters a database understands, in a fixed order, and drops
  the variant for standard chess. `filters_json` writes them with keys in the order the saved keys
  were written, and `lookup_key` keeps the original key (`kind:fen`) for tablebase lookups and for
  the default opening filters, so lookups saved before filters existed stay readable. A variant's
  tablebase answers differently for the same position, so it has its own key. `Kind::Database`
  is refused: a game database answers from this computer (`GameDbService::lookup`).
- A saved lookup is fresh for a day (opening explorer), thirty days (masters and tablebase: master
  games change rarely) or an hour (a player's games change often) (`fresh_ms`). When a refresh
  fails and a saved lookup exists, it is shown marked stale with "Could not refresh. Showing the
  saved lookup."
- A lookup of a key already in flight waits for it (`wait_for`). When the caller that started it
  goes away, `PendingLookup` removes the key on drop, the waiter's channel closes, and the next
  waiter takes the lookup over instead of failing as cancelled though it still wanted the answer.
  At most 16 lookups are in flight (`PENDING_MAX`).
- `recentGames` is sent once per URL. The player database is read on the feed lane and only the
  last non-empty line of its stream is used (`last_streamed_result`); its whole stream is bounded
  by `PLAYER_TIMEOUT` (60 s) and 4 MB, where every other lookup's answer by `LOOKUP_TIMEOUT` and
  512 KB.
- Every lookup and master game is ended by the core closing (`until_closed`). A failed lookup
  never shows Lichess's status: `lookup_error`, `master_game_error` and `explorer_error` say what
  failed, ask to connect an account only for the explorer, and pass a rate limit, a timeout or a
  cancellation on as it is.
- The store keeps the 256 newest saved lookups by `fetchedAt` (`MAX_ENTRIES`), dropping the rest on
  each write. A saved lookup longer than 512,000 UTF-16 code units (the length the earlier
  JavaScript store measured) reads as missing (`MAX_READ_LENGTH`, measured with `utf16_len`).
  `fetchedAt` is `NOT NULL` (`crates/kchess-core-store/src/store/migrations.rs`), so a lookup whose
  `fetchedAt` is missing or not a number is stored with 0 and is the first to be dropped.

## Consequences
A change to `filters_json`'s key order, to `normalize_options`, or to `lookup_key` orphans every
saved lookup. A new database kind must validate its moves through `legal_san` and pick a
freshness. A pending lookup must stay removed on every exit, including cancellation.

## Where
- `crates/kchess-core-lichess/src/lichess/lookups.rs`: `PositionLookups`, `PositionLookups::lookup`, `PositionLookups::load`, `PositionLookups::query`, `PositionLookups::fetch`, `PositionLookups::with_login`, `PendingLookup`, `LookupCache`, `Endpoints`, `fresh_ms`, `max_bytes`, `normalize_options`, `filters_json`, `lookup_key`, `last_streamed_result`, `has_tablebase`, `tablebase_path`, `RawExplorer`, `explorer_game`, `decode_cached`, `wait_for`, `lookup_error`, `master_game_error`, `explorer_error`
- `crates/kchess-core-lichess/src/lichess/adapters.rs`: `DbLookups::read`, `DbExplorerLogin`
- `crates/kchess-core-store/src/store/lookups.rs`: `read`, `write`, `MAX_READ_LENGTH`, `MAX_ENTRIES`
