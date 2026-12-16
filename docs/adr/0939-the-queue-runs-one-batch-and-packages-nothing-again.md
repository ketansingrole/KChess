# 0939. The merge queue tests one batch at a time and packages nothing again, and a change outside the build runs no platform tests

Status: Accepted, 2026-12-16.

## Context
The 100 CI runs from 2026-12-13 to 12-16 took about 7,150 runner minutes: 46% on pull requests'
own pushes, 31% in the merge queue and 21% on pushes to main (ADR 0938 has since taken most of
the last). Three things in them were work done twice.

A pull request that changes packaging built the packages and the Windows installer on its own
run, and its batch built them again in the merge queue: about 800 of the minutes between the
two. In the queue the Windows installer's build was the slowest job, 25 minutes at the median,
where the slowest test job took 12.

Mergify tested up to five batches at once, each on top of the ones ahead of it. 10 of 32 queue
runs started while another was running. A macOS job waited about 4 seconds for a runner while
fewer than five other macOS jobs of CI ran, and 3 to 4 minutes once five did. 9 of 31 finished
queue runs failed, 7 of them with a macOS job cancelled, and a failed run ahead discards the
runs tested on top of it.

Every change that was not only documents ran the app's tests on three systems and the
workspace's on two. 2 of the last 24 merged pull requests changed nothing a crate is built
from (`.mergify.yml`; `.gitignore` and a skill).

## Decision
The queue's run does not package: `changes` answers `packaging=false` for a run on the queue's
own branch, as it does for a push to main. Each pull request in the batch packaged on its own
run, and main's nightly run packages what they made together. A release commit packages
wherever it runs.

`merge_queue.max_parallel_checks` is 1: a batch of up to three pull requests is tested, then the
next.

`cargo xtask scope` prints `build=`: whether a changed file belongs to a package, is a workflow
or action, or is one of the settings every build or lint reads (`scope_of`, which
`cargo xtask check-fast` already trusts). `gpui` and `headless` run only when it is true.
`check`, `deny`, `workflows` and `typos` run as before, so Linux still tests every such change.
A release commit, and a run that could not tell, run them all.

## Consequences
Two pull requests whose packages each build, and which break packaging together, are found by
the nightly run, which opens an issue, not by the queue.

A queued pull request waits for the batch ahead of it to finish. With a run of 12 to 20 minutes
and three pull requests to a batch, the queue lands nine an hour at most.

A file outside every package that only the Windows or macOS tests read would change without
those tests running. None is known; `EVERYTHING` in `tooling/xtask/src/check.rs` is where one
goes.

Mergify still tests in a draft pull request, as ADR 0938 needs, because `batch_size` is above 1.

## Where
- `.github/workflows/ci.yml`
- `.mergify.yml`
- `tooling/xtask/src/check.rs`: `scope_report`
- `tooling/xtask/src/workflows.rs`: `the_merge_queue_does_not_package_what_its_pull_requests_packaged`
- `tooling/xtask/src/workflows.rs`: `a_change_outside_the_build_runs_no_platform_tests`
