# 0940. A scheduled check's issue names what failed, and Stress's closes after five passes

Status: Accepted, 2026-12-16.

## Context
A failed scheduled run opened "Scheduled run failing: <name>" and the next pass closed it. Stress
finds races, so it fails on some nights and passes on others: 21 of its 38 nights from 2026-11-07
to 12-15 failed, and its issue opened and closed six times (253, 394, 414, 464, 611, 980), each
close a night's pass with the race still there. The issue held only the run's link, so which test
failed, and on which platform, took reading each job's log.

The report also took a red run for a pass. On 2026-12-10 and 12-15 GitHub found no macOS runner for
Stress ("The job was not acquired by Runner of type hosted"); the job ended cancelled, the run
failed, and `contains(needs.*.result, 'failure') || contains(needs.*.result, 'cancelled')` was
false in the report job. The 12-10 run closed 980 as passed, and the 12-15 run opened nothing.

## Decision
`cargo xtask scheduled-report` keeps the issue, for every scheduled workflow:

- It reads the run's jobs from GitHub. Any finished job that is not a success or skipped makes the
  run a failure, whatever `needs` says.
- The issue, and each later failure's comment, has a line for each such job: the tests its log
  names as failed, else the steps that failed, else that GitHub found no runner for it.
- A run whose only failures are jobs without a runner writes nothing while Runner retry will run it
  again (ADR 0292); once six hours brought no runner, it is reported.
- The issue closes after `greens` scheduled runs passed in a row, counted from the workflow's run
  history. A pass short of that adds a comment with the count.

Stress asks for five: the longest run of green nights that a failure followed was four (2026-12-11
to 12-14), so five is the shortest streak the history never broke. A test pins the number to that
history. Every other workflow keeps one pass: Nightly CI, Fuzz, CI times, Download sources and Bad
networks failed for a cause that stayed until it was fixed, and three of them run weekly, where
five passes would hold a fixed issue open for five weeks.

## Consequences
A pull request that fixes the cause still closes the issue by naming it; a later failure opens a
new one. A night that found no runner in six hours counts as a failure of Stress and restarts
its count, because that platform tested nothing. The report job needs `actions: read` and `checks: read`, and builds
xtask when main's cache has none for its sources.

## Where
- `tooling/xtask/src/scheduled_report.rs`
- `.github/actions/scheduled-report/action.yml`
- `.github/workflows/stress.yml`
