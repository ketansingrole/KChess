# 0955. Spanish, French, Portuguese, Russian and Hindi ship as machine drafts

Status: Accepted, 2026-12-23. Extends 0902 from two languages to seven; its rules stand.

## Context
0902 added German and Arabic as machine drafts. The largest groups of chess players who still had
to read English read Spanish, French, Portuguese, Russian or Hindi.

## Decision
- **Five more drafts under 0902's rules**: every message, the same variables, a header saying the
  file awaits native review, and English for any message missing. The test is now
  `every_message_has_a_draft_in_every_language_with_the_same_variables`.
- **One list of languages.** `Language::TRANSLATED` orders the catalogs of an `Area`, and
  `said::TRANSLATIONS` those of the core, so a language is added in one place in each.
- **Portuguese is Brazilian.** Hindi keeps Latin digits, as Arabic does, to match the catalog's own.
- **The layout audit runs in each**, as in German and Arabic.
- **No English fragments inside a sentence.** "your" and "their" are chosen by the message, not
  passed to it.
- **Spoken moves (0951) use them too**, Portuguese with a Brazilian voice where the system lets
  KChess name one.
- **Settings offers the languages in a menu**, since nine choices no longer fit in one row.

## Consequences
A new en-GB message needs seven drafts. None of these files has been read by a native speaker.

## Where
- `crates/kchess-page-settings/src/language.rs`
- `crates/kchess-ui/src/text.rs`, `crates/kchess-ui/src/text/`, `crates/kchess-domain/src/said.rs`, `crates/kchess-domain/src/said/`
