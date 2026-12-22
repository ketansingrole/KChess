# Design guidelines scorecard

How KChess measures up to the published design guidelines, scored 0–10 in each area. The target
is 9.5 in every row. As with the [architecture](architecture-scorecard.md) and
[quality-of-life](quality-of-life-scorecard.md) scorecards, each score rests on what the code does
(counted or measured, with the file it is in), and the work that raises it is listed under it.
Score it again after each change lands.

The guidelines held against it:

- **Apple Human Interface Guidelines** (macOS): foundations (accessibility, color, dark mode,
  layout, motion, privacy, right to left, typography, writing), patterns (loading, onboarding,
  feedback, settings, undo) and components (the menu bar, alerts, windows, keyboards).
- **WCAG 2.2** at AA, and AAA where it is cheap to keep (contrast, focus appearance).
- **Material 3**: color roles, the type and shape scales, the 4 dp grid, window size classes,
  motion durations and easing, bidirectionality.
- **Fluent 2 and the Windows app guidelines**: the type and spacing ramps, dialog button order,
  access keys, contrast themes, Narrator.
- **The GNOME HIG**: the primary menu, keyboard shortcuts, the high contrast style.
- **Nielsen Norman Group's ten usability heuristics**, the Laws of UX (Fitts, Hick, Doherty,
  Jakob) and the Microsoft Writing Style Guide.
- **RAIL** (respond in 100 ms, animate at 60 fps, load in 1 s) and **W3C Internationalization**.

The baseline was 2026-12-09, at d386e99. Five reviews ran independently: accessibility and
motion; platform conventions, input and layout; visual design and the design system; the
usability heuristics and writing; localization, performance and privacy. The network these
reviews ran in reaches Apple's guidelines only through its JSON pages and none of w3.org,
m3.material.io, fluent2.microsoft.design, nngroup.com or developer.gnome.org, so the clauses those
reviews hold are cited from the published texts as their reviewers know them.

| Area | Baseline | Now | Target |
| --- | --- | --- | --- |
| Accessibility | 6.5 | 9.5 | 9.5 |
| Motion and animation | 8.5 | 9.5 | 9.5 |
| Visual design | 6.5 | 9.5 | 9.5 |
| Consistency and design system | 7 | 9.5 | 9.5 |
| Platform conventions | 6 | 9.5 | 9.5 |
| Input and efficiency | 7.5 | 9.5 | 9.5 |
| Layout and adaptivity | 7.5 | 9.5 | 9.5 |
| Navigation and structure | 7.5 | 9.5 | 9.5 |
| Feedback and status | 8 | 9.5 | 9.5 |
| Error prevention and recovery | 7 | 9.5 | 9.5 |
| Onboarding and help | 6.5 | 9.5 | 9.5 |
| Writing | 7 | 9.5 | 9.5 |
| Perceived performance | 8 | 9.5 | 9.5 |
| Privacy and trust | 7.5 | 9.5 | 9.5 |
| Localization | 2 | 9.5 | 9.5 |

## What holds it up

- GPUI draws through AccessKit, so VoiceOver, Narrator and Orca read a real tree. The board is a
  labelled grid a screen reader can play on, with moves spoken through a live region; an end to
  end audit holds every control to a name and to 24 px (WCAG 2.5.8). Muted text is held to 7:1
  and the High contrast theme to AAA. Every animation honours Reduce motion, read from the
  system on every platform, and durations sit inside Material's ranges.
