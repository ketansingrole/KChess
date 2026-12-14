# 0934. Upgrade steps keep the order they shipped in

Status: Accepted. 2026-12-14.

## Context
A profile's `user_version` is how many steps of `MIGRATIONS` it has been through. KChess
2026.11.11 shipped 36 of them. A later change put its own step before the last shipped one, and
changed the list of fingerprints that guards them to match. A 2026.11.11 profile would then have
skipped the new step and repeated the shipped one, which fails, so the profile would not open.
No release carried the fault.

## Decision
- The shipped step is back in its place and the new one follows it.
- `cargo xtask release-version` compares the steps with those of the latest release's tag, for the
  profile and the game databases, and refuses when a shipped one moved or changed. The
  fingerprints could not see this: whoever moves a step also moves its fingerprint.
- `crates/kchess-core-store/tests/fixtures/profiles/` holds invented profiles in the exact schema
  of shipped releases. A test opens each, reads everything back twice, and checks that a profile
  from a newer release is refused without a byte of it changing.

## Consequences
- A development profile made between the two orders, with the new step but not the shipped one,
  does not open. None is known: both steps were on `main` together from the start.
