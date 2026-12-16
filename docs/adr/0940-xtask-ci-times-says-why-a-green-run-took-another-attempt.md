# 0940. `ci-times` says why a green run took another attempt

Status: Accepted, 2026-12-16.

## Context
From 2026-12-11 to 12-16, 52 green CI runs had passed only at a second, third or fourth attempt,
and nobody knew why: a flaky test, a runner GitHub never found, or a person running it again. Read
attempt by attempt: 31 earlier attempts in 24 runs had only jobs cancelled with no runner (all
macOS), 27 in 27 runs were never run at all, since GitHub holds a pull request's run that a
push by `GITHUB_TOKEN` starts until it is approved and counts the approval as an attempt, and
three had a job that failed: one flaky test and two downloads. No run was run again with nothing
failed.

A job GitHub found no runner for is cancelled with no runner's name; an attempt held for approval
concludes `action_required` and has no jobs. The Runner retry and the approving workflows act as
`github-actions[bot]`.

The `gh` of a development container did not know `--allow-escape-sequences`: every log read
failed, and the report said no test had failed.

## Decision
- For every green run of more than one attempt, each attempt is read, and each one before the
  last is counted under what stopped it: held for approval; no runner, when every job that failed
  or was cancelled has no runner's name; a job that failed or was cancelled; or nothing.
- The table counts attempts, the runs they belong to on pull requests and on main, and whether a
  workflow or a person started the next attempt. The jobs that failed and then passed are named
  with the tests their logs name.
- A log read that `gh` refuses for the flag it does not know is asked again without the flag.

## Consequences
A week's report separates GitHub's runner shortage and held runs from tests that fail by chance.
One more read per attempt of each such run. A new way for an attempt to end without a failed job
shows as "Nothing failed" until it is given a name.

## Where
- `tooling/xtask/src/ci_times.rs`: `read_attempts`, `cause`, `stopped`, `attempts_table`,
  `without_a_flag_gh_lacks`
