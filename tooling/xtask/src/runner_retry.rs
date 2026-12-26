use std::time::{Duration, Instant};

use crate::util::{Result, output, repository, say, unix_now, unix_seconds};

pub(crate) type Gh<'a> = &'a dyn Fn(&[&str]) -> Result<String>;

pub(crate) struct Clock<'a> {
    pub(crate) unix_now: &'a dyn Fn() -> i64,
    pub(crate) wait_unless_past_deadline: &'a dyn Fn(Duration) -> bool,
}

const PATIENCE: Duration = Duration::from_secs(15 * 60);

const SETTLE: Duration = Duration::from_secs(90);

const TRIES: usize = 3;

const STILL_RUNNING: &str = "ignored because it is already running";

const LOOK_AGAIN: Duration = Duration::from_secs(15);

pub(crate) const NOT_ACQUIRED: &str = "was not acquired by Runner";

pub(crate) const SUMMARY_JOB: &str = "ci-passed";

pub(crate) const QUEUE_BRANCH: &str = "mergify/merge-queue/";

pub(crate) const MERGIFY: &str = "mergify[bot]";

pub(crate) const DEQUEUED_FOR_CHECKS: &str = "Dequeued — checks failed";

const RUNNERS_FOR: i64 = 6 * 60 * 60;

const REPORT_ENDS_WITHIN: i64 = 15 * 60;

const REQUEUES: usize = 24;

pub(crate) const QUEUE_COMMAND: &str = "@mergifyio queue";

pub(crate) const WORKFLOW_BOT: &str = "github-actions[bot]";

const RUN: &str = r#"[.event, .head_branch, .status, .conclusion, .run_attempt, .head_repository.full_name, .head_sha, .created_at, .updated_at, (.pull_requests[0].number // "")] | @tsv"#;

const JOBS: &str = r#".jobs[] | [.id, .name, (.conclusion // ""), (.runner_name // ""), (.steps | length)] | @tsv"#;

pub fn run(args: &[String]) -> Result {
    let [id, attempt] = args else {
        return Err("runner-retry takes a run's id and attempt.".into());
    };
    let number = |text: &str| !text.is_empty() && text.bytes().all(|byte| byte.is_ascii_digit());
    if !number(id) || !number(attempt) {
        return Err(format!(
            "runner-retry takes a run's id and attempt, not {id} {attempt}."
        ));
    }
    let gh = |args: &[&str]| output("gh", args);
    say(&with_clock(|clock| {
        retry(&repository(), id, attempt, &gh, clock)
    })?);
    Ok(())
}

pub(crate) fn with_clock<T>(work: impl FnOnce(&Clock) -> T) -> T {
    let deadline = Instant::now() + PATIENCE;
    work(&Clock {
        unix_now: &unix_now,
        wait_unless_past_deadline: &|length| {
            if Instant::now() + length > deadline {
                return false;
            }
            std::thread::sleep(length);
            true
        },
    })
}

#[derive(Debug, PartialEq)]
struct Run {
    event: String,
    branch: String,
    status: String,
    conclusion: String,
    attempt: String,
    repository: String,
    sha: String,
    created: String,
    ended: String,
    pull_request: String,
}

#[derive(Debug, PartialEq)]
pub(crate) struct Job {
    id: String,
    pub(crate) name: String,
    pub(crate) conclusion: String,
    runner: String,
    steps: usize,
}

#[derive(Debug, PartialEq)]
enum Decision {
    Leave(String),
    RunAgain,
    Requeue,
}

