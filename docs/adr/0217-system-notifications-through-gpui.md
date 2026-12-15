# 0217. System notifications go through GPUI as KChess, except from a bare macOS binary

Status: Accepted. Recorded from code comments, 2026-12-10.

## Context
A system notification should name KChess as its sender and bring KChess forward when clicked.
The notification library (`notify_rust`) does neither everywhere: on Windows it sent
notifications as PowerShell, whose clicks went nowhere. GPUI sends them as the app and reports
clicks, but on macOS it uses `UNUserNotificationCenter`, which aborts a binary that is not in an
app bundle, as a bare `cargo run` binary is not.

Without a sender, the library on macOS asks for an app named "use_default", which opens a Choose
Application dialog. Once the library sets its application, `bundleIdentifier` answers the
library's choice for the whole process, so the real answer is only available before that.

On Windows a notification belongs to the AppUserModelID it is sent under; a click returns to the
app holding it, and the taskbar groups windows and shortcuts by it. NSIS cannot set that ID on the
installer's shortcuts. Windows also shows GPUI's notifications silently. A shortcut without
KChess's AppUserModelID starts a KChess the taskbar counts as another app, so a pinned KChess shows
a second button beside the running one. The taskbar's copy of a pin made from an installer
shortcut lacks the ID too.

Tests that reached the desktop left "Game started" banners from a Terminal icon.

## Decision
- Windows, Linux, FreeBSD and a bundled macOS app send through GPUI under `APP_ID`
  (`com.kchess.app`), set with `set_app_identity`; macOS names the sender from the bundle.
- A bare macOS binary sends through the library, as the development app's bundle identifier
  (`DEV_SENDER`); whether KChess is bundled, and the sender, are each read once into a `OnceLock`
  before the library can change `bundleIdentifier`.
- On Windows, KChess stamps `APP_ID` onto its shortcuts (`windows_shortcuts::stamp`), so the
  taskbar keeps one KChess button; never from a test run, which would change the shortcuts of
  whoever runs it. The shortcuts stamped are the installer's (Start Menu, desktop) and the
  taskbar's pinned copy (`shortcuts`); each is stamped once, skipped when it already carries
  `APP_ID`, on a background thread of its own at startup that joins and leaves its own COM
  apartment.
- Tests always go through GPUI's test platform, which keeps notifications and shows none.
- When the setting asks for sound, KChess plays its own (`Sound::GenericNotify`) beside a GPUI
  notification.
- The library's call can wait on the system's notification centre, so it runs on its own thread,
  off the UI thread.
- A "your move" notification's text box is an action whose id starts with `input:` (`MOVE_INPUT`),
  a feature of KChess's GPUI patch (`vendor/gpui_platform_windows/KCHESS-PATCH.md`).

## Consequences
Reading `bundleIdentifier` anywhere after the library has run gives the wrong answer. A test that
turns off `cfg!(test)` routing would post to the real desktop. Changing `APP_ID` orphans the
stamped shortcuts and earlier notifications. Library notifications from a bare macOS binary carry
no tag and no buttons, so clicking them does not open a game.

## Where
- `apps/gpui/src/notifications/mod.rs`: `through_gpui`, `bundled`, `APP_ID`, `identify`, `init`,
  `sender`, `DEV_SENDER`, `post_tagged`, `post_library`, `MOVE_INPUT`
- `apps/gpui/src/notifications/windows_shortcuts.rs`: `stamp`, `shortcuts`, `stamp_one`
