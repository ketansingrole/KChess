# 0200. One component per role, keys where the control is, and help in place of a tour

Status: Accepted, 2026-12-10.

## Context
The [design guidelines scorecard](../design-guidelines-scorecard.md) scored consistency 8, input
8.5 and onboarding 8.5 after #975, #967, #974 and #993. Re-audited on 2026-12-10:

- The 14 pt medium label of a row or card (Material's Title small and Label large) was written
  out in 42 places; spinners came in 12, 14, 16 and 28 px; grids of cards were 12 or 16 px apart;
  the top bar had a 560 px and a 720 px breakpoint, the first one never reached since the window
  is at least 640 px wide; Try again was built by hand four times and "Retry" named a result;
  "More", "Less", "Show fewer" and "Show more" named showing more of a list; pills had three
  looks (full, segment and a compact one with its own sizes).
- Flip board and Zen mode wrote their key into the tooltip as text ("Flip board (F)") while the
  shell's buttons drew the kit's key chip; the analysis menu's Undo, Redo and Copy PGN showed no
  key; Copy FEN in the editor showed none.
- 65 icon-only buttons were `.small()`: a 24 px target. WCAG 2.5.8 asks 24 px; the HIG gives a
  macOS control 28 pt by default, and Fluent's default button is 32 px.
- The sidebar had no context menu.
- Ten of the twenty pages had no help article; the Help menu could not report a problem, and the
  account menu and About sent a report to the issue tracker's website.

## Decision
**One component per role.** `TextRole::text_label()` is the 14 pt medium label, and `raw_text_role`
holds the large size to it. `widgets::spinner` takes a `SpinnerSize` (beside a caption, beside
text, a page's wait), as the HIG's progress indicators come in small, regular and large.
Every wait turns: the loader icon is drawn only by `widgets::spinner`, and a "Loading…" is
`widgets::loading`, which carries a spinner, never a plain hint. The window turns the icon as it
presents, without drawing the page again (`vendor/gpui-component/KCHESS-PATCH.md`); the Lichess seek card once showed
a loader that never moved.
`space::CARD_GAP` separates cards in a grid. The top bar has one breakpoint
(`shell::top_bar_roomy`), and a page lays out by its size class ([0081](0081-window-minimum-follows-interface-size.md)).
Try again is `widgets::try_again` (in a failed load's place), `try_again_beside` (among other
actions) or `try_again_inline` (in a line of text). Showing more of a list is "Show more" and
"Show less", or "Show all" for the whole of it. Pills have two looks: a page's tabs, full size,
and a segmented choice in a panel; the compact pill takes the segment's sizes. The component
gallery shows the tokens themselves (the type scale, text roles, spacing, radii, elevation, icon
sizes and colour roles), inputs and a dialog's footer, and a test draws every sample in light and
dark. The gallery draws every shared widget with sample content, as Zed's component preview shows
its components, so a change to a widget is seen in every state it is drawn in, in the current
theme, without finding a page that draws it in each. A development build opens it from Quick Pick
("Component gallery", `apps/gpui/src/gallery.rs`). A new shared widget adds its samples to
`samples`, one for each state a page draws it in.

**Keys where the control is.** A control whose action has a key shows it in its tooltip with the
kit's key chip (`tooltip_with_action`), never written into the text, and a menu item whose action
has a key carries the action (`PopupMenuItem::action`) so the menu shows the key, as native menus
do. A key with no action (the arrows on the board) is listed in Keyboard Shortcuts.

**Targets.** An icon-only button is 28 px (`widgets::ICON_TARGET`) with its small icon, the HIG's
default for a macOS control and inside Fluent's 32. A reveal button inside a text field stays
24 px: the field is the target around it. `widgets::secret_input` draws that button itself, a small
ghost button as the field's suffix with a `small_icon_button` allowance, because the kit's own
`mask_toggle` draws an extra-small text button, too small a target. The field starts masked
(`InputState::masked(true)`) and the button is out of the tab order. Moving to the kit's toggle
needs it to draw a target of full size.

**Context menus.** A sidebar row's menu opens its page, its help article, and hides or shows the
sidebar. GPUI Kit's sidebar keeps one Tab stop and moves a focused row inside it with the arrows,
and a row's context menu listened for Shift+F10 on the row, which never has focus, so the keyboard
could not open it. KChess vendors GPUI Kit's components (`vendor/gpui-component`, as it vendors
GPUI) with one patch: the sidebar menu opens its focused row's own context menu on Shift+F10 and
the Menu key, as the kit's `Tree` does for its selected row. The same menu opens by mouse and by
key; there is no second one. A notification has no context menu: it sits in a kit popover, which
closes on a press outside it, and a context menu is drawn outside it, so its first item could not
be clicked. Each notification has a More actions button instead, a Tab stop with a dropdown menu
(Open, Mark as read, Dismiss): a dropdown is a popover the kit nests, so it works by mouse and key.

**Help in place of a tour.** Every page has a help article, checked by a test. Help opens at the
article for the page shown, and a sidebar row's menu opens its article. There is no first-run tour
or coach marks: the HIG asks onboarding to be fast and optional and to teach in context, and
first-run Home, empty states that say what a space is for, info tips on Lichess's terms and
articles a page away already do. Report a Problem (Help menu, KChess Help, the account menu,
About) opens a dialog that saves what happened with the diagnostics export, its version, system
and redacted log, to one file, then opens the issue tracker's new issue with the description and
version filled in. Filing it there is the one step KChess cannot do, since the tracker needs the
reporter's own account.

**Lints.** `cargo xtask lints` refuses `raw_breakpoint` (a window width compared with a number),
`hand_built_try_again` (Try again with its icon outside the widgets) and `small_icon_button` (an
icon-only `.small()` button without its target). The wording check refuses "View all", "See all",
"See more", "Load more", "Show fewer", a bare "More" or "Less", and "Retry".

## Consequences
A new label, spinner, card grid or retry takes the shared one, and the lints say which. A new
page adds its help article, or the test fails. The vendored GPUI Kit is pinned with GPUI; a newer
kit takes the sidebar patch (`vendor/gpui-component/KCHESS-PATCH.md`) until it does the same.

## Where
- `crates/kchess-ui/src/widgets/status.rs`: `spinner`
- `crates/kchess-ui/src/widgets/panel.rs`: `loading`
- `tooling/xtask/src/boundaries/look.rs`: `still_loaders`, `every_loader_in_the_app_is_the_turning_spinner`
- `crates/kchess-ui/src/gallery.rs`: `samples`, `Gallery`, `Sample`
- `apps/gpui/src/gallery.rs`
- `crates/kchess-ui/src/widgets/inputs.rs`: `secret_input`