fn retry(repo: &str, id: &str, attempt: &str, gh: Gh, clock: &Clock) -> Result<String> {
    let answer = gh(&[
        "api",
        &format!("repos/{repo}/actions/runs/{id}"),
        "--jq",
        RUN,
    ])?;
    let run =
        parse_run(&answer).ok_or_else(|| format!("GitHub described run {id} as {answer:?}."))?;
    let jobs = attempt_jobs(repo, id, &run.attempt, gh)?;
    let annotated = |job: &Job| not_acquired(repo, job, gh);
    let named = format!("Run {id} ({} on {})", run.event, run.branch);
    let outside_attempt_began = || outside_attempt_began(repo, id, &run.attempt, gh);
    match decide(
        repo,
        attempt,
        &run,
        &jobs,
        &annotated,
        &outside_attempt_began,
    )? {
        Decision::Leave(reason) => Ok(format!("{named} stays as it is: {reason}")),
        Decision::RunAgain => {
            if run.event == "pull_request" {
                if run.pull_request.is_empty() {
                    return Ok(format!(
                        "{named} stays as it is: it has no open pull request."
                    ));
                }
                let head = gh(&[
                    "api",
                    &format!("repos/{repo}/pulls/{}", run.pull_request),
                    "--jq",
                    ".head.sha",
                ])?;
                if head.trim() != run.sha {
                    return Ok(format!(
                        "{named} stays as it is: its pull request has a newer commit."
                    ));
                }
            }
            gh(&["run", "rerun", id, "--failed", "--repo", repo])?;
            Ok(format!(
                "{named} failed only for want of a runner: its failed jobs run again."
            ))
        }
        Decision::Requeue => requeue(repo, &named, &run, gh, clock),
    }
}

pub(crate) fn attempt_jobs(repo: &str, id: &str, attempt: &str, gh: Gh) -> Result<Vec<Job>> {
    Ok(parse_jobs(&gh(&[
        "api",
        "--paginate",
        &format!("repos/{repo}/actions/runs/{id}/attempts/{attempt}/jobs?per_page=100"),
        "--jq",
        JOBS,
    ])?))
}

fn not_acquired(repo: &str, job: &Job, gh: Gh) -> Result<bool> {
    let messages = gh(&[
        "api",
        &format!("repos/{repo}/check-runs/{}/annotations", job.id),
        "--jq",
        ".[].message",
    ])?;
    Ok(messages.contains(NOT_ACQUIRED))
}

fn outside_attempt_began(repo: &str, id: &str, attempt: &str, gh: Gh) -> Result<String> {
    let mut number: u64 = attempt
        .parse()
        .map_err(|_| format!("GitHub numbered run {id}'s attempt {attempt:?}."))?;
    loop {
        let answer = gh(&[
            "api",
            &format!("repos/{repo}/actions/runs/{id}/attempts/{number}"),
            "--jq",
            r#"[.triggering_actor.login // "", .run_started_at // ""] | @tsv"#,
        ])?;
        let [actor, started] = answer
            .trim_end_matches('\n')
            .split('\t')
            .collect::<Vec<_>>()[..]
        else {
            return Err(format!("GitHub described attempt {number} as {answer:?}."));
        };
        if actor != WORKFLOW_BOT || number <= 1 {
            return Ok(started.to_string());
        }
        number -= 1;
    }
}

pub(crate) fn unfinished_run_will_run_again(
    repo: &str,
    id: &str,
    attempt: &str,
    now: i64,
    gh: Gh,
) -> Result<bool> {
    let mut finished = attempt_jobs(repo, id, attempt, gh)?;
    finished.retain(|job| !job.conclusion.is_empty());
    let annotated = |job: &Job| not_acquired(repo, job, gh);
    if failed_for_more_than_a_runner(&finished, &annotated)?.is_some() {
        return Ok(false);
    }
    let began = outside_attempt_began(repo, id, attempt, gh)?;
    Ok(unix_seconds(&began).is_some_and(|began| now + REPORT_ENDS_WITHIN - began < RUNNERS_FOR))
}

pub(crate) fn failed_for_more_than_a_runner(
    jobs: &[Job],
    annotated: &dyn Fn(&Job) -> Result<bool>,
) -> Result<Option<String>> {
    let failed: Vec<&Job> = jobs
        .iter()
        .filter(|job| job.name != SUMMARY_JOB)
        .filter(|job| !matches!(job.conclusion.as_str(), "success" | "skipped" | "neutral"))
        .collect();
    if failed.is_empty() {
        return Ok(Some("no job but the summary failed.".into()));
    }
    for job in failed {
        if job.conclusion != "cancelled" {
            return Ok(Some(format!("{} ended {}.", job.name, job.conclusion)));
        }
        if !job.runner.is_empty() || job.steps > 0 || !annotated(job)? {
            return Ok(Some(format!(
                "{} was cancelled after it started.",
                job.name
            )));
        }
    }
    Ok(None)
}

