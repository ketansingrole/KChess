# 0900. The interface's words live in one Fluent catalog, with a pseudo-locale the layout audit runs

Status: Accepted, 2026-12-10.

## Context
Stage 1 of localization (ADR 0084) put dates, times and numbers in the system's region, but every
word was still a literal in the code: about 4,000 user-visible strings in the app, five nouns that
added "s" by hand, and decimals written with `{:.1}` outside the shared helpers. Nothing showed
which pages would break when a translation ran longer than English. This is stages 2 and 3 of five: a
catalog, every page's words through it, a check that keeps them from regressing, and a
pseudo-locale run of the layout audit.

## Decision
- **Fluent, in `kchess-ui`.** `fluent-bundle` 0.16 reads one catalog,
  `crates/kchess-ui/src/text/en-GB.ftl`, compiled into the binary with `include_str!`. Fluent's select expressions carry
  CLDR's plural categories (through `intl_pluralrules`), so a translation into Polish or Arabic
  writes its own `few` and `many` forms where English has `one` and `other`; Fluent is also what
  Firefox and Thunderbird ship, with tooling translators know. `kchess-ui` is the crate every page
  and the shell already depend on, so the catalog reaches every caller without a new crate.
- **Typed lookups.** `crates/kchess-ui/src/text/messages.rs` names every message: a message without arguments is a
  `Message` constant (`text::TRY_AGAIN`), which turns into a `SharedString` or an element and is
  cached per thread; one with arguments is a function with typed parameters
  (`text::games_count(count: Count)`). Counts are numbers, so Fluent selects their plural form;
  decimals are `text::Decimal`, with their fraction digits. Fluent's own number formatting is
  replaced by `kchess_ui::locale::decimal`, so a number in a message takes the region's grouping
  and decimal mark ("4.512 games" in Germany), as stage 1 decided.
- **Missing keys fail a test.** `crates/kchess-ui/src/text/tests.rs` parses the catalog and fails when a name in
  `messages.rs` has no message, when a message's variables differ from the function's parameters,
  when a label has variables, or when the catalog holds a message nothing names. At run time a
  missing message shows its id rather than panicking.
- **No isolation marks yet.** Fluent wraps each placeable in Unicode isolates (FSI and PDI) for
  right-to-left text; GPUI draws them as blanks in some fonts and tests compare plain text, so
  they are off until stage 4 brings the right-to-left audit.
- **A pseudo-locale for development.** `Language::Pseudo` accents every letter, doubles vowels
  until the text is 40 per cent longer and wraps each message in brackets
  ("[Ţŕýý ååĝååîîñ]" for "Try again"); numbers and names passed in stay as they are. `KCHESS_PSEUDO_LOCALE=1`
  chooses it at launch in development builds (`kchess_host::dev_override`, never in a packaged
  build), so `KCHESS_PSEUDO_LOCALE=1 cargo xtask app` shows which words are not yet in the
  catalog. Tests choose it for their own thread only (`use_language_on_this_thread`), as the app's
  tests share one process.
- **One file per area.** The root file holds the shared words and every page's name; each page,
  the shell (`app`) and each shared crate has its own file beside it
  (`crates/kchess-ui/src/text/en-GB/<area>.ftl`) and its own module of names
  (`src/text/<area>.rs`, read as `text::analysis::FLIP_BOARD`), registered once in `text.rs`'s
  `areas!`. Ids carry the area as a prefix, so two areas never collide and a translator works on
  one page at a time. A page that needs text for an API that takes `&str` asks for
  `Message::as_str()`, which formats it once per language and keeps it for the life of the process;
  `Message::verbatim` wraps a string that is already what the person should read (a player's name,
  a move) where a field is typed as a message.
- **Counts are `text::Count`.** A message with a number beside a noun takes a `Count` (from a
  `usize`, `u32`, `u64` or a whole `f64`) and selects its form in Fluent (`[one]`, `*[other]`), so
  no code adds "s" and a translation writes as many forms as its language has. A select is written
  across lines; one written inline is a parse error, and the catalog test fails on it.
- **The layout audit runs in the pseudo-locale.**
  `the_translated_pages_hold_their_place_when_their_words_grow` (`apps/gpui/src/e2e/audit.rs`)
  draws every page at every audit size and holds each to the audit's rules (named controls, inside
  the window across, no overlaps, no target under 24 px) and every named element inside the
  window. Run over every page, it found six places where longer words broke the layout, each
  now fixed: Tournaments' filter pills pushed its buttons off the window, Analysis's tool tabs and
  Settings' segmented choices ran past it, Board editor's castling boxes were cut off, Puzzles'
  buttons over an empty board covered its Difficulty menu, and a one-symbol segment ("∞") shrank
  under 24 px. The toolbars and rows now wrap, and a tab's name shortens with an ellipsis.
- **Every page, and a lint that keeps them.** Every page crate, the shared UI crates
  (`kchess-ui*`) and all of `apps/gpui/src` (the shell, menus, Quick Pick, dialogs, notifications,
  updates) go through the catalog. `literal_text`
  (`tooling/xtask/src/gpui_lints/literal_text.rs`, run by `cargo xtask lints`) refuses a string
  literal in those files that reads as words: one with a capital, a space between words, or any
  word passed straight to a text sink (`child`, `label`, `tooltip`, `heading`…), capitals included
  (a table's heading is `Message::heading()`; only ECO, FEN, FIDE and PGN stay). Data is left
  alone: ids, icon names, constants' names outside a sink, PGN, positions, markup, Windows paths, HTTP requests,
  GPUI key contexts, PGN header lookups, string comparisons, log lines and console output, panics
  and `expect`, tests, and search keywords (a `keywords` field or method, or a function whose name
  ends in `keywords`). A line that must keep its words says why on the line before
  (`// gpui-lints: allow(literal_text) …`). The lint reads syntax, so a lower-case word that never
  reaches a sink directly can slip past it; the pseudo-locale shows such a word in plain English.
- **The component gallery's sample words are plain strings.** Only a development build opens it
  (`dev:gallery`, ADR 0200) and no player reads them, so `crates/kchess-ui/src/gallery.rs` writes
  them in place and `literal_text` leaves that one file alone. Until 2026-12-25 its 93 messages
  were in the catalog and drafted in every language.
- **The wording checks read the catalog.** `cargo xtask` already refused American spellings,
  curly apostrophes and boilerplate in literals; it now reads every catalog value as one, so
  moving words into Fluent does not move them out of those checks.

## Consequences
- 3,478 messages in 28 files, 47 of them with plural forms; every page names itself with a
  `Message`, so Quick Pick, the menus, the window's title and the sidebar read them from the
  catalog.
- Quick Pick's search keywords stay English: they are words a person types, which a translation
  adds to rather than replaces.
- Data stays as it is: PGN tags, Lichess names ("Anonymous", "Stockfish level", " Arena"),
  opening, lesson and endgame data, and the colour, speed and variant names `kchess-domain` gives.
- Messages composed in the core (errors, notices; about 1,100 literals in `kchess-core*` and
  `kchess-contracts`) are not in the catalog; they reach the app as text and need a typed reason
  first.
- What remains: the core's messages, logical edges and a right-to-left audit with the isolation
  marks back on (stage 4), and German and Arabic, drafted by machine and then reviewed (stage 5).
