use crate::ci_times::{failed_tests, job_and_platform};
use crate::runner_retry::{Gh, NOT_ACQUIRED, unfinished_run_will_run_again};
use crate::util::{Result, output, repository, say, unix_now};

const TESTS_NAMED: usize = 20;

const RUN: &str = r"[.workflow_id, .run_attempt, .html_url] | @tsv";

const JOBS: &str = r#".jobs[] | [.id, .name, .status, (.conclusion // ""), ([.steps[]? | select(.conclusion == "failure") | .name] | join("; "))] | @tsv"#;

const EARLIER_RUNS: &str = r".workflow_runs[] | [.id, .conclusion] | @tsv";

const OPEN_ISSUES: &str = r".[] | select(.pull_request | not) | [.number, .title] | @tsv";

pub fn run(args: &[String]) -> Result {
    let (name, id, greens) = match args {
        [name, id] => (name, id, 1),
        [name, id, flag, greens] if flag == "--greens" => (
            name,
            id,
            greens
                .parse()
                .ok()
                .filter(|greens| *greens > 0)
                .ok_or_else(|| format!("--greens needs a number of runs, not {greens}."))?,
        ),
        _ => return Err("scheduled-report takes <name> <run-id> [--greens <n>].".into()),
    };
    if name.is_empty() || id.is_empty() || !id.bytes().all(|byte| byte.is_ascii_digit()) {
        return Err(format!(
            "scheduled-report takes what ran and its run's id, not {name:?} {id:?}."
        ));
    }
    let gh = |args: &[&str]| output("gh", args);
    say(&report(&repository(), name, id, greens, unix_now(), &gh)?);
    Ok(())
}

#[derive(Debug, PartialEq)]
struct Job {
    id: String,
    name: String,
    conclusion: String,
    failed_steps: String,
}

#[derive(Debug, PartialEq)]
enum Why {
    Tests(Vec<String>),
    Steps(String),
    NoRunner,
    Ended(String),
}

fn unsuccessful_jobs(tsv: &str) -> Vec<Job> {
    tsv.lines()
        .filter_map(|line| {
            let mut fields = line.split('\t');
            let (id, name, status, conclusion) = (
                fields.next()?,
                fields.next()?,
                fields.next()?,
                fields.next()?,
            );
            let finished_badly =
                status == "completed" && !matches!(conclusion, "success" | "skipped" | "neutral");
            finished_badly.then(|| Job {
                id: id.into(),
                name: name.into(),
                conclusion: conclusion.into(),
                failed_steps: fields.next().unwrap_or_default().into(),
            })
        })
        .collect()
}

fn why(repo: &str, job: &Job, gh: Gh) -> Why {
    let log = gh(&["api", &format!("repos/{repo}/actions/jobs/{}/logs", job.id)]);
    let tests = log.as_deref().map(failed_tests).unwrap_or_default();
    if !tests.is_empty() {
        return Why::Tests(tests);
    }
    if !job.failed_steps.is_empty() {
        return Why::Steps(job.failed_steps.clone());
    }
    let annotations = gh(&[
        "api",
        &format!("repos/{repo}/check-runs/{}/annotations", job.id),
        "--jq",
        ".[].message",
    ]);
    if annotations.is_ok_and(|messages| messages.contains(NOT_ACQUIRED)) {
        Why::NoRunner
    } else {
        Why::Ended(job.conclusion.clone())
    }
}

fn line(job: &Job, why: &Why) -> String {
    let what = match why {
        Why::Tests(tests) => {
            let mut named: Vec<String> = tests
                .iter()
                .take(TESTS_NAMED)
                .map(|test| format!("`{test}`"))
                .collect();
            if tests.len() > TESTS_NAMED {
                named.push(format!("and {} more", tests.len() - TESTS_NAMED));
            }
            named.join(", ")
        }
        Why::Steps(steps) => format!("failed in {steps}, naming no test"),
        Why::NoRunner => "GitHub found no runner for it, so it tested nothing".into(),
        Why::Ended(conclusion) => format!("ended {conclusion} before any step failed"),
    };
    format!("- {}: {what}", job_and_platform(&job.name))
}

