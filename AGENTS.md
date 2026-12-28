# AGENTS.md

KChess is Rust: `tooling/xtask/commands.txt` lists the tooling (read it: `cargo xtask --help` prints
the same after minutes of building); `cargo xtask check-fast` runs format, lints and the tests of
what you changed. A failing check names the rule it holds and the fix.
Everything below is what no check can catch.

In a fresh cloud container (no `target/`), run `tooling/cloud-build.sh` before the first `cargo`: it
unpacks main's own build instead of compiling every dependency.

## Judgment

- Fix the root cause. Reproduce or measure until the cause is known, and say so while it is
  still a guess. A longer timeout, a retry, a skip or a revert hides it: offer one only as a
  named stopgap beside the real fix. A bug fix keeps a test of the failure it fixes.
- Put a rule where every caller can reach it: chess rules in `kchess-domain`, everything that
  touches the network, files, credentials or engines in the core, reached by frontends through
  `core_api!` (`crates/kchess-contracts/src/core_api.rs`). Before building new UI or behaviour,
  reuse or extract the existing one rather than writing a second.
- Keep the interface quiet: only text that identifies an action, a decision, the current state
  or how to recover. Keep real state and consequences (errors, unsaved work, scores, sizes).
  Never send people to a website for something KChess can do itself.
- Rust code carries no comments (a check holds this). Say it in a name, a type or a test; file a
  shortcut as an issue; record a decision the code cannot show as an ADR in `docs/adr/`.
- A change a player would notice adds one sentence for players in `apps/gpui/whats-new/`.

## Working with the user

- Work on a branch and commit as you go. Push and open a pull request only when the user asks;
  until then the work has not run on Windows or Linux, so say so. CI runs on all three, macOS
  only in the merge queue unless the change is to macOS code or the pull request is labelled
  `macos` (ADR 0938).
- When CI fails, read every failed job and fix them all in one push. Never rebase a green pull
  request by hand or merge it yourself: the merge queue does.
- Putting a pull request in the merge queue is your job: never ask the user to tick Mergify's
  box or to comment. A pull request the user asked for is meant to merge, so mark a draft ready
  for review once its CI is green; the owner's own then join the queue by themselves and rejoin
  after a fix (ADR 0401). Queue any other yourself, once its CI is green, by commenting
  `@mergifyio queue` on it, and again after you fix what dequeued it. Skip one labelled `hold`.
- Releases: read `docs/releasing.md` first. Prepare a draft; publish, tag or push a tag only
  when the user asks.
- Several agents share this repository, each in its own worktree: never `git stash`, never
  commit in another session's checkout, remove your worktree once its branch has merged. Every
  worktree shares one stash, so where a tool or skill says to stash first (Mergify's stack
  commands do), commit the unfinished work instead.
- Run anything over a minute in the background with no input (`</dev/null`) and its output in a
  file; never wait in a `sleep` loop. The development shell is zsh on macOS (no `timeout`).
- Never point a development run at a real profile: `cargo xtask app` uses a scratch one.

## tstack skills

Where a [tstack](https://github.com/t3dotgg/tstack) skill and this file disagree, this file wins:
no skill rebases a green pull request or runs `gh pr merge`, and a bug fix keeps its test. Also:

- `full-send` is done when GitHub shows the pull request merged by the queue.
- `full-stop` labels its pull request `hold`, because the owner's pull requests join the queue
  by themselves once they are green and not drafts. The user removes the label to merge it.
- `@mergifyio queue` is the whole comment: no `leaving-pr-comments` note above it.
