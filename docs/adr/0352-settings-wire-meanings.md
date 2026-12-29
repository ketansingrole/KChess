# 0352. The settings' wire types carry meanings their names do not show

Status: Accepted. Recorded from code comments, 2026-12-11.

## Context
`Settings`, `CoreSettings`, `FrontendPreferences`, `AppTheme`, `ThemePalette` and
`CustomThemeReport` (`crates/kchess-contracts/src/types/settings.rs`) cross the wire between the
core and every frontend and are saved in the profile, so their field names cannot change. Several
fields carry a unit, a sentinel, an invariant or a platform rule that name and type do not show,
and the core, the board and Settings each rely on it.

## Decision
The core and frontends fill and read the settings with these meanings.

Core settings
- `CoreSettings.engine_levels` lists the computer levels Play with Computer offers, in ladder
  order, and is never empty: the defaults come from `kchess_domain::training::engine_levels`,
  and a sent list that is empty is refused.
- `CoreSettings.review_auto` `recent` reviews the last 30 days' games in the background.
- `CoreSettings.correspondence_poll` is minutes between checks of correspondence games for your
  turn; 0 (or less) turns checking off, and any other value checks at most once a minute.
- `CoreSettings.receive_challenges` keeps the Lichess event stream open while idle, so challenges
  and tournament pairings arrive.
- `CoreSettings.cloud_eval` asks Lichess's cloud for a cached evaluation, which sends Lichess the
  position.
- `CoreSettings.voice_history` keeps a local log of what voice input heard and what came of it.

Themes
- `FrontendPreferences.light_theme` and `dark_theme` are chosen independently; each is `kchess`
  (the default look), a preset's id or a custom theme's id.
- An `AppTheme` with only one of `light` and `dark` uses it in both modes. In a `ThemePalette`,
  colours are `#rgb` or `#rrggbb`; `bg`, `text` and `primary` are required, and the optional
  ones are derived from them by the domain's theme rules.
- `AppTheme.custom` marks a theme read from the user's themes folder; `CustomThemeReport.dir` is
  that folder and `CustomThemeReport.problems` holds one line per file that could not be used.
- `FrontendPreferences.piece_set` names a folder under `apps/gpui/assets/pieces`.

Closing, the tray and login
- `CloseAction::Default` does what the platform's apps do: keep running on macOS, quit elsewhere.
- With `FrontendPreferences.show_tray_icon` off, closing the last window quits on Windows and
  Linux whatever the close action, since nothing else would show that KChess still runs.
- `FrontendPreferences.open_at_login` starts KChess at login without a window when closing the
  window would keep it running.

Own boards and pieces ([0963](0963-own-boards-and-pieces-are-pictures-the-core-keeps.md))
- `FrontendPreferences.board_theme` is a board's id, or `own-colours` or `own-picture`, which draw
  `own_board_light` and `own_board_dark` or `own_board_picture`.
- `FrontendPreferences.own_board_squares` shades the dark squares over the picture; it is off for a
  picture that has squares of its own.
- `FrontendPreferences.own_pieces` lists the pieces that differ from `piece_set`, as `wK=celtic`
  parted by commas: whose (`w`, `b`, `y`ours, `o`pponent's), the piece, and a set's or a picture's
  id. `pieces_by` says which two of the four rows are in use; the others are kept.

Board and play
- `FrontendPreferences.highlight_moves` is Lichess's Highlight setting: the last move, a king in
  check and the square a dragged piece left.
- `FrontendPreferences.premove_queue` lines premoves up, each played as its turn comes, where
  Lichess has a new premove replace the last.
- `FrontendPreferences.notify_active` alerts in the app while KChess is the window in use;
  `notify_background` sends a system notification while it is unfocused, minimised or hidden;
  `notify_sound` lets the system play its own sound, apart from KChess's game sounds.
- `FrontendPreferences.promotion` defaults to `PromotionMode::Premove`, as on Lichess: a premove
  cannot stop to ask which piece, so it becomes a queen, while a move made on your turn still asks.
- `FrontendPreferences.update_install_on_quit` applies a downloaded update when the user quits and
  never restarts during play.

`premove_queue` is off by default, as Lichess plays one premove; `notify_following` is on by
default, as the other alerts are.

Settings added after the first set are optional on the wire. A frontend that does not send one
keeps its default: `secondEnginePath` is empty, which means no second engine, and is left out of
what is sent and stored; `confirmCorrespondence`, `showTrayIcon`, `updateShowNotes`,
`highlightMoves`, `notifyFollowing` and `speakResults` default to on; `figurineNotation`, `openAtLogin`,
`premoveQueue`, `reduceMotion` and `confirmEveryMove` default to off; `closeAction`
defaults to `default`; the own board's colours default to a blue board, `ownBoardSquares` to on, `piecesBy` to `color`, and
`ownBoardPicture` and `ownPieces` to empty; `speakMoves` defaults to `off` and `speechRate` to `normal`. A newer setting must be optional in the same way, so an older frontend's save is still
accepted.

## Consequences
A change to the code that fills or reads these settings keeps each meaning, or changes every
reader in the same change. Settings saved by an earlier release are read with the same meanings.

## Where
- `crates/kchess-contracts/src/types/settings.rs`: `CoreSettings`
- `crates/kchess-contracts/src/types/settings.rs`: `FrontendPreferences`
- `crates/kchess-contracts/src/types/settings.rs`: `AppTheme`
- `crates/kchess-contracts/src/defaults.rs`: `default_settings`
- `crates/kchess-contracts/src/check/accounts.rs`: `core_settings`
- `crates/kchess-core-engine/src/engine/review/background.rs`: `ReviewAuto::Recent`
- `crates/kchess-page-online/src/state/challenges.rs`: `start_polling_ongoing`
- `crates/kchess-ui/src/theme.rs`: `palette`
- `crates/kchess-domain/src/theme.rs`: `colors`
- `crates/kchess-core/src/themes.rs`: `custom_themes`
- `crates/kchess-ui-app/src/background.rs`: `keeps_running_with`
- `apps/gpui/src/background.rs`: `starts_hidden`
- `crates/kchess-ui-board/src/board/input/pointer.rs`: `queue_mode`
- `apps/gpui/src/background.rs`: `window_closed`
- `crates/kchess-contracts/src/check/accounts.rs`: `SentSettings`
