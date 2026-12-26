# 0084. Dates, times and numbers follow the system's region, through ICU4X

Status: Accepted, 2026-12-09.

## Context
The design guidelines audit (`docs/design-guidelines-scorecard.md`, "Localization") counted 37
fixed date patterns in four orders, times in 12 hours on some pages and 24 on others, "," as the
thousands separator always and nothing read from the system locale. Every page wrote its own
`strftime` pattern; a reader in Germany saw "Nov 4, 2026, 4:05 PM" beside "1,204 games". This is
stage 1 of five: the system's formats, before any string catalog.

## Decision
- **One module formats.** `kchess_ui::locale` holds the formatters, and `kchess_ui::dates` turns
  moments (milliseconds, civil dates) into its input. A page names what it shows, a
  `locale::Form` (`Date`, `NumericDate`, `MonthDay`, `MonthYear`, `LongMonthYear`, `Weekday`,
  `Time`, `DayTime`, `DateTime`), never a pattern. Counts, percentages and sizes go through
  `locale::count` and `locale::decimal` (`widgets::format_count`, `format_percent`,
  `format_bytes`).
- **Fixed forms stay only where a machine reads them**, named in `dates.rs`: ISO dates in file
  names and core queries (`today_iso`, `utc_today_iso`), PGN's `YYYY.MM.DD` (`today_pgn`;
  a played game's date is `kchess_domain::pgn::utc_date`), and the start field people type and `parse_start` reads back (`start_field`).
  The `dates` boundary test (`tooling/xtask/src/boundaries/dates.rs`) refuses a `strftime`,
  `strptime`, a `"%…"` pattern or a list of month names anywhere else in the app's sources.
- **ICU4X with its compiled data.** `icu_datetime` and `icu_decimal` 2 are the
  Unicode Consortium's own CLDR formatters; KChess already built `icu_locale_core`,
  `icu_provider` and `icu_segmenter` 2 through GPUI. The formatters are
  `FixedCalendarDateTimeFormatter<Gregorian, _>`, so only the Gregorian calendar's names and
  patterns are linked, not every calendar's. Compiled data covers every CLDR locale; a datagen
  step with a fixed list of locales would save a little more size, but needs a generated
  provider kept in step with each ICU4X upgrade, and a locale left off the list would quietly fall
  back to English formats. Revisit it if the release binary grows past the budget.
- **The system's region, read where the theme's facts are read.** `locale::system` reads, like
  `motion` and `contrast`, a fact of the machine the window is on, synchronously:
  `NSLocale.autoupdatingCurrentLocale` on macOS (with the region override `@rg=` and the 24-hour
  switch from `dateFormatFromTemplate:"j"`), `GetUserDefaultLocaleName` and the short time
  format on Windows, and `LC_ALL`, `LC_TIME`, then `LANG` on Linux. It lives in `kchess-ui`, not
  the core: the core may run as a service shared by several windows, and every formatter needs
  the answer at once, without a round trip. `follow_system` at launch and `refresh` when a window
  is activated read it again; until then, and in every test, the formats are en-US's, so tests
  read the same on every machine.
- **Plural forms follow the language of the text**, not the region's: a French region must not make
  "0 game". The Fluent catalog selects them (ADR 0900), while the number in the text follows the
  region ("1.204 games" in Germany). The `locale::counted` and `Formats::plural` helpers, through
  `icu_plurals`, that stood in until the catalog came are gone (2026-12-25).
- **English text, the region's formats.** Every word is English until stage 5, so the formats
  are those of English in the system's region: `locale::in_text_language` turns `de-DE` into
  `en-DE` ("4 Nov 2026, 16:05", "1.204"), and keeps the region's `-u-` keywords (its hour cycle).
  CLDR fills a region it has no English for from its region data (`en-PL`: 24 hours), so no
  German month name lands in an English sentence. A system locale with no region keeps its own
  language. Stage 5 drops this step for the languages it brings.

## Consequences
- 58 pattern strings (15 distinct patterns, the audit's 37 places and the tests and helpers
  around them) across 33 files became forms; the hand-made month and weekday names (Database's
  reports, Insights) and the "00:00–04:00" hours went through the same forms.
- Building the formatters takes a few hundred microseconds; each thread keeps one set and builds
  a new one only when the region changes.
- What remains for localization: a Fluent catalog with a pseudo-locale run of the layout audit
  (stage 2), every page through it (stage 3), logical edges and a right-to-left audit (stage 4),
  and two real locales (stage 5).
