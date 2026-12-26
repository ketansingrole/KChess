# 0902. German and Arabic ship as machine drafts, chosen from the system or in Settings

Status: Accepted, 2026-12-10.

## Context
Stage 5 of localization (ADR 0084 for formats, ADR 0900 for the catalog, ADR 0901 for right to
left): the catalog, the pseudo-locales and the right-to-left layout were in place, but English was
still the only language a person could read. Two real languages test the parts a pseudo-locale
cannot: German, whose words run long and whose nouns compound, and Arabic, which reads right to
left and has six plural forms.

Nobody on the project reads either language well enough to write them. The owner approved
machine-drafted catalogs on the condition that they say so.

## Decision
- **Two catalogs, marked as drafts.** `crates/kchess-ui/src/text/de.ftl` and `de/<area>.ftl`,
  and `ar.ftl` and `ar/<area>.ftl`, translate every en-GB message (3,503 each). They were drafted
  by machine and **await review by native speakers**; every file says so in its header, in its own
  language and in English, and a test fails if one does not. Until a reviewer signs a file off,
  treat its wording as a draft: correct it freely.
- **Every message, with the same variables.** A test (`every_message_has_a_german_and_an_arabic_draft_with_the_same_variables`)
  fails when an en-GB message has no German or Arabic entry, when an entry names other variables,
  or when a file holds an unreadable entry. A new en-GB message therefore needs its two drafts in
  the same change.
- **English per message.** A language's bundle holds the en-GB catalog first and its own entries
  over it (`add_resource_overriding`), so a message missing from a translation, or an entry Fluent
  cannot parse, reads in English rather than as its id.
- **The system chooses; Settings overrides.** `text::follow` takes the language from the
  development pseudo-locale, then the person's choice, then the system's language
  (`locale::display_language`: `LC_ALL`, `LC_MESSAGES`, then `LANG` on Linux and the display
  language on Windows, not the regional format `locale::system` reads), then English. Appearance › Language offers System, English (UK), Deutsch and
  العربية, each in its own name; the choice is a view preference (`kchess:interface-language`,
  a language tag), so every KChess app on the profile follows it. Changing it relabels the menus,
  sets the layout direction (ADR 0901) and redraws every window at once.
- **Formats follow the words.** Dates and numbers are written in the chosen language in the
  system's region (`de-US` for German on an American system), and Arabic keeps Latin digits
  (`-u-nu-latn`) so the numbers the catalog writes as digits match the ones ICU formats.
- **Domain names through the catalog.** Variant names and their rules, speed names, piece names and
  side names that pages show come from the catalog (`text::variant_named`, `variant_hint`,
  `speed_of`, `perf_named`, `piece_named`, `side_named`), not from `kchess-domain`'s English
  labels, which stay as data (PGN tags, wire keys).
- **The audit runs in both.** The layout audit opens every page at every audit size in German and
  in Arabic, as it does under the pseudo-locales.

## Consequences
- Every new en-GB message costs two more lines. Writing the drafts is part of the change; the test
  says which are missing.
- A page that built text when it opened (a list's labels kept in its state) shows the earlier
  language until it is opened again; the shell, the menus and everything drawn each frame change
  at once.
- Messages the core composes (errors, notices, Lichess's reasons; about 1,100 literals in
  `kchess-core*` and `kchess-contracts`) still arrive in English. Giving them ids is the next step.
- The speech model, voice commands and Quick Pick's search keywords stay English.
