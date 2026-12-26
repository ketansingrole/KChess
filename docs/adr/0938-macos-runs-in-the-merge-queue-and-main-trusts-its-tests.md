# 0938. A pull request's macOS jobs run in the merge queue, and main does not test the queue's tree again

Status: Accepted, 2026-12-15.

## Context
Every change ran CI three times: on each push to its pull request, in the merge queue, and on the
push to main. Each run took two macOS runners, or three when it packaged, and GitHub ran short of
them. On 2026-12-15 four of the merge queue's five failed runs had no failing test: their macOS
jobs were cancelled after 15 minutes without a runner, and each cost a queue attempt of 15 to 37
minutes. In the green runs the macOS jobs waited 5 to 13 minutes for a runner, on a run whose
other jobs ended in 12.

The merge queue's run tests the pull request merged onto main, which is the tree main then holds:
with nothing merged outside the queue, the push to main ran the same tests on the same files.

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

## Consequences
A fault only macOS shows is found in the merge queue, not on the pull request: the queue removes
the pull request, and its next push again runs without macOS unless it is labelled `macos`. Label
it before fixing such a fault.

The queue puts a removed pull request back once when its own run is green (ADR 0401), which a
fault only macOS shows now leaves green: it costs one more run in the queue.

Mergify tests in a draft pull request while the queue's `batch_size` is above 1. Were it to merge
one on its own run, the push to main finds no tested tree and runs every test, macOS included.

A batch of several pull requests lands as several pushes to main, seconds apart; only the last has
the tree the queue tested. Run in full, the others cost about 653 runner-minutes in `gpui` and `headless`
over the 10 days to 2026-12-26 (10 pushes), 272 of them on macOS, and raced the last to save the
caches. So `queue-tested` also prints `superseded=true`, and both jobs are skipped, when main's tip
is a later commit that holds this one, whose tree the queue tested and whose own change reaches the
build, so that it runs both jobs and saves the caches. Otherwise, on any error, and when a run is
started again, the push runs in full. A release commit never asks. `check` and the other jobs run
on every push.

A commit in the middle of a batch then has no result of its own for the app, so a fault is bisected
on main to a batch, not a commit; running that commit's workflow again tests it. If the last push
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