fn closing_rule(greens: usize) -> String {
    if greens == 1 {
        "The next run that passes closes this issue.".into()
    } else {
        format!(
            "{greens} scheduled runs passing in a row close this issue: it failed on some nights \
             and passed on others."
        )
    }
}

fn green_streak(earlier: &str, id: &str, greens: usize) -> usize {
    1 + earlier
        .lines()
        .filter_map(|line| line.split_once('\t'))
        .filter(|(run, _)| *run != id)
        .take(greens.saturating_sub(1))
        .take_while(|(_, conclusion)| *conclusion == "success")
        .count()
}

fn comment(repo: &str, issue: &str, body: &str, gh: Gh) -> Result {
    gh(&[
        "api",
        "-X",
        "POST",
        &format!("repos/{repo}/issues/{issue}/comments"),
        "-f",
        &format!("body={body}"),
        "--silent",
    ])
    .map(drop)
}

struct Check<'a> {
    repo: &'a str,
    name: &'a str,
    greens: usize,
    url: &'a str,
    issue: Option<&'a str>,
}

fn report_failure(check: &Check, failed: &[Job], gh: Gh) -> Result<String> {
    let Check {
        repo,
        name,
        greens,
        url,
        issue,
    } = *check;
    let lines: Vec<String> = failed
        .iter()
        .map(|job| line(job, &why(repo, job, gh)))
        .collect();
    let lines = lines.join("\n");
    if let Some(issue) = issue {
        comment(repo, issue, &format!("Failed again: {url}\n\n{lines}"), gh)?;
        return Ok(format!("{name} failed again; #{issue} names what failed."));
    }
    let title = title(name);
    let body = format!(
        "{name} failed: {url}\n\n{lines}\n\n{} Fix the cause (AGENTS.md), never only the run.",
        closing_rule(greens)
    );
    gh(&[
        "api",
        "-X",
        "POST",
        &format!("repos/{repo}/issues"),
        "-f",
        &format!("title={title}"),
        "-f",
        &format!("body={body}"),
        "--silent",
    ])?;
    Ok(format!("{name} failed; opened “{title}”."))
}

fn report_pass(check: &Check, workflow: &str, id: &str, gh: Gh) -> Result<String> {
    let Check {
        repo,
        name,
        greens,
        url,
        issue,
    } = *check;
    let Some(issue) = issue else {
        return Ok(format!("{name} passed, and no issue is open for it."));
    };
    let streak = if greens == 1 {
        1
    } else {
        green_streak(
            &gh(&[
                "api",
                &format!(
                    "repos/{repo}/actions/workflows/{workflow}/runs?event=schedule&status=completed&per_page={greens}"
                ),
                "--jq",
                EARLIER_RUNS,
            ])?,
            id,
            greens,
        )
    };
    if streak < greens {
        let body = format!("Passed, {streak} of {greens} in a row: {url}");
        comment(repo, issue, &body, gh)?;
        return Ok(format!(
            "{name} passed {streak} of the {greens} runs in a row that close #{issue}."
        ));
    }
    let passed = if greens == 1 {
        format!("Passed: {url}")
    } else {
        format!("Passed {greens} scheduled runs in a row: {url}")
    };
    comment(repo, issue, &passed, gh)?;
    gh(&[
        "api",
        "-X",
        "PATCH",
        &format!("repos/{repo}/issues/{issue}"),
        "-f",
        "state=closed",
        "--silent",
    ])?;
    Ok(format!("{name} passed; closed #{issue}."))
}

fn title(name: &str) -> String {
    format!("Scheduled run failing: {name}")
}