- Nineteen color roles, used 957 times, and the chess colours named in the theme; a light and a
  dark palette for every theme; two corner radii; one icon family (Fluent's) drawn per size.
- A native menu bar on macOS with the standard App, Edit and Window menus, the right modifier on
  every platform, native quit and close alerts, the window's place restored.
- Quick Pick (⌘K), ⌘1…⌘9, a live shortcut list, full keyboard play on the board, Undo on
  deletions and settings, retry on every failed load.
- A change reaches the screen in 1–6 ms at the median, the slowest first page in 49 ms, and every
  pull request fails a test whose frame waits on the disk, the network or the core.
- No telemetry; tokens sealed with a key in the system keychain; sign-in through the system
  browser with PKCE; signed updates; pinned checksums for every download.

## What holds each row below 9.5, and the work that raises it

Largest gain first in each row.

### Accessibility (9.5)

Headings, hints, clocks, the evaluation meter and the engine line are in the accessibility tree;
every notice, and the move box's refusal, goes through a live region; the board's cursor is a
double ring and GPUI Kit's controls a 3 px one; every preset reaches 4.5:1 for text and 3:1 for
accented borders; the review chart's judgments have shapes; notification rows take the keyboard,
and a notice with Undo stays until closed (ADR 0076). High contrast follows Increase Contrast,
Windows's contrast themes and GNOME's high contrast, and Auto interface size follows the text size
set in Windows and GNOME (ADR [0213](adr/0213-auto-interface-size-follows-system-text-size.md)). What remains is outside KChess's control or unverified here:

- macOS gives apps no system-wide text size to read; there Auto follows the display alone.
- The Windows text size is read from the registry by code compiled and run only in CI's Windows
  jobs, not yet tried on a Windows machine with Text size raised.

### Motion and animation (8.5)

- With Reduce motion on, the spinner stops on its first frame and reads as a hung app.
- Nothing stops a new animation from skipping the setting: a lint and a test.
- Durations and curves are scattered over four files: shared tokens.
- Notices close on a timer with no pause on hover or focus (WCAG 2.2.1).

### Visual design (9.5)

Text takes a step of one type scale (`theme::font`) and a title, heading or figure its role
(`text_title()` and the rest, one weight each); space a step of `kchess_ui::space`; every box one
radius; icons a step of `theme::icon_size`. Colours are `Palette`'s roles or named chess colours
in `theme::chess`, tints one of seven `Tint` steps, fades one of `theme::fade`'s, and shadows one of
two elevation levels matching GPUI Kit's own, with a border in their place in High contrast (ADR
0085). Lints (`raw_text_size`, `literal_spacing`, `raw_icon_size`, `raw_color`, `ad_hoc_shadow`,
`raw_opacity`, `raw_text_role`) keep each so; no colour, shadow or opacity is written outside the
theme. KChess's own 17 icons are filled outlines, as Fluent's are, and a 14 pt icon draws Fluent's
16 px drawing, which leaves it room. What remains:

- GPUI Kit's popovers, menus and dialogs keep their soft shadow and a hairline ring at 10% of the
  text colour in High contrast, where KChess's own surfaces draw a solid border.
- The chess colours (the board's marks, the eval bar, the explorer's bar) are Lichess's, the same
  in every theme; in dark mode the eval bar's and explorer's whites are the brightest things on
  the page.
- Not yet seen on macOS or Windows: the screenshots were taken on Linux with Mesa's software
  Vulkan.

### Consistency and design system (9.5)

