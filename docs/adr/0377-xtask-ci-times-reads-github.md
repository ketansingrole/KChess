# 0377. `ci-times` reads GitHub eight at a time, asks a read again on a server error, and leaves out a run it still cannot read

Status: Accepted. Recorded from code comments, 2026-12-11.

## Context
The weekly CI times workflow (`.github/workflows/ci-times.yml`) has 35 minutes. Each read of
GitHub waits one to four seconds, so on 2026-12-07 a week of 887 CI runs read one at a time
outlasted the workflow. GitHub also answers a share of reads with a server error, in spells
minutes long: on 2026-11-16 one 502 among a week's hundreds of reads failed the whole report, and
on 2026-12-07 one run's three reads in a row did (#938), while minutes later 80 reads in a row
were answered. `gh` reports such an answer as `gh: Server Error (HTTP 502)`.

## Decision
- `READS_AT_ONCE` (8) reads are asked of GitHub at once; answers keep the order they were asked.
- Every call the report makes only reads, so asking again changes nothing: a read answered with
  an HTTP 5xx is asked again after ten seconds more each time, `ATTEMPTS_PER_READ` (3) times in
  all, and never more, whatever GitHub answers. Any other error is final.
- A run whose jobs still answer a server error is left out of the report and named with a link
  under it. Any other error, or no run read at all, fails the report.
- A failed job's log GitHub no longer keeps names no test, but the job still counts. Every log and
  every attempt GitHub did not give is named with a link under the report, so nothing found is
  never confused with nothing read.

## Consequences
The report finishes within the workflow's time and survives GitHub's short spells of 502s, at
the price of a report that may leave out a few named runs. Raising the concurrency or the
attempts trades against GitHub's rate limits and the 35 minutes.

## Where
- `tooling/xtask/src/ci_times.rs`: `READS_AT_ONCE`, `answers`, `ATTEMPTS_PER_READ`,
  `read_again_on_server_error`, `pause_before`, `server_error`, `read_jobs`, `unread_note`,
  `report_for`
