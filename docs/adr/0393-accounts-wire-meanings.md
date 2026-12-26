# 0393. The accounts' wire types carry meanings, units and Lichess's numbering their names do not show

Status: Accepted. Recorded from code comments, 2026-12-11.

## Context
The account contract types (`crates/kchess-contracts/src/types/accounts.rs`) cross the wire
between the core and every frontend, and several are saved in the profile, so their field names
cannot change. Some mirror what Lichess or Chess.com send. Many fields carry a unit, a sentinel,
a key form, an order or an outside numbering that name and type do not show, and the core, Settings
and the account pages rely on it.

## Decision
The core fills the types with these meanings, and frontends rely on them.

Lichess accounts
- `Account.connected` means signed in, with a Lichess login kept; otherwise the account is a
  player added to follow.
- `Account.synced_play_time` is the player's Lichess play time, in seconds, when their games were
  last synced.
- `Account.game_alerts` announces an added player's games as they start (Lichess's
  `notifyFollowing`); it is on unless the player chose not to hear about them, so it defaults to
  true and is left out of the wire when true.
- `LoginCheck.missing` holds Lichess's scope names the login lacks of those KChess asks for now;
  every one when the login no longer works.
- `LichessServer.date` is when the running Lichess server code was built, in ISO 8601.
- `ConnectedLichess.username` is the account Lichess authorised.
- `CachedProfile.profile` and `CachedProfile.rating_history` are null when never fetched, as
  opposed to fetched and empty; they are read from what was saved, with no network.

Chess.com players
- `ChesscomAccount.username` and `ChesscomPlayer.username` are spelled as Chess.com spells them
  (see ADR 0013).
- `ChesscomPlayer.joined_at`, `ChesscomPlayer.seen_at` and `ChesscomRating.rated_at` are
  milliseconds since 1970. `ChesscomPlayer.ratings` holds only the speeds the player has a rating
  in, in `ChesscomSpeed` order.
- `ChesscomRating.rating` is the rating now, after the last rated game in that speed, and
  `rated_at` is when that game ended; `best` is the highest rating in it.

Usage and storage
- `UsageCell.bytes_in` counts bytes received after decompression.
- `AccountUsage.by_kind` is keyed by `UsageKind`'s wire name, in the order counted.
- `UsageReport.accounts` is keyed by username; the empty key is traffic with no account, such as
  logging in. The answer of `accountsStorage` is keyed by lower-cased username and holds what is
  kept on this computer: `AccountStorage.bytes` approximates the size of the stored games and
  `AccountStorage.cache_bytes` is the profile and rating data cached for the account.
- `UsageReport.since` is when counting started, absent when nothing has been counted.
- `UsageReport.db_bytes` is the size on disk of the profile's own database (games, studies,
  accounts); the puzzle and game databases report their own sizes.

Lichess preferences
- `LichessPreferences` holds the preferences of an account (`GET /api/account/preferences`) that
  have a KChess setting of the same meaning, numbered as Lichess numbers them; each is absent when
  Lichess did not send it.
- `auto_queen`: 1 never, 2 when premoving, 3 always. `animation`: 0 none, 1 fast, 2 normal,
  3 slow. `coords`: 0 none, 1 inside the board, 2 outside it, 3 on every square. `zen`: 0 off,
  1 on, 2 only in games. `blindfold`: 0 off, 1 on.
- `premove` allows premoves, `destination` shows dots on the squares a piece can move to, and
  `highlight` marks the last move and a check.
- `piece_set` and `board_theme` are Lichess's names (`cburnett`, `brown`).

## Consequences
A change to the code that fills or reads these types keeps each meaning, or changes every reader
in the same change. Profiles saved by an earlier release are read with the same meanings. A new
Lichess preference value has to be mapped where Settings reads these numbers.

Use my Lichess settings (`adopted`) maps each number to KChess's own choice. Lichess's zen has
"only in games" (2) besides on (1); both turn KChess's zen mode on, since KChess's zen mode is for
games anyway. A code Lichess may add later, a piece set or board KChess does not have, and a
preference Lichess did not send leave the setting as it is.

## Where
- `crates/kchess-contracts/src/types/accounts.rs`: `Account`
- `crates/kchess-contracts/src/types/accounts.rs`: `UsageReport`
- `crates/kchess-contracts/src/types/accounts.rs`: `LichessPreferences`
- `crates/kchess-core-lichess/src/lichess/oauth/scopes.rs`: `missing_sign_in_scopes`
- `crates/kchess-core-lichess/src/lichess/account.rs`: `account_preferences`
- `crates/kchess-core-store/src/store/usage.rs`: `usage_report`, `accounts_storage`
- `crates/kchess-core-store/src/usage.rs`: `database_bytes`
- `crates/kchess-core-chesscom/src/chesscom.rs`: `spelled`
- `crates/kchess-page-settings/src/lichess_prefs.rs`: `adopted`, `animation`, `coordinates`,
  `promotion`, test `what_kchess_lacks_is_left_alone`
