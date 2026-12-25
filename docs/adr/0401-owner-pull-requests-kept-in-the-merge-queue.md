# 0401. The owner's pull requests are kept in the merge queue by merging main into them and queueing them again once

Status: Accepted, 2026-12-11.

## Context
The owner's pull requests join the merge queue by themselves once CI is green
(`.mergify.yml`'s `auto_merge_conditions`), and rejoin by themselves once CI on a new commit is
green. A pull request Mergify dequeued without a new commit stayed out until a person merged main
into it or queued it again. Of 36 dequeues among the last 60 pull requests (2026-12):
- 18 were `CONFLICT_WITH_BASE_BRANCH` and 11 "queue conditions no longer match" (the queue's
  `-conflict` condition): conflicts with main, nearly all in the comment baseline (a file
  since removed, ADR 0001) and `docs/adr/README.md` (one row appended per ADR), now and then in an
  ADR another pull request edited or in code (`apps/gpui/src/e2e/mod.rs`);
- 7 were `CHECKS_FAILED`, most of them macOS jobs GitHub found no runner for, which the Runner
  retry workflow (`cargo xtask runner-retry`) already queues again.

## Decision
`cargo xtask keep-queued`, run by `.github/workflows/keep-queued.yml`, looks at every open pull
request that the repository's owner opened from a branch of this repository onto `main`, that is
not a draft and is not labelled `hold`:
- It merges main into one that conflicts with it (`git merge-tree`), as a merge commit on top of
  the branch, never a rebase or a forced push, when only the ADR index
  conflicts. The index keeps both sides' rows, ordered by their file name (so by number), each row
  merged three ways by its link: a row changed on both sides, or a change to the text around the
  table on both sides, is left to a person.
  It pushes the merge with the workflow's token, which starts no `pull_request` run, so it
  approves a held CI run if GitHub made one and otherwise starts `ci.yml` on the branch with
  `base`, as the Dependabot hack workflow does. `ci-passed` then reports on the new head, and
  Mergify queues the pull request again by itself.
- Any other conflict is aborted and nothing is pushed. It comments once for each head commit and
  set of files, naming the files a person must merge, and labels the pull request `needs-merge`;
  the label is removed once the branch merges with main cleanly.
- It queues again (`@mergifyio queue`, through runner-retry's `queue_again`) a pull request
  Mergify dequeued for failed checks when its own `ci-passed` on its head is green, Mergify's
  report does not say it "failed tested alone" (the failure is then its own), no Runner retry run
  is still running (its end runs this again), and no `@mergifyio queue` comment by the workflow's
  bot was sent since its head commit's first check: at most once a commit, so a real failure
  cannot loop.

It runs when main moves, when Mergify's `Mergify Merge Queue` check run ends `Dequeued` (a GitHub
App's check runs start workflows; those made with a workflow's token do not), when a Runner retry
run ends, and every two hours for a lost event. One run at a time (one concurrency group), and
each run looks at every pull request, so a run GitHub drops while another waits loses nothing.

ADR number collisions are not renumbered. The documents test accepts two ADRs with one number
(0156 and 0157 each have two), and renumbering one would have to rewrite every mention of its
number, in other ADRs and in other open pull requests, which no tool can find with certainty.
The index keeps both rows.

### Trust
The workflow runs main's copy of itself and builds main's xtask, never a pull request's. It only
reads the branches as files: git's merge takes no merge driver, filter or hook from the tree. It
touches only the owner's own branches of this repository, which the owner could push to anyway; a fork's branch is never
fetched. The token can push to every branch of this repository, but `main` takes only the merge
queue's merges, and only the owner's pull request branches are pushed to.

## Consequences
A conflict in the ADR index no longer needs a person. A pull request that needs one carries `needs-merge` and one comment naming the files. A new file that is written by a
tool, or only appended to, and often conflicts gets its own merge in `merge_in`. A pull request
dequeued twice on one commit for a batch's failure needs a person the second time.

## Where
- `tooling/xtask/src/keep_queued.rs`: `eligible`
- `tooling/xtask/src/keep_queued.rs`: `merge_main`
- `tooling/xtask/src/keep_queued.rs`: `merge_adr_index`
- `tooling/xtask/src/keep_queued.rs`: `start_ci`
- `tooling/xtask/src/keep_queued.rs`: `person_comment`
- `tooling/xtask/src/keep_queued.rs`: `requeue_decision`
- `tooling/xtask/src/runner_retry.rs`: `queue_again`
- `.github/workflows/keep-queued.yml`
- `.mergify.yml`
