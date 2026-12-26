# 0453. Store tests drive a temporary profile through the store's typed calls, with a fake keychain and a second connection to seed and inspect the file

Status: Accepted. Recorded from code comments, 2026-12-11.

## Context
The store's tests need a real `kchess.db` on disk, the one-time import of an earlier release's
profile, and the login and token calls, without the OS keychain. They also need to seed rows as an
earlier release wrote them and to read what the store stored, ciphertext included, outside its
typed calls. Several facts they depend on cannot be read from the fixture's code:

- A real keychain's ciphertext is opaque, so a test could not tell a stored token was encrypted. A
  keychain can also be present yet locked, when stored ciphertext cannot be decrypted.
- The core opens its database with `PRAGMA journal_mode = WAL`, so a second connection to the same
  file can read and write beside the core's. The schema exists only once the core has opened and
  migrated the file.
- A number read back from SQLite or computed by the store can be a whole-number float (`1508.0`)
  where a test expects `1508`, and `serde_json::Value` equality tells the two apart.

## Decision
`Store` keeps the profile in a temporary directory, kept until the value drops, so a test can
close and reopen it (`reopen_with`) as a relaunch with another keychain. The fake secret store
"encrypts" by prefixing `ENCRYPTED_PREFIX` (`enc:`); `Secrets` says whether encryption is
available and whether ciphertext decrypts, so `Secrets::OFF` and a locked keychain are both
expressible. `read` and `write` run the one-time import and the sealing of waiting legacy logins
(once per start) before the call and answer the JSON a frontend sees. `rows` and `exec` open their
own connection only after the core has opened the file. `canonical` writes whole-number floats as
integers before tests compare JSON.

## Consequences
A test sees a stored token as `enc:<token>`; a change to the fake encryption must keep it
readable. The second connection relies on the core's WAL mode and on the core opening the file
first. Comparisons of numbers go through `canonical`, or they fail on `1508.0` against `1508`.

## Where
- `crates/kchess-core-testkit/src/store.rs`: `Store`, `Secrets`, `encrypt`, `Store::connection`, `canonical`
- `crates/kchess-core-store/src/store/mod.rs`: `open`
