# 0925. A scored result is saved under a key and resent

Status: Accepted. 2026-12-13.

## Context
A puzzle attempt (`recordPuzzleAttempt`) and a finished run (`saveRun`) each add a row, so a
save that is sent twice is counted twice. Neither page sent one again: when the connection
dropped after the call was sent, the page only logged the failure, and the result was lost
if the core had not committed it.

## Decision
- Both inputs take an optional `key` (1 to 64 letters, digits and hyphens). The core keeps
  the first commit under a key and answers a repeat as it answered the first: the row is not
  added again, and the run's best is judged against the other runs only.
- The app gives each attempt and run a fresh key when it is made, and
  `kchess_ui_app::saves::resent_until_answered` sends the same call again after 1, 3 and 10
  seconds while the answer says it may have been done (the connection was lost or timed
  out). A refusal is not sent again.
- Calls without a key are kept as before, each as its own row; the ledger marks both methods
  replay-safe for calls that carry their key.
- The profile migration adds `runs.saveKey` with a unique index over keyed rows; the puzzle
  database adds `puzzle_attempts.save_key` in its own schema step, which runs again safely.

## Consequences
- A result is counted once however many times its save is sent.
- The profile migration raises the profile's version, so an older release refuses the
  migrated profile and leaves it untouched (ADR [0214](0214-sqlite-migrations-user-version.md)). The puzzle database's new column is
  ignored by an older release, which saves its attempts without a key.
