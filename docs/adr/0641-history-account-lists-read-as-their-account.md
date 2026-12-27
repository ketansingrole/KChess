# 0641. The History page's bookmarks and imported games belong to the account they were read as

Status: Accepted. Recorded from code comments, 2026-12-12.

## Context
The History page shows two lists read from Lichess as the active account: its bookmarks, which
can be added and removed there, and the games it imported. The active account can change while
the lists are shown or still loading, and a bookmark request can answer after it changed. The
lists once stayed when the account changed, and removing a bookmark from them removed the new
account's. Lichess can refuse the account's login for want of a permission, when the lists are
read or when a bookmark is set.

## Decision
- `AccountGames::account` names the account a list was read as. `HistoryPage::account_changed`
  reads again each list read, or being read, as an account other than the active online one
  (`AccountGames::read_as_another`); `AccountGames::reset` forgets the old list first.
- `HistoryPage::set_bookmark` sends the account it was asked as, and applies a successful answer
  only to a list still read as that account; a later list read as another is left alone.
- A refused login on setting a bookmark shows on the bookmarks list's own reconnect banner
  (`Loading::show_reconnect`), not as a separate error.
- A list whose banner asks to reconnect is read again once the player has signed in
  (`HistoryPage::signed_in`).
- The open game's Bookmark button is disabled until the bookmarks are read
  (`HistoryPage::bookmarked` is none), and opening a game reads them
  (`HistoryPage::want_bookmarks`).

## Consequences
A new list read as the account must keep its account and be read again on a change; an answer
for another account is dropped, never merged.

## Where
- `crates/kchess-page-history/src/account_games.rs`: `AccountGames`, `AccountGames::reset`,
  `AccountGames::read_as_another`, `online_account`, `HistoryPage::account_changed`,
  `HistoryPage::set_bookmark`, `HistoryPage::bookmarked`, `HistoryPage::want_bookmarks`,
  `HistoryPage::bookmark_button`
- `crates/kchess-page-history/src/lichess.rs`