One component per role (ADR 0200). A control's label is `text_label()`, never 14 px medium by
hand; a spinner is `spinner(SpinnerSize::…)`, one of three sizes beside a caption, beside text or
filling a page; Try again is `try_again`, `try_again_inline` or `try_again_beside`; cards and
tiles stand `space::CARD_GAP` apart; the top bar has one breakpoint (`top_bar_roomy`) and pages
take theirs from `SizeClass`. Pills draw two looks, filter pills and segments, from one widget.
One action has one name: Show all, Show more and Show less, never View all, See more, Load more,
Show fewer, More, Less or Retry. Lints keep each so (`raw_text_role` now takes the label size,
`hand_built_try_again`, `raw_breakpoint`, and the wording check's one name per action). The
gallery shows the tokens themselves (type scale, text roles, spacing, radii, elevation, icon sizes,
colour roles), inputs and dialogs beside the widgets, and a test draws every sample in a light and
a dark theme. What remains:

- The moves panel's narrow layout is a container query on the panel's own width (400 px), not a
  size class; by design, but a second kind of breakpoint.
- GPUI Kit's own components (menus, popovers, dialogs) keep their own metrics where KChess's
  widgets wrap them.

### Platform conventions (9.5)

Windows and Linux have the menus as a top-bar button opened by F10, with About, File, Exit or
Quit in their places; menus follow the window's state; dialog buttons take the platform's order
and Return never confirms a destructive one; key names are written the platform's way; F11 is
full screen and ⌘W closes Settings (ADR 0080). F1 opens KChess Help on Windows and Linux and ⌘?
on macOS, with Ctrl+? listing the shortcuts as GNOME does (ADR [0212](adr/0212-f1-opens-help.md)). On Windows and Linux,
Alt+F, E, V, G, W and H open each menu, every item underlines its access key and takes it, and
on Windows Alt pressed alone opens the menu (ADR [0214](adr/0214-menu-access-keys.md)). What remains:

- A submenu's own row cannot underline its letter (GPUI Kit draws its label as plain text), and
  buttons outside the menu have no access keys. Alt alone is tested headless, not on Windows.

### Input and efficiency (9.5)

A control with a shortcut shows it in its tooltip as GPUI Kit's key chip (Flip board, Zen mode,
Copy FEN, Notifications and the top bar's), and menu items show theirs (the analysis menu's Undo,
Redo and Copy PGN). History and Database rows have context menus, opened by right-click,
Shift+F10 or, outside macOS, the Menu key; so do sidebar rows (Open, the page's help article,
Show or Hide Sidebar), and Shift+F10 or the Menu key opens the same menu on the row the arrows
chose, through a patch to the vendored GPUI Kit (ADR 0200). Each notification has a More actions
button, a Tab stop, offering Open, Mark as read and Dismiss. The sidebar's footer and Settings'
categories are in the Tab order (one stop each, arrows within, as the HIG's sidebars); F6 moves
between panes. Icon-only buttons are 28 px, the HIG's macOS default, not the 24 px minimum, and
the `small_icon_button` lint refuses a small icon-only button without its target; a dragged
piece shows the grabbing cursor. Tests tab to Settings, open a sidebar row's menu by Shift+F10
after the arrows, and tab to a notification's More actions to mark it read and dismiss it. What
remains:

- A notification still has no right-click menu: GPUI Kit's popover closes on a press outside it,
  and a context menu is drawn outside it. The More actions button offers the same actions.

### Layout and adaptivity (9.5)

The smallest window is 640×620 of the app's pixels at every interface size, and the interface
size is held to the largest step whose smallest window fits the display; one size class, measured
from the page at Material's steps, lays out every page; History drops its secondary columns and
Settings shows its list or one category when compact (ADR 0081). Linux's X11 and Wayland windows
now take the new smallest size too, through a vendored backend (ADR [0210](adr/0210-linux-window-keeps-its-smallest-size.md)), and CI's Linux job
shrinks a real window at 200% under Xvfb and a window manager and fails unless it keeps that
size, at which every page is checked for clipping (ADR [0216](adr/0216-performance-budgets-and-the-real-window.md)). What remains:

- macOS's and Windows's smallest size is tested headless only, through the same call.

### Navigation and structure (9.5)

The top bar names the page and tab with Back and Forward beside it, and every page has a level-1
heading. The sidebar shows 14 pages and More, which discloses five rarely used ones; every page
is in the Go menu and Quick Pick, held by a test (ADR [0215](adr/0215-sidebar-more.md)). What remains:

- Which pages fold is a judgement: KChess has no usage figures to check it against.

### Feedback and status (9.5)

One Activity item in the top bar names what runs and how far, on every page: imports, the puzzle
download, the endgame tablebases', the speech model's and Stockfish's downloads (one shared
entity, each held by a test), reviews, syncing and Lichess waits; error notices stay until closed
and are kept in the notification list. What remains:

- Stockfish's download shows that it runs, not how far: the core reports no progress for it.

### Error prevention and recovery (9.5)

File and download errors name their cause (`CoreError::caused_by`); a missing engine has one
message with Download; errors link to Settings sections by their names; "Cancel this game link?"
offers Keep link. No message is a bare "Could not …": each says why and what to do, and
`the_app_writes_one_way` refuses a new one, the core's included. What remains:

- A message with a reason need not name a next step: how many of the other 400 do has not been
  counted again since the baseline.

### Onboarding and help (9.5)

Every page has a help article (a test holds it), searched by Quick Pick and opened at the shown
page's article by the Help menu's KChess Help and from a sidebar row's menu. Help explains Storm,
Streak, Rush, Arena, Swiss and centipawn loss where they are used, and every empty state says what
its space is for. Report a Problem, in the Help menu, the account menu and About, takes what
happened, saves it with the diagnostics (version, platform, recent log, private details removed)
in one file, then opens a new issue with the description filled in. There is no tour: KChess
teaches in context and in its help, which the HIG's onboarding asks to be fast and optional
(ADR 0200). What remains:

- Help has no key of its own: F1 and ⌘? open Keyboard Shortcuts.
- The issue page is on GitHub: filing the report itself needs a browser and an account there.

### Writing (9.5)

British spelling, straight apostrophes, › between Settings' sections, "Could not", no "Avg." and
no Toggle in menus are held by `the_app_writes_one_way` (`tooling/xtask/src/wording.rs`), which
now reads every file whole, the core's, macros and text across lines included, and refuses
"Didn't". "Game history is full" names Your games, says the game was not
saved and how to make room. What remains:

- The test reads words and forms, not tone: a new message's plainness rests on review.

