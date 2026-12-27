# 0938. A pull request's macOS jobs run in the merge queue, and main does not test the queue's tree again

Status: Accepted, 2026-12-15. Amended 2026-12-25: a queue run leaves out a macOS job that passed on
its tree.

## Context
Every change ran CI three times: on each push to its pull request, in the merge queue, and on the
push to main. Each run took two macOS runners, or three when it packaged, and GitHub ran short of
them. On 2026-12-15 four of the merge queue's five failed runs had no failing test: their macOS
jobs were cancelled after 15 minutes without a runner, and each cost a queue attempt of 15 to 37
minutes. In the green runs the macOS jobs waited 5 to 13 minutes for a runner, on a run whose
other jobs ended in 12.

The merge queue's run tests the pull request merged onto main, which is the tree main then holds:
with nothing merged outside the queue, the push to main ran the same tests on the same files.

When GitHub finds no macOS runner the queue's run fails and its pull requests are queued again
(ADR 0292), which tested the same tree from nothing. Of 64 queue runs from 2026-12-23 to 12-25, 47
failed, 43 of them only for want of a macOS runner, and 20 of those 43 had passed the other macOS job.

`cargo xtask release-verify` requires the release commit's own push run to have passed every job
(ADR 0374).

## Decision
A pull request's own run takes no macOS runner: `gpui`, `headless` and `package` leave macOS out
of their matrices (`changes`' `macos` output). Its run in the merge queue, a push to main, the
nightly run and a run by hand take them as before. Two things bring macOS back to a pull
request's own run: a change to what only macOS builds, as `cargo xtask scope` reads it (a workflow
or action, the vendored GPUI, the toolchain, a file named for macOS, or Rust or a manifest that
names `target_os = "macos"`), a change to packaging, which builds the macOS package before it
lands, and the `macos` label, read when the run starts. A run that cannot tell takes the runners.

The merge queue's run uploads an artifact named for the tree it tests (`tested-tree-<tree>`). A
push to main asks `cargo xtask queue-tested` for a successful run of the queue, from this
repository's own branch, that carries the artifact for its tree and passed the app's and the
workspace's tests on every system. When there is one, `gpui` and `headless` restore their caches
and stop if both were found whole; a job with a cache to save runs as ever, tests included, since
that build is the cache. `check` runs every time: Linux runners are not short, and it writes
main's measurements. A release commit never asks, so ADR 0374 holds as written.

A queue run asks `cargo xtask macos-passed` which of `gpui (macos-latest)` and
`headless (macos-latest)` passed in an earlier queue run of its tree, and leaves those two out of
their matrices one by one. Every other job runs again. The passes of all the tree's runs count
together, since the latest may itself have left one out. Nothing is left out unless each of those
runs:

- is this repository's own queue's, by its event, branch and workflow (a run that is not is ignored);
- has a commit that holds the tree, so an artifact's name alone proves nothing;
- ended on its first attempt, and passed, or failed with every job that did not pass, but
  `ci-passed`, cancelled with no runner and no step. One real failure on the tree and every job runs.

`changes` may not read a job's annotations, so it does without GitHub's "not acquired by Runner".
An expired artifact, a list too long to read whole or any error from GitHub runs every job, and so
does running the queue's run again by hand. `queue-tested` holds a run to its commit's tree too, and
takes a successful queue run that left a macOS job out when `macos-passed`'s rule finds that job.

## Consequences
A fault only macOS shows is found in the merge queue, not on the pull request: the queue removes
the pull request, and its next push again runs without macOS unless it is labelled `macos`. Label
it before fixing such a fault.

The queue puts a removed pull request back once when its own run is green (ADR 0401), which a
fault only macOS shows now leaves green: it costs one more run in the queue.

Mergify tests in a draft pull request while the queue's `batch_size` is above 1. Were it to merge
one on its own run, the push to main finds no tested tree and runs every test, macOS included.

One pass of a macOS job on a tree is enough, so a test that fails now and then has fewer chances to
fail there. Of the 2026-12-23 to 12-25 runs, 9 of the 47 failed ones would have passed. One of the
nine, 51440595986, did fail a macOS test (`the_systems_voice_speaks_and_slower_takes_longer`) in a
job that an earlier run of the tree had passed. The two macOS passes may also come from different
runner images. A run that leaves a job out keeps no macOS screenshots or timings from it: they are
in the run that passed. It does not help when GitHub finds no macOS runner at all, as in 23 of the 43.

A batch of several pull requests lands as several pushes to main, seconds apart; only the last has
the tree the queue tested. Run in full, the others cost about 590 runner-minutes in `gpui` and
`headless` over the 10 days to 2026-12-26 (10 pushes), 209 of them on macOS, and raced the last to
save the caches. So `queue-tested` also prints `superseded=true`, and both jobs are skipped, when
main's tip is a later commit that holds this one, whose tree the queue tested and whose own change
reaches the build, so that it runs both jobs and saves the caches. Otherwise, on any error, and
when a run is started again, the push runs in full. A release commit never asks. `check` and the
other jobs run as before.

A commit in the middle of a batch then has no result of its own for the app, so a fault is bisected
on main to a batch, not a commit; `Re-run all jobs` on that commit's run tests it. If the last push
of a batch finds no macOS runner, its macOS caches are not saved until it is run again or another
push saves them.

When the question cannot be answered (GitHub's API fails, the artifact expired after three days),
main tests again.

## Where
- `.github/workflows/ci.yml`
- `tooling/xtask/src/check.rs`: `scope_report`
- `tooling/xtask/src/check.rs`: `names_macos`
- `tooling/xtask/src/queue_tested.rs`: `superseding_run`
- `tooling/xtask/src/workflows.rs`: `a_pull_request_leaves_macos_to_its_run_in_the_merge_queue`
- `tooling/xtask/src/workflows.rs`: `main_tests_nothing_again_that_the_merge_queue_tested`
- `tooling/xtask/src/workflows.rs`: `every_macos_job_of_ci_waits_for_the_merge_queue`
- `tooling/xtask/src/workflows.rs`: `the_merge_queue_leaves_out_only_the_macos_job_that_passed_on_its_tree`
