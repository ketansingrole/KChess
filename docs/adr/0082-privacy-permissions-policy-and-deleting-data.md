# 0082. Lichess permissions when needed, a policy made from the sources, and Delete all data

Status: Accepted, 2026-12-09. When the files go is superseded by [0211](0211-delete-all-data-erases-before-quitting.md).

## Context
The first Lichess sign-in asked for 20 permissions, email and private messages among them, though
most players never use the features behind them. The privacy policy was written by hand and had
fallen behind the addresses the core reaches (Chess.com, TCEC through GitHub, the cloud evaluation,
Lichess's picture hosts). About did not link to it, the ChatGPT row did not say what goes to
OpenAI, and nothing deleted a profile's data and its key in the system keychain. Apple's Human
Interface Guidelines (Privacy) and OAuth practice both ask for access only when a feature needs it,
with its reason, and for a way to delete what an app keeps.

## Decision
- **Incremental Lichess permissions.** `oauth::scopes` holds the sign-in set (`SIGN_IN_SCOPES`:
  playing, challenges, following lists, preferences, puzzles and studies, which background reads
  need) and the feature scopes (`FEATURE_SCOPES`), each with what it lets KChess do. Email is no
  longer asked for at all, and KChess no longer reads the account's email address
  (`accountEmail` is gone).
- A 403 that names a feature scope (Lichess answers `Missing scope: msg:write`) is a login
  error worded with the feature's reason ("Lichess has not yet allowed KChess to send private
  messages. Reconnect to allow it."), and the policy shared by every Lichess client remembers the
  scope (`WantedScopes`). The features already answer a refused login with `NeedsReconnect`, so
  each one asks to connect again rather than failing.
- A sign-in asks for the sign-in set, the scopes the connected accounts' logins hold now
  (`POST /api/token/test`; a failure there only logs) and the wanted ones. Existing logins with
  all 20 scopes keep working, and connecting again keeps what they had, email aside.
  `loginChecks` reports only a missing sign-in scope, so Settings does not ask everyone to
  reconnect. One account's grants are asked for every account signed in afterwards: the browser
  chooses the account, after the scopes are sent.
- **The policy is made from the sources.** Each `Source` in `kchess-upstream/src/sources.rs`
  says what KChess sends it (`sends`); picture hosts and GitHub's downloads joined as
  `OTHER_ADDRESSES`. `cargo xtask privacy-policy` writes the list into the in-app policy
  (`apps/gpui/help/privacy-hosts.md`) and between the `hosts` markers of `site/privacy.html`;
  xtask's tests fail when either differs from what the sources make or leaves out any host named
  in `sources.rs`. The updater's checks, outside the core, are written in the policy by hand.
- **The policy opens inside KChess.** It is a Help article ("Privacy"); About links to it through
  the Settings host (`Host::open_privacy`).
- **ChatGPT says what goes to OpenAI** on its Settings row, before and after connecting
  (`ai::SENT_TO_OPENAI`).
- **Delete all data** (Settings › Storage) asks with a danger dialog, where Return cancels. The
  core's `deleteAllData` marks the profile (`ProfileClaim::ask_to_erase`), signs every account out
  on Lichess, disconnects ChatGPT and removes the profile's key from the keychain
  (`Credentials::forget`). The files go when the core closes, once its database and engines are
  shut, and the app quits to get there; whatever could not be removed then (a log a Windows app
  still holds) is tried once more at the next start, which drops the mark whatever happens, so a
  stray mark can never empty a profile the person has used since.

## Consequences
A new Lichess feature that needs another scope adds it to `FEATURE_SCOPES` with its reason; a new
address adds a `Source` with `sends` and `cargo xtask privacy-policy` writes the policy again.
Deleting is complete only when KChess quits.

## Where
- `crates/kchess-core-lichess/src/lichess/oauth/scopes.rs`, `oauth.rs`, `client.rs`, `policy.rs`
- `crates/kchess-upstream/src/sources.rs`, `tooling/xtask/src/privacy_policy.rs`
- `apps/gpui/help/privacy.md`, `apps/gpui/help/privacy-hosts.md`, `site/privacy.html`
- `crates/kchess-page-settings/src/updates.rs`, `ai.rs`, `data.rs`, `host.rs`
- `crates/kchess-core-base/src/profile_lock.rs`, `secrets.rs`, `capabilities.rs`
- `crates/kchess-core/src/facade/system.rs`, `core.rs`, `facade.rs`
- `crates/kchess-core-lichess/src/lichess/accounts/mod.rs`: `Lichess::followed_users`, `Lichess::send_message`
- `crates/kchess-contracts/src/core_api.rs`: `AccountsApi` (`loginChecks`), `SystemApi` (`deleteAllData`)
