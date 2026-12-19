# 0571. Release notes reach App Store Connect as plain text it takes, checked before the tag

Status: Accepted. Recorded from code comments, 2026-12-11; notes for some platforms added
2026-12-19.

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
2026.12.1's notes for that comment on 2026-12-19); only the items for every platform and for
macOS; no Markdown headings, emphasis, code or link targets, and each symbol with a plain
look-alike (✕, ✖ and ✗ become ×) replaced by it. Any other refused character fails the command, naming it and
where to fix it. The refused characters are Miscellaneous Symbols, Dingbats and Miscellaneous
Symbols and Arrows (U+2600–U+27BF, U+2B00–U+2BFF), emoji and other pictographs
(U+1F000–U+1FAFF), variation selectors, the zero-width joiner and the combining keycap
(U+FE00–U+FE0F, U+E0100–U+E01EF, U+200D, U+20E3), and private use (U+E000–U+F8FF,
U+F0000–U+10FFFF). Empty notes become "Improvements and fixes.", and the text is cut at 4,000
characters. `release-verify` runs the same conversion before a tag, so a note the store would
refuse is rewritten before the release rather than found when it is published.

What's New in the Mac App Store must describe the Mac app (App Review guidelines 2.3 and
2.3.10), and 2026.12.1 went to review with a summary opening "KChess for Linux now runs on more
computers" and two Linux-only items. So an item can be for some platforms: its file names each
before its group (`fonts.linux.windows.fixed.md`; only `macos`, `windows` and `linux`, so a
misspelling fails `release-version` rather than joining the name), and `release-version` ends
its line with a tag the GitHub release shows as it is, `*(Windows, Linux)*`.
`kchess_delta::notes::Section::items` reads the tag into `Item::platforms` and takes it off the
text; an item without one is for every platform. `store-notes` keeps macOS's items and the app
its running platform's (`Platform::RUNNING`), leaving out a release with nothing for it; with no
item left the store gets "Improvements and fixes.". A summary paragraph that starts with
`Mac App Store:` is the store's summary in place of the shared one (`Section::store_summary`),
and the app never shows it; `release-version` refuses an Unreleased summary that names Linux or
Windows and not the Mac without one. `release-verify` does not, because 2026.12.1, left in
review as it went, would fail it.

## Consequences
A new symbol the notes need either gains a plain look-alike in `PLAIN_LOOK_ALIKES` or is written
in words. `every_section_of_whats_new_goes_to_the_store` runs every section of the notes,
published or not, through the conversion, and `a_close_button_symbol_becomes_a_plain_cross`
holds the 2026.11.7 failure, and `githubs_generated_credits_and_footer_stay_off_the_store` the
2026.12.1 one; `the_store_hears_only_of_the_mac_app` keeps other platforms' items and summary
off the store. Widening the refused ranges can fail a release that the store would
have taken; narrowing them lets a refusal reach publishing again.

## Where
- `tooling/xtask/src/store_notes.rs`: `plain`, `summary_for_the_store`,
  `app_store_connect_refuses`, `PLAIN_LOOK_ALIKES`, `APP_STORE_CONNECT_MOST_CHARACTERS`
- `crates/kchess-delta/src/notes.rs`: `Platform`, `next_platforms`, `split_tag`,
  `Section::items_on`, `Section::store_summary`
- `apps/gpui/src/whats_new.rs`: `Release::on`, `releases_up_to`
- `apps/gpui/whats-new/README.md`
- `tooling/xtask/src/release.rs`: `metadata`, which `release-verify` runs, and `date_notes`,
  which `release-version` runs
- `.github/workflows/app-store-publish.yml`