fn parse_run(tsv: &str) -> Option<Run> {
    match tsv.trim_end_matches('\n').split('\t').collect::<Vec<_>>()[..] {
        [
            event,
            branch,
            status,
            conclusion,
            attempt,
            repository,
            sha,
            created,
            ended,
            pull_request,
        ] => Some(Run {
            event: event.into(),
            branch: branch.into(),
            status: status.into(),
            conclusion: conclusion.into(),
            attempt: attempt.into(),
            repository: repository.into(),
            sha: sha.into(),
            created: created.into(),
            ended: ended.into(),
            pull_request: pull_request.into(),
        }),
        _ => None,
    }
}

fn parse_jobs(tsv: &str) -> Vec<Job> {
    tsv.lines()
        .filter_map(|line| match line.split('\t').collect::<Vec<_>>()[..] {
            [id, name, conclusion, runner, steps] => Some(Job {
                id: id.into(),
                name: name.into(),
                conclusion: conclusion.into(),
                runner: runner.into(),
                steps: steps.parse().ok()?,
            }),
            _ => None,
        })
        .collect()
}

fn decide(
    repo: &str,
    attempt: &str,
    run: &Run,
    jobs: &[Job],
    annotated: &dyn Fn(&Job) -> Result<bool>,
    outside_attempt_began: &dyn Fn() -> Result<String>,
) -> Result<Decision> {
    let leave = |reason: &str| Ok(Decision::Leave(reason.into()));
    if run.repository != repo {
        return leave(&format!(
            "it ran {}'s code, not this repository's.",
            run.repository
        ));
    }
    if run.status != "completed" || run.attempt != attempt {
        return leave(&format!(
            "it has run again since (attempt {}, {}).",
            run.attempt, run.status
        ));
    }
    if run.conclusion != "failure" {
        return leave(&format!("it ended {}, not failed.", run.conclusion));
    }
    if let Some(reason) = failed_for_more_than_a_runner(jobs, annotated)? {
        return leave(&reason);
    }
    if run.branch.starts_with(QUEUE_BRANCH) && run.event == "pull_request" {
        return Ok(Decision::Requeue);
    }
    let began = outside_attempt_began()?;
    let waited = unix_seconds(&run.ended)
        .zip(unix_seconds(&began))
        .map(|(ended, began)| ended - began);
    match waited {
        None => leave(&format!(
            "GitHub gave its times as {began:?} and {:?}.",
            run.ended
        )),
        Some(waited) if waited >= RUNNERS_FOR => leave(&format!(
            "it has waited {} hours for runners; run it again by hand.",
            waited / 3600
        )),
        Some(_) => Ok(Decision::RunAgain),
    }
}

fn batch_pull_requests(body: &str) -> Vec<u64> {
    let mut numbers = Vec::new();
    let mut inside = false;
    for line in body.lines() {
        let trimmed = line.trim();
        if trimmed == "pull_requests:" {
            inside = true;
        } else if inside {
            if let Some(number) = trimmed.strip_prefix("- number:") {
                numbers.extend(number.trim().parse::<u64>().ok());
            } else if !line.starts_with(' ') {
                inside = false;
            }
        }
    }
    numbers
}

