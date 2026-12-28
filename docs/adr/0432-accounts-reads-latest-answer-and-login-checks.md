# 0432. The accounts show only their latest reads, ask Lichess about logins at start and on connect, and count syncs apart from actions

Status: Accepted. Recorded from code comments, 2026-12-11.

## Context
`Accounts` holds what the core says of the accounts, and several of its reads can be in flight
at once, answered by the core on its own threads in any order.

- The login checks (`loginChecks`) and each connected account's details (its kid mode,
  `AccountKid`) ask Lichess, so they are not read on every refresh. The check at start ran before
  the first accounts read had answered and found no account, so no account's kid mode was read
  until another was connected.
- The check at start could answer after the one a connect asked for: the login just connected
  again was then still shown as lacking its permission.
- A details read asked before a kid mode write (`set_kid`), or an earlier write, answering after
  it put back the mode the write changed.
- The `usage` reads, a sync's among them, are not part of `Reads`. A sync's read arriving after a
  later one (another window's sync, Sync all's Chess.com one) showed less downloaded than the
  account had.
- A game sync takes minutes on a big account. The core runs one sync per account at a time and
  joins a second sync of the same account to the running one
  (`crates/kchess-core-lichess/src/lichess/accounts/sync.rs`: `sync_account`).
- `kchess-ui-app` cannot reach what the app does when accounts change: telling the online state
  an account connected, letting the pages forget a signed-out account (the puzzles' chosen
  account), and starting the pages afresh.
- An action's or sync's answer carries the accounts as the core held them when it answered. A
  change shown meanwhile (a player followed, game alerts turned off) may be missing from it: a sync
  of the signed-in account that ended after a follow took the player off Following until the next
  read, and the page, sorting then, put everyone after the one that came online (Windows CI,
  2026-11-28); two game alert switches answered the other way round left the first one's.
- Lichess authorises whichever account is signed in to the browser, so connecting again can hand
  back an account that is already connected.
- Removing a followed player once handed online play to the first connected account.
- The online state reads the accounts when told an account connected, and the pages started afresh
  after a sign-out read and refresh the accounts themselves.

## Decision
- The login checks are read once at start and after each connect (`Accounts::check_logins`),
  and the connected accounts' details with them. `details_asked` keeps the accounts, in lower
  case, asked about since the last check; an account first known from a later accounts read is
  asked about then (`read_new_details`), as part of that check.
- A failed login check keeps the checks already known and is logged; each feature still asks to
  reconnect when Lichess refuses it.
- `login_reads` is an `Epoch` over the login checks and the details read with them: only the
  latest check's answers count.
- `kid_writes` holds an `Epoch` per account, by its name in lower case: a details answer asked
  before the latest write keeps the mode that write set.
- `usage_reads` is an `Epoch` over every `usage` read: only the latest one's answer is shown.
- Game syncs are counted in `syncs`, apart from `busy` (an account action: connecting,
  following, importing, signing out or removing), so syncs run beside the actions;
  `Accounts::working` is either.
- The app sets `AccountHooks` as a global; until it does, nothing else happens. Its
  `signed_out` hook is told whether any account is left.
- A sync's or a write's answer (`Accounts::answered`) is shown only when no change has been shown
  since it was sent (`Reads::edited_since`); otherwise the accounts are read again instead. An
  action whose next steps read its answer (a connect, an add, a sign-out:
  `Accounts::adopt_answer`) shows it at once and reads again when a change was shown since.
  Showing a change made here (`Accounts::adopt`) counts as an edit, so a read started before it
  is read again (`Answer::Again`, ADR 0119).
- `Accounts::connect` treats an answer naming an account already connected (compared in lower case)
  as that account's login renewed: it says so and does not switch play or sync.
- Every connect that ends signed in, a renewed login too, emits `SignedIn` once the accounts are
  shown. Whatever shows a reconnect banner listens with `accounts::on_sign_in` and reads again only
  what asked for the permission; watching the accounts is not enough, because a renewed login
  changes neither the accounts nor the active one. An action that was refused (joining, leaving,
  kicking) is never sent again by itself: its banner goes and its button is there to press.
- The `connected` hook runs only after the update that adopted the connect's answer, so the online
  state reads the accounts holding the new one.
- `Accounts::follow` calls its `done` only after the update that adopted the add's answer
  (`window.defer`), so a caller that reads the accounts on hearing it sees the player followed.
- `Accounts::add_chesscom` calls its `done` with whether the list of Chess.com players grew, however
  the add's sync went: a failure is said in a message, and the player stays added, as the core
  keeps it ([0011](0011-kchess-core-chesscom-removal-wins.md)). A caller takes `true` to mean the
  player is listed, not that their games were read.
- After a sign-out or removal, the account chosen for play is kept while it is still connected,
  else the first connected one, and written back to `ViewPreference::OnlineAccount`.
- A sign-out (not the removal of a tracked player) starts the pages afresh so nothing kept for the
  account outlives it; `restart_pages` is deferred past the update so the new pages read the
  accounts as the answer left them.

## Consequences
A new read of the login checks, details, or usage must start its `Epoch` and check it on
answering, or an older answer can overwrite a newer one. A new view with a reconnect banner that
does not listen to `SignedIn` keeps the banner after the player has signed in. Another window's
sign-in is not heard. Kid mode stays unknown for a login
without the permission. A change to the core that stopped joining syncs of one account would
let two run at once from this entity.

## Where
- `crates/kchess-ui-app/src/accounts/mod.rs`: `Accounts` (`login_checks`, `details`,
  `details_asked`, `busy`, `syncs`, `usage_reads`, `login_reads`, `kid_writes`), `AccountHooks`, `SignedIn`, `on_sign_in`
- `crates/kchess-ui-app/src/accounts/details.rs`: `Accounts::check_logins`, `read_new_details`,
  `read_details_of`, `set_kid`
- `crates/kchess-ui-app/src/accounts/usage.rs`
- `crates/kchess-ui-app/src/accounts/syncs.rs`
- `crates/kchess-ui-app/src/accounts/login.rs`: `Accounts::connect`, `Accounts::after_sign_out`
- `crates/kchess-ui-app/src/accounts/online.rs`: `active_account`
- `apps/gpui/src/shell.rs`: `restart_pages`
- `crates/kchess-ui-app/src/accounts/reads.rs`: `Accounts::adopt`, `Accounts::adopt_answer`,
  `Accounts::answered`, `Accounts::refresh`,
  `tests::a_sync_sent_before_a_follow_leaves_the_player_followed`
- `crates/kchess-ui-app/src/accounts/players.rs`: `Accounts::follow`
- `crates/kchess-ui-app/src/accounts/chesscom.rs`: `Accounts::add_chesscom`
