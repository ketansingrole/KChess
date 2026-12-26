# 0470. A Lichess study download keeps the account it started with, and Download all stops at the first refused save

Status: Accepted. Recorded from code comments, 2026-12-11.

## Context
The Lichess tab of the Studies page can switch accounts while a download is still going. A
download once read the tab's account again after it had switched, and went on with the other
account's login. Download all keeps every study of an account offline, one library command per
study; a save the library refuses there is a full library, and every save after it would be
refused the same way.

## Decision
`StudiesPage::download` takes the account once, when it starts, and passes it through `fetch`,
`merge_cloud` and `keep_offline`. `download_all` likewise holds the account it started with. It
stops at the first refused save and reports what it kept, the studies in variants KChess does not
play that it left out, whether edits made offline were kept beside a separate copy, and why it stopped (`downloaded_note`).

## Consequences
No step of a download may read `LichessTab::account` again. Download all never reports more than
one refusal; studies after it are not tried.

## Where
- `crates/kchess-page-studies/src/lichess.rs`: `StudiesPage::download`, `StudiesPage::fetch`, `StudiesPage::merge_cloud`, `StudiesPage::keep_offline`, `StudiesPage::download_all`, `downloaded_note`