fn requeue(repo: &str, named: &str, run: &Run, gh: Gh, clock: &Clock) -> Result<String> {
    let owner = repo.split('/').next().unwrap_or_default();
    let body = gh(&[
        "api",
        "-X",
        "GET",
        &format!("repos/{repo}/pulls"),
        "-f",
        "state=all",
        "-f",
        &format!("head={owner}:{}", run.branch),
        "--jq",
        &format!(r#".[0] | select(.user.login == "{MERGIFY}") | .body // """#),
    ])?;
    let numbers = batch_pull_requests(&body);
    if numbers.is_empty() {
        return Ok(format!(
            "{named} failed only for want of a runner, but no draft of Mergify's names its pull requests."
        ));
    }
    let mut said = vec![format!("{named} failed only for want of a runner.")];
    for number in numbers {
        said.push(requeue_one(repo, number, run, gh, clock)?);
    }
    Ok(said.join("\n"))
}

fn requeue_one(repo: &str, number: u64, run: &Run, gh: Gh, clock: &Clock) -> Result<String> {
    let since = run.created.as_str();
    let pull = gh(&[
        "api",
        &format!("repos/{repo}/pulls/{number}"),
        "--jq",
        r#"[.state, .head.sha, ([.labels[].name] | index("hold") != null)] | @tsv"#,
    ])?;
    let [state, sha, held] = pull.trim_end().split('\t').collect::<Vec<_>>()[..] else {
        return Err(format!("GitHub described #{number} as {pull:?}."));
    };
    if state != "open" {
        return Ok(format!("#{number} is {state}."));
    }
    if held == "true" {
        return Ok(format!("#{number} is held (`hold`)."));
    }
    let (title, completed) = loop {
        let [status, title, completed] = mergify_check(repo, number, sha, gh)?;
        if matches!(status.as_str(), "" | "completed") {
            break (title, completed);
        }
        if !(clock.wait_unless_past_deadline)(LOOK_AGAIN) {
            return Ok(format!(
                "#{number}: Mergify had not decided in time ({title:?}); queue it by hand if it is dequeued."
            ));
        }
    };
    if !title.starts_with(DEQUEUED_FOR_CHECKS) || completed.as_str() < since {
        return Ok(format!(
            "#{number} was not dequeued by this run (Mergify: {title:?} at {completed:?})."
        ));
    }
    let Some(ended) = unix_seconds(&run.ended) else {
        return Err(format!("GitHub gave run's end as {:?}.", run.ended));
    };
    let sent = queue_comments(repo, number, gh)?
        .lines()
        .filter(|sent| unix_seconds(sent).is_some_and(|sent| sent > ended - RUNNERS_FOR))
        .count();
    if sent >= REQUEUES {
        return Ok(format!(
            "#{number} was queued again for runners {sent} times in six hours; queue it by hand."
        ));
    }
    let Some(dequeued) = unix_seconds(&completed) else {
        return Err(format!("GitHub gave #{number}'s dequeue as {completed:?}."));
    };
    queue_again(repo, number, sha, dequeued, gh, clock)
}

pub(crate) fn mergify_check(repo: &str, number: u64, sha: &str, gh: Gh) -> Result<[String; 3]> {
    let check = gh(&[
        "api",
        &format!("repos/{repo}/commits/{sha}/check-runs?check_name=Mergify%20Merge%20Queue"),
        "--jq",
        r#".check_runs[0] | [.status // "", .output.title // "", .completed_at // ""] | @tsv"#,
    ])?;
    check
        .trim_end_matches('\n')
        .split('\t')
        .map(str::to_string)
        .collect::<Vec<_>>()
        .try_into()
        .map_err(|_| format!("GitHub described #{number}'s Mergify check as {check:?}."))
}

pub(crate) fn queue_comments(repo: &str, number: u64, gh: Gh) -> Result<String> {
    gh(&[
        "api",
        "--paginate",
        &format!("repos/{repo}/issues/{number}/comments?per_page=100"),
        "--jq",
        &format!(
            r#".[] | select(.user.login == "{WORKFLOW_BOT}" and (.body | startswith("{QUEUE_COMMAND}"))) | .created_at"#
        ),
    ])
}

pub(crate) fn queue_again(
    repo: &str,
    number: u64,
    sha: &str,
    dequeued: i64,
    gh: Gh,
    clock: &Clock,
) -> Result<String> {
    let mut ready = dequeued + SETTLE.as_secs() as i64;
    for _ in 0..TRIES {
        let left = ready - (clock.unix_now)();
        if left > 0 && !(clock.wait_unless_past_deadline)(Duration::from_secs(left as u64)) {
            return Ok(format!(
                "#{number}: no time was left to queue it again; queue it by hand."
            ));
        }
        let posted = gh(&[
            "api",
            &format!("repos/{repo}/issues/{number}/comments"),
            "-f",
            &format!("body={QUEUE_COMMAND}"),
            "--jq",
            ".created_at",
        ])?;
        match mergify_answer(repo, number, sha, posted.trim(), gh, clock)? {
            Answer::Queued => return Ok(format!("#{number} is queued again.")),
            Answer::StillRunningAt(at) => ready = at + SETTLE.as_secs() as i64,
            Answer::Silent => {
                return Ok(format!(
                    "#{number}: Mergify had not answered `{QUEUE_COMMAND}` in time; check that it is queued."
                ));
            }
        }
    }
    Ok(format!(
        "#{number}: Mergify ignored `{QUEUE_COMMAND}` {TRIES} times for an earlier command; queue it by hand."
    ))
}

#[derive(Debug, PartialEq)]
enum Answer {
    Queued,
    StillRunningAt(i64),
    Silent,
}

fn mergify_answer(
    repo: &str,
    number: u64,
    sha: &str,
    posted: &str,
    gh: Gh,
    clock: &Clock,
) -> Result<Answer> {
    loop {
        let begun = gh(&[
            "api",
            &format!("repos/{repo}/commits/{sha}/check-runs?check_name=Mergify%20Merge%20Queue"),
            "--jq",
            &format!(r#"[.check_runs[] | select(.started_at >= "{posted}")] | length"#),
        ])?;
        if begun.trim().parse::<usize>().is_ok_and(|begun| begun > 0) {
            return Ok(Answer::Queued);
        }
        let ignored = gh(&[
            "api",
            "--paginate",
            &format!("repos/{repo}/issues/{number}/comments?since={posted}&per_page=100"),
            "--jq",
            &format!(
                r#".[] | select(.user.login == "{MERGIFY}" and .created_at >= "{posted}" and (.body | contains("{STILL_RUNNING}"))) | .created_at"#
            ),
        ])?;
        if let Some(at) = ignored.lines().find_map(unix_seconds) {
            return Ok(Answer::StillRunningAt(at));
        }
        if !(clock.wait_unless_past_deadline)(LOOK_AGAIN) {
            return Ok(Answer::Silent);
        }
    }
}

#[cfg(test)]
mod tests {
    use std::cell::{Cell, RefCell};

    use super::*;

    const DEQUEUED_AT: &str = "2026-12-09T18:13:35Z";

    fn stamp(seconds: i64) -> String {
        let day = seconds - unix_seconds("2026-12-09T00:00:00Z").unwrap();
        format!(
            "2026-12-09T{:02}:{:02}:{:02}Z",
            day / 3600,
            day % 3600 / 60,
            day % 60
        )
    }

    fn retry_publish_submit(runner: &str, steps: usize) -> (String, Vec<String>) {
        let sent: RefCell<Vec<String>> = RefCell::new(Vec::new());
        let gh = |args: &[&str]| -> Result<String> {
            sent.borrow_mut().push(args.join(" "));
            let path = args.iter().find(|arg| arg.starts_with("repos/"));
            Ok(match path {
                Some(path) if path.ends_with("/actions/runs/49894388731") => {
                    "release\tv2026.12.1\tcompleted\tfailure\t1\towner/repo\t3fda907\t\
                     2026-12-16T20:14:32Z\t2026-12-16T20:29:43Z\t\n"
                        .into()
                }
                Some(path) if path.contains("/attempts/1/jobs") => {
                    format!("153763602979\tsubmit\tcancelled\t{runner}\t{steps}\n")
                }
                Some(path) if path.ends_with("/annotations") => format!(
                    "The job {NOT_ACQUIRED} of type hosted even after multiple attempts\n\
                     Due to capacity constraints, jobs targeting macOS arm64 runners may \
                     experience longer queue times.\n"
                ),
                Some(path) if path.ends_with("/attempts/1") => {
                    "owner\t2026-12-16T20:14:32Z\n".into()
                }
                _ => String::new(),
            })
        };
        let now = || unix_seconds("2026-12-16T20:30:00Z").unwrap();
        let wait = |_: Duration| false;
        let clock = Clock {
            unix_now: &now,
            wait_unless_past_deadline: &wait,
        };
        let said = retry("owner/repo", "49894388731", "1", &gh, &clock).unwrap();
        (said, sent.into_inner())
    }

    #[test]
    fn an_app_store_publish_github_found_no_runner_for_runs_again() {
        let (said, sent) = retry_publish_submit("", 0);
        assert_eq!(
            said,
            "Run 49894388731 (release on v2026.12.1) failed only for want of a runner: its failed \
             jobs run again."
        );
        assert!(sent.contains(&"run rerun 49894388731 --failed --repo owner/repo".to_string()));
    }

    #[test]
    fn runner_retry_follows_ci_the_app_store_publish_and_every_reported_schedule_by_name() {
        let workflows = crate::util::root().join(".github/workflows");
        let read = |path: &std::path::Path| std::fs::read_to_string(path).unwrap();
        let retry = read(&workflows.join("runner-retry.yml"));
        let followed: Vec<&str> = retry
            .lines()
            .find_map(|line| line.trim().strip_prefix("workflows: ["))
            .and_then(|list| list.strip_suffix(']'))
            .expect("Runner retry lists the workflows it follows")
            .split(", ")
            .collect();
        let mut reported = 0;
        for entry in std::fs::read_dir(&workflows).unwrap() {
            let path = entry.unwrap().path();
            let workflow = read(&path);
            let reports = workflow.contains("uses: ./.github/actions/scheduled-report");
            reported += usize::from(reports);
            if reports || path.ends_with("app-store-publish.yml") {
                let name = workflow
                    .lines()
                    .find_map(|line| line.strip_prefix("name: "))
                    .expect("a workflow has a name");
                assert!(
                    followed.contains(&name),
                    "runner-retry.yml must list {name:?} under `workflows`: {followed:?}"
                );
            }
        }
        assert!(reported > 1);
    }

    #[test]
    fn a_scheduled_report_ends_before_its_run_is_given_up() {
        let workflows = crate::util::root().join(".github/workflows");
        for entry in std::fs::read_dir(workflows).unwrap() {
            let workflow = std::fs::read_to_string(entry.unwrap().path()).unwrap();
            let Some((until_the_report, _)) =
                workflow.split_once("uses: ./.github/actions/scheduled-report")
            else {
                continue;
            };
            let minutes: i64 = until_the_report
                .lines()
                .rev()
                .find_map(|line| line.trim().strip_prefix("timeout-minutes: "))
                .and_then(|minutes| minutes.parse().ok())
                .expect("a report job has a time limit");
            assert!(minutes * 60 <= REPORT_ENDS_WITHIN);
        }
    }

    #[test]
    fn an_app_store_publish_cancelled_after_it_started_is_left_as_it_is() {
        for (runner, steps) in [("GitHub Actions 1000123", 0), ("", 3)] {
            let (said, sent) = retry_publish_submit(runner, steps);
            assert_eq!(
                said,
                "Run 49894388731 (release on v2026.12.1) stays as it is: submit was cancelled \
                 after it started."
            );
            assert!(!sent.iter().any(|args| args.starts_with("run rerun")));
        }
    }

    #[test]
    fn a_queue_comment_mergify_ignores_for_its_earlier_command_is_sent_again_once_it_settles() {
        let dequeued = unix_seconds(DEQUEUED_AT).unwrap();
        let now = Cell::new(dequeued + 14);
        let posted: RefCell<Vec<i64>> = RefCell::new(Vec::new());
        let gh = |args: &[&str]| -> Result<String> {
            let path = args.iter().find(|arg| arg.starts_with("repos/")).unwrap();
            let jq = args.last().unwrap();
            let posted_so_far = posted.borrow().clone();
            Ok(if path.ends_with("/pulls/975") {
                "open\tfed5d91\tfalse\n".into()
            } else if path.contains("/check-runs") && jq.contains("@tsv") {
                format!("completed\t{DEQUEUED_FOR_CHECKS}\t{DEQUEUED_AT}\n")
            } else if path.contains("/check-runs") {
                (if posted_so_far.len() >= 2 { "1" } else { "0" }).into()
            } else if args.contains(&"-f") {
                posted.borrow_mut().push(now.get());
                format!("{}\n", stamp(now.get()))
            } else if path.contains("comments?since=") && posted_so_far.len() == 1 {
                format!("{}\n", stamp(posted_so_far[0] + 11))
            } else {
                String::new()
            })
        };
        let clock_now = || now.get();
        let wait = |length: Duration| {
            now.set(now.get() + length.as_secs() as i64);
            true
        };
        let clock = Clock {
            unix_now: &clock_now,
            wait_unless_past_deadline: &wait,
        };
        let run = Run {
            event: "pull_request".into(),
            branch: "mergify/merge-queue/12cd2e4e55".into(),
            status: "completed".into(),
            conclusion: "failure".into(),
            attempt: "1".into(),
            repository: "owner/repo".into(),
            sha: "abc".into(),
            created: "2026-12-09T17:37:40Z".into(),
            ended: "2026-12-09T18:13:20Z".into(),
            pull_request: "982".into(),
        };
        let said = requeue_one("owner/repo", 975, &run, &gh, &clock).unwrap();
        let accepted_on_669_after = 83;
        let posted = posted.borrow();
        assert_eq!(said, "#975 is queued again.");
        assert_eq!(posted.len(), 2);
        assert!(posted[0] >= dequeued + accepted_on_669_after);
        assert!(posted[1] >= posted[0] + 11 + accepted_on_669_after);
    }
}