### Perceived performance (9.5)

The window now opens before the core, in its last place and theme, and fills in as the profile
loads; exports write off the main thread; Database and Friends draw only the rows in view; a
finished arena's results draw one page of 25 and a team's members one page of 20, each held by a
test; `local-move` times a move to its frame; and launch has budgets (ADR 0083). What remains:

Launch, a move and a page switch have budgets on every CI runner, set from seven runs' figures,
and a page has a 100 ms budget beside the launch's and the move's in `--budgets`; a Linux VM
drawing in software came within all of them (ADR [0216](adr/0216-performance-budgets-and-the-real-window.md)). What remains:

- No low-end Windows laptop has been measured, and CI times the main thread's share headless,
  not real frames (`docs/benchmarks/platforms.md`).

### Privacy and trust (9.5)

Lichess is asked for each permission when a feature first needs it, never for email, and an end to
end test holds it: a feature refused for a missing scope asks to reconnect, the browser is sent to
Lichess for that scope beside those already granted, and the feature then works
(`lichess_permissions.rs`). The privacy policy is built from the registry of hosts and opens
inside KChess from About; the ChatGPT row says what goes to OpenAI; Delete all data signs out,
removes the keychain key and erases the profile before it answers, so a crash before quitting
cannot leave it (ADR 0082, ADR [0211](adr/0211-delete-all-data-erases-before-quitting.md)). What remains is outside KChess's control:

- A file another process holds open on Windows (an engine still running) is removed when KChess
  closes or next starts, not at once.

### Localization (9.5)

Dates, times, numbers and plural forms follow the system's region, through ICU4X's CLDR
formatters (ADR 0084): the region is read on macOS (with its 24-hour switch), Windows (with its
short time) and Linux (`LC_ALL`, `LC_TIME`, `LANG`); the 58 fixed `strftime` pattern strings, Database's
and Insights' own month and weekday names, and the "," grouping in counts, percentages and sizes
go through one module (`kchess_ui::locale`), and a boundary test refuses a new fixed pattern.