fn report(repo: &str, name: &str, id: &str, greens: usize, now: i64, gh: Gh) -> Result<String> {
    let described = gh(&[
        "api",
        &format!("repos/{repo}/actions/runs/{id}"),
        "--jq",
        RUN,
    ])?;
    let mut fields = described.trim_end().split('\t');
    let (Some(workflow), Some(attempt), Some(url)) = (fields.next(), fields.next(), fields.next())
    else {
        return Err(format!("GitHub described run {id} as {described:?}."));
    };
    let failed = unsuccessful_jobs(&gh(&[
        "api",
        "--paginate",
        &format!("repos/{repo}/actions/runs/{id}/attempts/{attempt}/jobs?per_page=100"),
        "--jq",
        JOBS,
    ])?);
    if !failed.is_empty()
        && unfinished_run_will_run_again(repo, id, attempt, now, gh).unwrap_or(false)
    {
        return Ok(format!(
            "{name} waits for a runner: Runner retry runs its failed jobs again, and that attempt reports."
        ));
    }
    let title = title(name);
    let open = gh(&[
        "api",
        "--paginate",
        &format!("repos/{repo}/issues?state=open&per_page=100"),
        "--jq",
        OPEN_ISSUES,
    ])?;
    let issue = open
        .lines()
        .filter_map(|line| line.split_once('\t'))
        .find(|(_, open_title)| *open_title == title)
        .map(|(number, _)| number);
    let check = Check {
        repo,
        name,
        greens,
        url,
        issue,
    };
    if failed.is_empty() {
        report_pass(&check, workflow, id, gh)
    } else {
        report_failure(&check, &failed, gh)
    }
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;

    use super::*;
    use crate::util::unix_seconds;

    const WINDOWS_LOG: &str = "\
2026-12-06T11:02:13Z         FAIL [   2.569s] [1/3] (1300/1742) kchess-gpui::bin/KChess e2e::live_game::the_chat_counts_what_came_while_it_was_closed
2026-12-06T11:06:13Z         FAIL [   2.106s] [2/3] (1298/1742) kchess-gpui::bin/KChess e2e::live_game::the_chat_counts_what_came_while_it_was_closed
";

    const BEGAN: &str = "2026-12-22T09:28:54Z";

    const NO_MAC_ON_2026_12_22: &str = "\
10\tstress (ubuntu-latest)\tcompleted\tsuccess\t
11\tstress (windows-latest)\tcompleted\tsuccess\t
12\tstress (macos-latest)\tcompleted\tcancelled\t
13\treport\tin_progress\t\t
";

    fn as_runner_retry_reads(jobs: &str) -> String {
        jobs.lines()
            .map(|job| {
                let fields: Vec<&str> = job.split('\t').collect();
                let (runner, steps) = if fields[3] == "cancelled" {
                    ("", 0)
                } else {
                    ("GitHub Actions 1", 9)
                };
                format!(
                    "{}\t{}\t{}\t{runner}\t{steps}\n",
                    fields[0], fields[1], fields[3]
                )
            })
            .collect()
    }

    struct GitHub {
        jobs: &'static str,
        open_issues: &'static str,
        earlier_runs: &'static str,
        waited: i64,
        written: RefCell<Vec<String>>,
    }

    impl GitHub {
        fn answer(&self, args: &[&str]) -> Result<String> {
            let path = args.iter().find(|arg| arg.starts_with("repos/")).unwrap();
            if args.contains(&"-X") {
                let fields: Vec<&str> = args
                    .iter()
                    .filter(|arg| arg.contains('='))
                    .copied()
                    .collect();
                self.written
                    .borrow_mut()
                    .push(format!("{} {path} {}", args[2], fields.join(" ")));
                return Ok(String::new());
            }
            if path.ends_with("/actions/runs/7") {
                Ok("42\t1\thttps://github.test/runs/7\n".into())
            } else if path.contains("/attempts/1/jobs") {
                Ok(if args.last().unwrap().contains("runner_name") {
                    as_runner_retry_reads(self.jobs)
                } else {
                    self.jobs.into()
                })
            } else if path.ends_with("/attempts/1") {
                Ok(format!("owner\t{BEGAN}\n"))
            } else if path.contains("/issues?state=open") {
                Ok(self.open_issues.into())
            } else if path.contains("/actions/workflows/42/runs") {
                assert!(path.contains("event=schedule"), "{path}");
                Ok(self.earlier_runs.into())
            } else if path.ends_with("/actions/jobs/11/logs") {
                Ok(WINDOWS_LOG.into())
            } else if path.ends_with("/logs") {
                Err("gh: Not Found (HTTP 404)".into())
            } else if path.ends_with("/check-runs/12/annotations") {
                Ok("The job was not acquired by Runner of type hosted even after multiple attempts\n".into())
            } else {
                Ok(String::new())
            }
        }

        fn reported(&self, greens: usize) -> (String, Vec<String>) {
            let now = unix_seconds(BEGAN).unwrap() + self.waited;
            let gh = |args: &[&str]| self.answer(args);
            let said = report("owner/repo", "Stress", "7", greens, now, &gh).unwrap();
            (said, self.written.borrow().clone())
        }
    }

    const STRESS_JOBS_OF_2026_12_15: &str = "\
10\tstress (ubuntu-latest)\tcompleted\tsuccess\t
11\tstress (windows-latest)\tcompleted\tfailure\tOversubscribed tests
12\tstress (macos-latest)\tcompleted\tcancelled\t
13\treport\tin_progress\t\t
";

    const ALL_GREEN: &str = "\
10\tstress (ubuntu-latest)\tcompleted\tsuccess\t
11\tstress (windows-latest)\tcompleted\tsuccess\t
12\tstress (macos-latest)\tcompleted\tsuccess\t
13\treport\tin_progress\t\t
";

    #[test]
    fn a_failed_run_opens_an_issue_naming_each_platforms_tests() {
        let github = GitHub {
            jobs: STRESS_JOBS_OF_2026_12_15,
            open_issues: "3\tScheduled run failing: Fuzz\n",
            earlier_runs: "",
            waited: 0,
            written: RefCell::default(),
        };
        let (_, written) = github.reported(5);
        let [opened] = written.as_slice() else {
            panic!("{written:?}");
        };
        assert!(
            opened.starts_with(
                "POST repos/owner/repo/issues title=Scheduled run failing: Stress body="
            )
        );
        assert!(
            opened.contains(
                "- stress (windows-latest): `kchess-gpui::bin/KChess e2e::live_game::the_chat_counts_what_came_while_it_was_closed`\n"
            ),
            "{opened}"
        );
        assert!(
            opened.contains("- stress (macos-latest): GitHub found no runner for it"),
            "{opened}"
        );
        assert!(!opened.contains("ubuntu"), "{opened}");
        assert!(opened.contains("5 scheduled runs passing in a row close this issue"));
    }

    #[test]
    fn a_run_that_only_lacked_a_runner_writes_nothing_while_it_will_run_again() {
        for open_issues in ["", "980\tScheduled run failing: Stress\n"] {
            let github = GitHub {
                jobs: NO_MAC_ON_2026_12_22,
                open_issues,
                earlier_runs: "",
                waited: 28 * 60,
                written: RefCell::default(),
            };
            let (said, written) = github.reported(5);
            assert!(written.is_empty(), "{written:?}");
            assert!(said.starts_with("Stress waits for a runner"), "{said}");
        }
    }

    #[test]
    fn a_run_no_runner_came_for_in_six_hours_is_a_failure() {
        let github = GitHub {
            jobs: NO_MAC_ON_2026_12_22,
            open_issues: "980\tScheduled run failing: Stress\n",
            earlier_runs: "",
            waited: 6 * 60 * 60 - 10 * 60,
            written: RefCell::default(),
        };
        let (_, written) = github.reported(1);
        assert_eq!(
            written,
            [
                "POST repos/owner/repo/issues/980/comments body=Failed again: https://github.test/runs/7\n\n- stress (macos-latest): GitHub found no runner for it, so it tested nothing"
            ]
        );
    }

    #[test]
    fn a_failure_that_names_no_test_names_its_step() {
        let github = GitHub {
            jobs: "14\tfuzz (pgn)\tcompleted\tfailure\tBuild the target; Fuzz\n",
            open_issues: "",
            earlier_runs: "",
            waited: 0,
            written: RefCell::default(),
        };
        let (_, written) = github.reported(1);
        assert!(
            written[0].contains("- fuzz (pgn): failed in Build the target; Fuzz, naming no test\n"),
            "{written:?}"
        );
        assert!(written[0].contains("The next run that passes closes this issue."));
    }

    #[test]
    fn a_pass_after_too_few_green_runs_keeps_the_issue_open() {
        let github = GitHub {
            jobs: ALL_GREEN,
            open_issues: "980\tScheduled run failing: Stress\n",
            earlier_runs: "6\tsuccess\n5\tsuccess\n4\tsuccess\n3\tfailure\n",
            waited: 0,
            written: RefCell::default(),
        };
        let (said, written) = github.reported(5);
        assert_eq!(
            written,
            [
                "POST repos/owner/repo/issues/980/comments body=Passed, 4 of 5 in a row: https://github.test/runs/7"
            ]
        );
        assert_eq!(
            said,
            "Stress passed 4 of the 5 runs in a row that close #980."
        );
    }

    #[test]
    fn enough_green_runs_in_a_row_close_the_issue() {
        let github = GitHub {
            jobs: ALL_GREEN,
            open_issues: "980\tScheduled run failing: Stress\n",
            earlier_runs: "7\tsuccess\n6\tsuccess\n5\tsuccess\n4\tsuccess\n3\tsuccess\n2\tfailure\n",
            waited: 0,
            written: RefCell::default(),
        };
        let (_, written) = github.reported(5);
        assert_eq!(
            written,
            [
                "POST repos/owner/repo/issues/980/comments body=Passed 5 scheduled runs in a row: https://github.test/runs/7",
                "PATCH repos/owner/repo/issues/980 state=closed",
            ]
        );
    }

    #[test]
    fn one_green_run_closes_the_issue_of_a_check_that_asks_for_one() {
        let github = GitHub {
            jobs: ALL_GREEN,
            open_issues: "3\tScheduled run failing: Stress\n",
            earlier_runs: "6\tfailure\n",
            waited: 0,
            written: RefCell::default(),
        };
        let (_, written) = github.reported(1);
        assert_eq!(
            written,
            [
                "POST repos/owner/repo/issues/3/comments body=Passed: https://github.test/runs/7",
                "PATCH repos/owner/repo/issues/3 state=closed",
            ]
        );
    }

    #[test]
    fn a_pass_with_no_issue_open_writes_nothing() {
        let github = GitHub {
            jobs: ALL_GREEN,
            open_issues: "3\tScheduled run failing: Fuzz\n",
            earlier_runs: "",
            waited: 0,
            written: RefCell::default(),
        };
        let (said, written) = github.reported(5);
        assert!(written.is_empty(), "{written:?}");
        assert_eq!(said, "Stress passed, and no issue is open for it.");
    }

    #[test]
    fn stress_never_passed_as_many_nights_in_a_row_as_close_its_issue_before_failing_again() {
        let nights_2026_11_07_to_12_15 = "FFFSFFSFFSSFFSSFSFFSFSSSFFFFFSSFFSSSSF";
        let longest_pass_before_a_failure = nights_2026_11_07_to_12_15
            .split('F')
            .map(str::len)
            .max()
            .unwrap();
        assert_eq!(nights_2026_11_07_to_12_15.len(), 38);
        assert_eq!(nights_2026_11_07_to_12_15.matches('F').count(), 21);
        let stress =
            std::fs::read_to_string(crate::util::root().join(".github/workflows/stress.yml"))
                .unwrap();
        let greens: usize = stress
            .split_once("greens: '")
            .and_then(|(_, rest)| rest.split_once('\''))
            .and_then(|(greens, _)| greens.parse().ok())
            .expect("the Stress workflow's report names its greens");
        assert_eq!(greens, longest_pass_before_a_failure + 1);
    }
}
