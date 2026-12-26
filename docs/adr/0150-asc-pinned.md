# 0150. Workflows install asc only through the repository's action, at its pinned release

Status: Accepted. Recorded from code comments, 2026-12-10.

## Context
On 2026-11-30 the runner's Homebrew installed asc 7.2.0, which lacks `asc review details set`, and
the App Store submission stopped there.

## Decision
Every workflow that runs `asc` installs it through `.github/actions/install-asc`, which pins its
release; none runs `brew install asc`.

## Consequences
A newer asc arrives only when the pin moves.

asc's Apple silicon release, the only Mac CI runs on, is also pinned in
`tooling/xtask/src/pinned.rs` (`ASC_MACOS`), so the weekly Pins workflow reports a newer asc; a
test holds the action to exactly that URL and digest, so moving the pin moves what CI runs.

## Where
- `.github/actions/install-asc/action.yml`
- `tooling/xtask/src/workflows.rs`: `asc_is_installed_at_its_pinned_release`
- `tooling/xtask/src/pinned.rs`: `ASC_MACOS`, `the_asc_action_installs_the_pinned_release`