The app's words live in a Fluent catalog (ADR 0900): 3,478 messages in 28 files under
`crates/kchess-ui/src/text/`, one per page, the shell and each shared crate, compiled in and read
through typed lookups (`kchess_ui::text`). Every page, the shared UI crates and all of
`apps/gpui/src` (the shell, menus, Quick Pick, dialogs, notifications, updates) read from it. 47
messages put a count beside a noun and take CLDR's plural forms through Fluent (`text::Count`), so
no code adds "s" by hand; numbers in messages take the region's grouping and decimal mark. A test
fails when the code names a message the catalog lacks, gives it other arguments, or the catalog
holds one nothing names. A lint (`literal_text`, `cargo xtask lints`) refuses literal words in
every one of those files, and the wording checks (British spelling, straight apostrophes, no
boilerplate) read the catalog as well as the code. A pseudo-locale (accented, 40 per cent longer,
bracketed; `KCHESS_PSEUDO_LOCALE=1` in development builds) runs the layout audit over every page
at every audit size, and nothing is cut off or overlaps; it found six layouts that broke when
words grew (Tournaments' toolbar, Analysis's tool tabs, Settings' rows, Board editor's castling
boxes, Puzzles' empty-board buttons, a one-symbol segment), which now wrap or shorten.

The layout reads right to left (ADR 0901). Every row is `kchess_ui::direction::h_flex`, which
follows the language's direction, and the 123 edges outside the board and the charts are logical
(`pad_start`, `inset_end`, `border_start_1`, `text_align_end`…); GPUI Kit's components follow the
same direction, set from the language. Direction-bearing icons (chevrons, arrows, the sidebar's
panel) mirror; the board, the charts and Tournaments' timeline do not, by design. Fluent's
isolation marks are on in right-to-left languages. A right-to-left pseudo-locale
(`KCHESS_PSEUDO_LOCALE=rtl`) runs the layout audit over every page at every size and checks that
the sidebar and the page title sit on the right; a lint (`physical_edge`) refuses a new physical
edge or a left-to-right-only row.

German and Arabic ship (ADR 0902): every one of the 3,503 en-GB messages has a German and an Arabic
entry, drafted by machine and marked in every file as awaiting review by native speakers. A test
fails when an entry is missing, names other variables or cannot be read; a message missing at run
time reads in English. The language follows the system's, and Settings › Appearance › Language
overrides it (System, English (UK), Deutsch, العربية), redrawing every window and relabelling the
menus at once; dates and numbers take the chosen language in the system's region. Variant, speed,
piece and side names come from the catalog, not from `kchess-domain`'s English labels. The layout
audit runs every page at every size in German and in Arabic as well as under both pseudo-locales.
The core's messages carry ids (ADR 0904): its errors, notices, status lines, the activity feed,
insight bands and the service's start and refusal reasons are entries of one more catalog
(`crates/kchess-domain/src/said/`), sent as an id with typed arguments beside the English text
the log and older clients read; plurals and case-dependent sentences are Fluent selectors, never
English joined in code. The app writes each in the language shown, and every entry has a German
and an Arabic draft. The sign-in page the core serves to the browser follows the browser's
language. Two boundary tests refuse a literal or `format!` written into `Said::data` in the
core-side crates and a contract field of words typed as a String; `CoreError` cannot be made from
a string. Pages kept open relabel when the language changes (ADR 0903): inputs' placeholders and
fixed selects rebuild through the notification the menus use, and a test opens every page,
switches to German, and fails on any English label left on a page that was not reopened.
`kchess-domain` writes no sentence of its own (ADR 0905): FEN problems, game-end reasons, the
computer game's verdicts, the online game's notifications, the coach's reasons and clues,
practice ratings, drills' statuses and fallback names ("Opponent", "Stockfish level 3") return
ids of the same catalog; game-end reasons are still stored in English, as earlier
releases read them, and mapped back to their ids when read. A boundary test reads every literal
in `kchess-domain` and fails on a new sentence a player would read. Failures a page keeps until
the next attempt hold the id and are written when drawn, so they too change with the language.
The contracts' argument checks refuse with ids too (ADR 0906): some 190 refusals such as
"Searches are limited to 100 characters." are entries of the same catalog, now 1,014 entries, and
the boundary test reads `kchess-contracts/src/check` as it reads `kchess-domain`.

What remains:

- **Outside KChess's control: a native review.** The German and Arabic catalogs, the app's 3,503
  entries and the core's 1,014, are machine drafts, marked as such in every file and still
  unreviewed. The score assumes a native reviewer signs them off; until then they may read
  stiffly or wrongly in places.
- Data stays as it is, by design, and the boundary test lists it (`DATA_FIELDS`): Lichess's own
  reasons, descriptions and chat, a player's notes and messages, file and folder names in a reason,
  a library's or the system's error text inside a message, notifications kept as they were shown,
  PGN tags and names. `kchess-domain` lists what it writes on purpose (`DOMAIN_DATA`): PGN names and
  events, variants' PGN names, the coach's prompts to a language model, log lines and the keys of
  lesson and endgame groups. Lesson and course content (titles, steps and hints in the bundled
  lesson data), engine levels' names, opening names and the bundled endgame drills stay English
  chess data. Voice input and its commands stay English.
- A failure shown once as a notice, or kept by a quit dialog, is written when it is shown and
  keeps that language.
- The right-to-left lint reads syntax: an edge written into a `StyleRefinement`, or a
  `div().flex()` row, passes it, and only the audit sees them. How macOS's traffic lights and
  Windows' caption buttons sit beside a right-to-left layout is not verified.

## Progress

| Pull request | Rows it raises |
| --- | --- |
| #967 | Consistency (one spacing scale, with a lint) |
| #975 | Accessibility, Motion, Platform, Input, Navigation, Feedback, Errors, Onboarding, Writing |
| This pull request | Layout, Perceived performance, Privacy, Localization (the system's formats) |
| Visual design (`wt/visual2`) | Visual design (colour roles, tint and fade steps, two elevation levels, heading roles and outlined icons, each held by a lint) |
| Localization (`wt/l10n2`) | Localization (a Fluent catalog every page reads, a lint over all of them and a pseudo-locale audit of every page; right to left; German and Arabic drafts with a Language setting; pages relabel live; the core's, the domain's and the argument checks' messages carry ids) |
| Input, onboarding, consistency (`wt/polish`) | Consistency (one component per role, one name per action, the tokens in the gallery, each held by a lint), Input (keys in tooltips and menus, sidebar rows' menus by mouse and Shift+F10, notifications' More actions, 28 px icon targets with a lint), Onboarding (help for every page, opened in place; Report a Problem in KChess) |
| `wt/nines` | Accessibility (the system's text size), Privacy (permissions end to end, erasing before quitting), Platform (access keys), Layout (a real window at 200%), Navigation (More), Feedback (every download in Activity), Errors and Writing (no bare "Could not", the core under the wording test), Perceived performance (budgets on CI) |
