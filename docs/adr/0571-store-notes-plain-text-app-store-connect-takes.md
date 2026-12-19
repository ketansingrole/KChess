# 0571. Release notes reach App Store Connect as plain text it takes, checked before the tag

Status: Accepted. Recorded from code comments, 2026-12-11.

## Context
App Store Connect takes a release's notes for What's New and TestFlight's What to Test as plain
text of at most 4,000 characters, and refuses the whole text when it holds an emoji, a
pictographic symbol, a variation selector or a private-use character. The notes come from
`apps/gpui/WHATS_NEW.md`, Markdown as the GitHub release holds them, and they name the app's own
buttons, some of which are symbols: the Settings window closes with ✕. On 2026-11-09, 2026.11.7's
notes said "Close it with ✕ or Escape", App Store Connect refused them, and the published release
never reached TestFlight or App Review.

## Decision
`store-notes` (run by `.github/workflows/app-store-publish.yml`) turns the notes into plain text:
only the summary and the Added, Changed and Fixed items, read as the app reads them
(`kchess_delta::notes::Section`), so the contributor credits, the HTML comment and the Full
Changelog link GitHub's generated notes add stay on the GitHub release (App Store Connect refused
2026.12.1's notes for that comment on 2026-12-19); no Markdown headings, emphasis, code or link
targets, and each symbol with a plain look-alike
(✕, ✖ and ✗ become ×) replaced by it. Any other refused character fails the command, naming it and
where to fix it. The refused characters are Miscellaneous Symbols, Dingbats and Miscellaneous
Symbols and Arrows (U+2600–U+27BF, U+2B00–U+2BFF), emoji and other pictographs
(U+1F000–U+1FAFF), variation selectors, the zero-width joiner and the combining keycap
(U+FE00–U+FE0F, U+E0100–U+E01EF, U+200D, U+20E3), and private use (U+E000–U+F8FF,
U+F0000–U+10FFFF). Empty notes become "Improvements and fixes.", and the text is cut at 4,000
characters. `release-verify` runs the same conversion before a tag, so a note the store would
refuse is rewritten before the release rather than found when it is published.

## Consequences
A new symbol the notes need either gains a plain look-alike in `PLAIN_LOOK_ALIKES` or is written
in words. `every_section_of_whats_new_goes_to_the_store` runs every section of the notes,
published or not, through the conversion, and `a_close_button_symbol_becomes_a_plain_cross`
holds the 2026.11.7 failure, and `githubs_generated_credits_and_footer_stay_off_the_store` the
2026.12.1 one. Widening the refused ranges can fail a release that the store would
have taken; narrowing them lets a refusal reach publishing again.

## Where
- `tooling/xtask/src/store_notes.rs`: `plain`, `app_store_connect_refuses`, `PLAIN_LOOK_ALIKES`,
  `APP_STORE_CONNECT_MOST_CHARACTERS`
- `tooling/xtask/src/release.rs`: `metadata`, which `release-verify` runs
- `.github/workflows/app-store-publish.yml`
