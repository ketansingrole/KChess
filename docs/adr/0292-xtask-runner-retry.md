# 0292. A CI, App Store publish or scheduled run that failed only for want of a runner is run again, or its merge queue batch queued again

Status: Accepted. Recorded from code comments, 2026-12-10.

## Context
GitHub sometimes finds no runner for a job and ends it unstarted after about 15 minutes, with the
annotation "The job was not acquired by Runner of type hosted even after multiple attempts". On
2026-12-01 GitHub ran short of macOS runners from 14:00 to 22:30 UTC: 31 macOS jobs never started,
22 of them in the merge queue, and each of those dequeued its pull requests until someone queued
them again by hand. Such a job never ran a line of KChess, so trying it again hides nothing.

The wait is GitHub's, not the job's `timeout-minutes`, which counts only once a runner has the job:
on 2026-12-07 a `gpui (macos-latest)` job with a 60-minute limit ended unstarted after 18 minutes.
On 2026-12-16 the App Store publish for v2026.12.1 (run 49894388731, `macos-latest`, a 15-minute
limit) ended the same way after 15 minutes, beside GitHub's notice that macOS arm64 runners were
short. Nothing reran it, and the release was not sent to App Review for three days. A longer limit
or another macOS label would not have found it a runner.

Scheduled workflows were not followed either. Stress found no macOS runner on 2026-12-10, 12-15 and
12-22 (run 51022453200), so those nights tested nothing on macOS and nobody ran them again. Nightly
CI, followed as CI, recovered by itself on 2026-12-22 on its sixth attempt, but its report added a
comment to issue 1343 for every attempt.

The summary job `ci-passed` (`.github/workflows/ci.yml`) fails whenever another job did not pass, so
it is never itself evidence of what went wrong.

A run again by the workflow's own token also ends in a `workflow_run` event. On 2026-12-07 runs
47795268754 and 47826240024 lacked runners on their second attempt as well, and each waited for a
person until the retry ran more than once.

For a merge queue run, Mergify has already dequeued the pull requests it tested and closed its
draft, so running the draft again decides nothing. The run can end before Mergify has dequeued
them: #603 on 2026-12-02 still showed "Running merge queue checks" when the command read it, and
"Dequeued — checks failed" 20 seconds later. Mergify also ignores a `queue` command "because it is
already running from a previous command" for a while after it dequeues a pull request a command
queued: on #669 and #975 it ignored the command 6 to 13 seconds after and took it 83 seconds after.

## Decision
The Runner retry workflow (`.github/workflows/runner-retry.yml`) runs `cargo xtask runner-retry`
after each failed run of CI, of "Publish to the App Store" and of every workflow that keeps a
scheduled report (ADR 0940). The publish's job starts
again from its first step, and leaves a version already with Apple alone, so running it again
never restarts a review. A run counts as failed only for want of a runner when every failed job
but `ci-passed` was cancelled with no runner, no step, and GitHub's "not acquired by Runner"
annotation; a job's own output cannot fake the first two. Any other failure (a test, a build, a
timeout, a job cancelled after it started) is left as it is, and so is a run of a fork's code,
whose `ci.yml` is the fork's own.

- A pull request's, main's or a release's run has its failed jobs run again (`gh run rerun --failed`) for as
  long as GitHub keeps finding no runner, until `RUNNERS_FOR` (six hours) after the last attempt
  that a push or a person started; the command's own attempts, made as `github-actions[bot]`, do
  not count, a person's run again a day later does. Each attempt's end calls the command again, so
  it looks about every 15 minutes. An outage longer than six hours needs a person.
- A scheduled run's report asks the same question (`unfinished_run_will_run_again`) and writes
  nothing while the run will run again: the later attempt runs the report again. It counts 15 minutes
  (`REPORT_ENDS_WITHIN`, the report job's limit) more than the run has waited, so the attempt the
  command gives up on is always reported.
- A pull request's run is left once GitHub lists no pull request for it (it does not once the pull
  request is closed), or once the pull request has a newer commit: running the old one again
  would cancel the new one's run.
- A merge queue run (`mergify/merge-queue/*`, a draft opened by `mergify[bot]`) queues again each
  pull request its draft's body names under `pull_requests:` as `- number: <n>`, by commenting
  `@mergifyio queue`, which `.mergify.yml` lets `github-actions[bot]` send. It does so only when the
  pull request is open, not labelled `hold`, Mergify's check says "Dequeued — checks failed" and
  completed after the run was created, and it was queued again fewer than `REQUEUES` (24, about one
  a quarter of an hour) times in the six hours before the run ended. While Mergify's check is
  queued or in progress, it reads it again every 15 seconds. It then waits `SETTLE` (90 seconds)
  after the dequeue before commenting, and again after each "already running" answer, up to three
  times. The new run leaves out a macOS job that already passed on the same tree (ADR 0938).
- The batch's pull requests share `PATIENCE` (15 minutes) to wait for Mergify, within the
  workflow job's 25-minute limit.
- The draft is looked up with `gh api -X GET -f head=...`: `-f` on a GET puts the fields in the
  query encoded, and a branch name may hold `&`.
- GitHub's UTC times (`2026-12-01T22:07:34Z`) are compared as text, which sorts them in time order.

## Consequences
A change must keep the never-started test strict: only the three signals together count, so a real
failure is never retried. `SETTLE` must stay above the 83 seconds Mergify was measured to need; the
test `a_queue_comment_mergify_ignores_for_its_earlier_command_is_sent_again_once_it_settles` holds
it. `PATIENCE` must stay below the job's timeout. Renaming `ci-passed`, the merge queue branch
prefix, the `hold` label or Mergify's command restrictions means changing this command too.
`workflow_run` follows a workflow by its name, so renaming a followed workflow, or giving another one
a scheduled report, means changing the list in Runner retry;
`runner_retry_follows_ci_the_app_store_publish_and_every_reported_schedule_by_name` holds it.

## Where
- `tooling/xtask/src/runner_retry.rs`: `decide`, `retry`, `unfinished_run_will_run_again`, `requeue`, `requeue_one`, `mergify_answer`, `batch_pull_requests`, `PATIENCE`, `SETTLE`, `RUNNERS_FOR`, `REQUEUES`, `SUMMARY_JOB`
- `.github/workflows/runner-retry.yml`
- `.github/workflows/app-store-publish.yml`
- `.mergify.yml`: `commands_restrictions`
