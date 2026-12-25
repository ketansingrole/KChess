use std::collections::BTreeMap;
use std::time::{SystemTime, UNIX_EPOCH};

use crate::util::{Result, output, repository, say};

type Gh<'a> = &'a (dyn Fn(&[&str]) -> Result<String> + Sync);

const READS_AT_ONCE: usize = 8;

fn answers(gh: Gh, requests: &[Vec<String>]) -> Vec<Result<String>> {
    let next = std::sync::atomic::AtomicUsize::new(0);
    let answers: Vec<std::sync::Mutex<Option<Result<String>>>> = requests
        .iter()
        .map(|_| std::sync::Mutex::new(None))
        .collect();
    std::thread::scope(|scope| {
        for _ in 0..READS_AT_ONCE.min(requests.len()) {
            scope.spawn(|| {
                loop {
                    let i = next.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                    let Some(request) = requests.get(i) else {
                        break;
                    };
                    let args: Vec<&str> = request.iter().map(String::as_str).collect();
                    *answers[i].lock().unwrap_or_else(|e| e.into_inner()) = Some(gh(&args));
                }
            });
        }
    });
    answers
        .into_iter()
        .map(|answer| {
            answer
                .into_inner()
                .unwrap_or_else(|e| e.into_inner())
                .unwrap_or_else(|| Err("No answer was read.".into()))
        })
        .collect()
}

const RUNS: &str = r#".workflow_runs[] | select(.status == "completed") | [.id, .event, .head_branch, .head_sha, .conclusion, (.created_at | fromdate), .run_attempt] | @tsv"#;

const JOBS: &str = r#".jobs[] | select(.started_at and .completed_at) | [.id, .run_attempt, .name, .conclusion, (.started_at | fromdate), (.completed_at | fromdate), (.runner_name // "")] | @tsv"#;

const ATTEMPT: &str = r#"[.conclusion // "", .triggering_actor.login // ""] | @tsv"#;

const ESCAPES_KEPT: &str = "--allow-escape-sequences";

const HELD: &str = "action_required";

const AUTOMATION: &str = "github-actions[bot]";

pub fn run(args: &[String]) -> Result {
    let days = days(args)?;
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_err(|cause| cause.to_string())?
        .as_secs();
    let ask = |args: &[&str]| output("gh", args);
    let pause = |attempt| std::thread::sleep(pause_before(attempt));
    print!(
        "{}",
        report_for(days, now, &|args| read_again_on_server_error(
            &|args| without_a_flag_gh_lacks(&ask, args),
            &pause,
            args
        ))?
    );
    Ok(())
}

fn without_a_flag_gh_lacks(gh: Gh, args: &[&str]) -> Result<String> {
    match gh(args) {
        Err(error) if args.contains(&ESCAPES_KEPT) && error.contains("unknown flag") => {
            let known: Vec<&str> = args
                .iter()
                .copied()
                .filter(|arg| *arg != ESCAPES_KEPT)
                .collect();
            gh(&known)
        }
        answer => answer,
    }
}

const ATTEMPTS_PER_READ: u32 = 3;

fn read_again_on_server_error(gh: Gh, pause: &dyn Fn(u32), args: &[&str]) -> Result<String> {
    let mut answer = gh(args);
    for attempt in 1..ATTEMPTS_PER_READ {
        match &answer {
            Err(error) if server_error(error) => {
                say(&format!(
                    "GitHub answered a server error; asking again: {error}"
                ));
                pause(attempt);
                answer = gh(args);
            }
            _ => break,
        }
    }
    answer
}

fn pause_before(attempt: u32) -> std::time::Duration {
    std::time::Duration::from_secs(10 * u64::from(attempt))
}

fn server_error(error: &str) -> bool {
    error
        .split("(HTTP ")
        .skip(1)
        .any(|rest| rest.len() >= 4 && rest.starts_with('5') && rest.as_bytes()[3] == b')')
}

fn days(args: &[String]) -> Result<u64> {
    match args {
        [] => Ok(7),
        [flag, n] if flag == "--days" => n
            .parse()
            .ok()
            .filter(|days| *days > 0)
            .ok_or_else(|| format!("--days needs a number of days, not {n}.")),
        _ => Err("ci-times takes only --days <n>.".into()),
    }
}

fn report_for(days: u64, now: u64, gh: Gh) -> Result<String> {
    let since = date(now.saturating_sub(days * 86_400));
    let repo = repository();
    say(&format!("Reading CI's runs since {since}…"));
    let runs = parse_runs(&gh(&[
        "api",
        "--paginate",
        &format!("repos/{repo}/actions/workflows/ci.yml/runs?per_page=100&created=>={since}"),
        "--jq",
        RUNS,
    ])?);
    let (runs, jobs, unread_runs) = read_jobs(&repo, runs, gh)?;
    let failed_jobs: Vec<&Job> = jobs
        .iter()
        .filter(|job| job.conclusion == "failure" && job.name != "ci-passed")
        .collect();
    let requests: Vec<Vec<String>> = failed_jobs
        .iter()
        .map(|job| {
            vec![
                "api".into(),
                ESCAPES_KEPT.into(),
                format!("repos/{repo}/actions/jobs/{}/logs", job.id),
            ]
        })
        .collect();
    let mut unread_logs = Vec::new();
    let failed: Vec<(Job, Vec<String>)> = failed_jobs
        .into_iter()
        .zip(answers(gh, &requests))
        .map(|(job, log)| {
            let tests = log.map(|log| failed_tests(&log)).unwrap_or_else(|_| {
                unread_logs.push(job_link(&repo, job));
                Vec::new()
            });
            (job.clone(), tests)
        })
        .collect();
    let (attempts, unread_attempts) = read_attempts(&repo, &runs, gh);
    let flaky_ids: Vec<u64> = flaky_failures(&runs, &jobs)
        .iter()
        .map(|job| job.id)
        .collect();
    let flaky: Vec<(Job, Vec<String>)> = failed
        .iter()
        .filter(|(job, _)| flaky_ids.contains(&job.id))
        .cloned()
        .collect();
    let mut out = report(days, &since, &repo, &runs, &jobs, &failed, &flaky);
    out += &attempts_table(
        &repo,
        &runs,
        &jobs,
        &attempts,
        !unread_attempts.is_empty(),
        &failed,
    );
    for (left_out, links) in [
        (
            "Left out, as GitHub answered their jobs with a server error",
            unread_runs
                .iter()
                .map(|id| format!("[run {id}](https://github.com/{repo}/actions/runs/{id})"))
                .collect(),
        ),
        (
            "Logs GitHub did not give, so their failed tests are not named",
            unread_logs,
        ),
        ("Attempts GitHub did not give", unread_attempts),
    ] {
        out += &unread_note(left_out, &links);
    }
    Ok(out)
}

fn read_jobs(repo: &str, runs: Vec<Run>, gh: Gh) -> Result<(Vec<Run>, Vec<Job>, Vec<u64>)> {
    let (mut read, mut jobs, mut unread) = (Vec::new(), Vec::new(), Vec::new());
    let mut last_error = None;
    let requests: Vec<Vec<String>> = runs
        .iter()
        .map(|run| {
            vec![
                "api".into(),
                "--paginate".into(),
                format!(
                    "repos/{repo}/actions/runs/{}/jobs?per_page=100&filter=all",
                    run.id
                ),
                "--jq".into(),
                JOBS.into(),
            ]
        })
        .collect();
    for (run, answer) in runs.into_iter().zip(answers(gh, &requests)) {
        match answer {
            Ok(tsv) => {
                jobs.extend(parse_jobs(run.id, &tsv));
                read.push(run);
            }
            Err(error) if server_error(&error) => {
                unread.push(run.id);
                last_error = Some(error);
            }
            Err(error) => return Err(error),
        }
    }
    match last_error {
        Some(error) if read.is_empty() => Err(error),
        _ => Ok((read, jobs, unread)),
    }
}

fn read_attempts(repo: &str, runs: &[Run], gh: Gh) -> (Vec<Attempt>, Vec<String>) {
    let asked: Vec<(u64, u32)> = runs
        .iter()
        .filter(|run| run.conclusion == "success" && run.attempts > 1)
        .flat_map(|run| (1..=run.attempts).map(|number| (run.id, number)))
        .collect();
    let requests: Vec<Vec<String>> = asked
        .iter()
        .map(|(run, number)| {
            vec![
                "api".into(),
                format!("repos/{repo}/actions/runs/{run}/attempts/{number}"),
                "--jq".into(),
                ATTEMPT.into(),
            ]
        })
        .collect();
    let (mut read, mut unread) = (Vec::new(), Vec::new());
    for ((run, number), answer) in asked.into_iter().zip(answers(gh, &requests)) {
        let answer = answer.unwrap_or_default();
        match answer.trim_end_matches('\n').split_once('\t') {
            Some((conclusion, actor)) => read.push(Attempt {
                run,
                number,
                conclusion: conclusion.into(),
                actor: actor.into(),
            }),
            None => unread.push(format!(
                "[run {run}, attempt {number}]\
                 (https://github.com/{repo}/actions/runs/{run}/attempts/{number})"
            )),
        }
    }
    (read, unread)
}

fn unread_note(left_out: &str, links: &[String]) -> String {
    if links.is_empty() {
        return String::new();
    }
    format!("\n{left_out}: {}.\n", links.join(", "))
}

fn job_link(repo: &str, job: &Job) -> String {
    format!(
        "[job {id}](https://github.com/{repo}/actions/runs/{}/job/{id})",
        job.run,
        id = job.id
    )
}

#[derive(Debug, Clone, PartialEq)]
struct Run {
    id: u64,
    event: String,
    branch: String,
    sha: String,
    conclusion: String,
    created: u64,
    attempts: u32,
}

#[derive(Debug, Clone, PartialEq)]
struct Attempt {
    run: u64,
    number: u32,
    conclusion: String,
    actor: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Cause {
    NoRunner,
    Held,
    JobFailed,
    NothingFailed,
}

#[derive(Default)]
struct Stopped {
    attempts: usize,
    pull_request_runs: Vec<u64>,
    main_runs: Vec<u64>,
    by_a_workflow: usize,
    by_a_person: usize,
}

impl Cause {
    fn said(self) -> &'static str {
        match self {
            Cause::NoRunner => "GitHub found no runner for a job",
            Cause::Held => "GitHub held the run until it was approved",
            Cause::JobFailed => "A job failed or was cancelled",
            Cause::NothingFailed => "Nothing failed",
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
struct Job {
    id: u64,
    run: u64,
    attempt: u32,
    name: String,
    conclusion: String,
    started: u64,
    completed: u64,
    runner: String,
}

impl Job {
    fn minutes(&self) -> f64 {
        self.completed.saturating_sub(self.started) as f64 / 60.0
    }

    fn finished(&self) -> bool {
        matches!(self.conclusion.as_str(), "success" | "failure")
    }
}

fn parse_runs(tsv: &str) -> Vec<Run> {
    tsv.lines()
        .filter_map(|line| match line.split('\t').collect::<Vec<_>>()[..] {
            [id, event, branch, sha, conclusion, created, attempts] => Some(Run {
                id: id.parse().ok()?,
                event: event.into(),
                branch: branch.into(),
                sha: sha.into(),
                conclusion: conclusion.into(),
                created: created.parse().ok()?,
                attempts: attempts.parse().ok()?,
            }),
            _ => None,
        })
        .collect()
}

fn parse_jobs(run: u64, tsv: &str) -> Vec<Job> {
    tsv.lines()
        .filter_map(|line| match line.split('\t').collect::<Vec<_>>()[..] {
            [id, attempt, name, conclusion, started, completed, runner] => Some(Job {
                id: id.parse().ok()?,
                run,
                attempt: attempt.parse().ok()?,
                name: name.into(),
                conclusion: conclusion.into(),
                started: started.parse().ok()?,
                completed: completed.parse().ok()?,
                runner: runner.into(),
            }),
            _ => None,
        })
        .collect()
}

pub(crate) fn job_and_platform(name: &str) -> String {
    let Some((job, rest)) = name.split_once(" (") else {
        return name.to_string();
    };
    let inner = rest.strip_suffix(')').unwrap_or(rest);
    if inner.chars().all(|c| c.is_ascii_digit()) {
        return job.to_string();
    }
    let platform = inner.split(", ").next().unwrap_or(inner);
    format!("{job} ({platform})")
}

fn flaky_failures(runs: &[Run], jobs: &[Job]) -> Vec<Job> {
    let sha: BTreeMap<u64, &str> = runs.iter().map(|run| (run.id, run.sha.as_str())).collect();
    let mut by_job: BTreeMap<(&str, &str), (bool, Vec<&Job>)> = BTreeMap::new();
    for job in jobs
        .iter()
        .filter(|job| job.finished() && job.name != "ci-passed")
    {
        let Some(commit) = sha.get(&job.run) else {
            continue;
        };
        let entry = by_job.entry((commit, job.name.as_str())).or_default();
        if job.conclusion == "success" {
            entry.0 = true;
        } else {
            entry.1.push(job);
        }
    }
    by_job
        .into_values()
        .filter(|(passed, _)| *passed)
        .flat_map(|(_, failed)| failed.into_iter().cloned())
        .collect()
}

#[derive(Debug, PartialEq)]
struct Recurring {
    name: String,
    times: usize,
    branches: usize,
    on_main: bool,
    last_run: u64,
}

fn recurring_failures(runs: &[Run], failed: &[(Job, Vec<String>)]) -> Vec<Recurring> {
    let by_id: BTreeMap<u64, &Run> = runs.iter().map(|run| (run.id, run)).collect();
    let mut tests: BTreeMap<&str, (usize, Vec<&str>, bool, u64)> = BTreeMap::new();
    for (job, names) in failed {
        let Some(run) = by_id.get(&job.run) else {
            continue;
        };
        let on_main = run.branch == "main" && run.event != "pull_request";
        for name in names {
            let entry = tests.entry(name).or_default();
            entry.0 += 1;
            if !entry.1.contains(&run.branch.as_str()) {
                entry.1.push(&run.branch);
            }
            entry.2 |= on_main;
            entry.3 = entry.3.max(job.run);
        }
    }
    let mut recurring: Vec<Recurring> = tests
        .into_iter()
        .filter(|(_, (_, branches, on_main, _))| *on_main || branches.len() > 1)
        .map(|(name, (times, branches, on_main, last_run))| Recurring {
            name: name.to_string(),
            times,
            branches: branches.len(),
            on_main,
            last_run,
        })
        .collect();
    recurring.sort_by(|a, b| b.times.cmp(&a.times).then(a.name.cmp(&b.name)));
    recurring
}

pub(crate) fn failed_tests(log: &str) -> Vec<String> {
    let mut nextest: Vec<String> = Vec::new();
    let mut libtest: Vec<String> = Vec::new();
    for line in log.lines().map(strip_escapes) {
        let (tests, name) = if let Some(at) = line.find("FAIL [").or_else(|| line.find("TIMEOUT ["))
        {
            let name = line[at..].split_once("] ").map(|(_, rest)| {
                let rest = rest.trim();
                let rest = rest
                    .strip_prefix('[')
                    .and_then(|stress_iteration| stress_iteration.split_once("] "))
                    .map_or(rest, |(_, counted)| counted.trim());
                match rest.strip_prefix('(') {
                    Some(numbered) => numbered.split_once(") ").map_or(rest, |(_, name)| name),
                    None => rest,
                }
                .trim()
                .to_string()
            });
            (&mut nextest, name)
        } else {
            let name = line
                .trim_end()
                .strip_suffix(" ... FAILED")
                .and_then(|head| head.split_once("test ").map(|(_, name)| name.to_string()));
            (&mut libtest, name)
        };
        if let Some(name) = name.filter(|name| !name.is_empty())
            && !tests.contains(&name)
        {
            tests.push(name);
        }
    }
    if nextest.is_empty() { libtest } else { nextest }
}

fn strip_escapes(line: &str) -> String {
    let mut plain = String::with_capacity(line.len());
    let mut chars = line.chars();
    while let Some(c) = chars.next() {
        if c == '\u{1b}' {
            for c in chars.by_ref() {
                if c.is_ascii_alphabetic() {
                    break;
                }
            }
        } else {
            plain.push(c);
        }
    }
    plain
}

fn percentile(sorted: &[f64], share: f64) -> f64 {
    if sorted.is_empty() {
        return 0.0;
    }
    let rank = (share * sorted.len() as f64).ceil() as usize;
    sorted[rank.clamp(1, sorted.len()) - 1]
}

fn row(label: &str, mut minutes: Vec<f64>, extra: &str) -> String {
    minutes.sort_by(f64::total_cmp);
    format!(
        "| {label} | {}{extra} | {:.1} min | {:.1} min | {:.1} min |\n",
        minutes.len(),
        percentile(&minutes, 0.5),
        percentile(&minutes, 0.9),
        minutes.last().copied().unwrap_or(0.0),
    )
}

fn report(
    days: u64,
    since: &str,
    repo: &str,
    runs: &[Run],
    jobs: &[Job],
    failed: &[(Job, Vec<String>)],
    flaky: &[(Job, Vec<String>)],
) -> String {
    let mut out = format!("## CI times: the last {days} days (since {since})\n\n");
    out += &run_times(runs, jobs);
    out += &job_times(jobs);
    out += &recurring_table(repo, runs, failed);
    out += &flaky_tables(repo, flaky);
    out
}

fn run_times(runs: &[Run], jobs: &[Job]) -> String {
    let mut out =
        "| Runs | Count | Median | 90% within | Slowest |\n|---|---|---|---|---|\n".to_string();
    for (event, label) in [
        ("pull_request", "Pull requests"),
        ("push", "Pushes to main"),
        ("schedule", "Nightly"),
    ] {
        let minutes: Vec<f64> = runs
            .iter()
            .filter(|run| run.event == event && run.conclusion != "cancelled")
            .filter_map(|run| {
                let first: Vec<&Job> = jobs
                    .iter()
                    .filter(|job| job.run == run.id && job.attempt == 1)
                    .collect();
                if first.iter().any(|job| job.conclusion == "cancelled") {
                    return None;
                }
                let end = first.iter().map(|job| job.completed).max()?;
                Some(end.saturating_sub(run.created) as f64 / 60.0)
            })
            .collect();
        if !minutes.is_empty() {
            out += &row(label, minutes, "");
        }
    }
    out
}

fn job_times(jobs: &[Job]) -> String {
    let mut by_name: BTreeMap<String, (Vec<f64>, usize)> = BTreeMap::new();
    for job in jobs.iter().filter(|job| job.finished()) {
        let entry = by_name.entry(job_and_platform(&job.name)).or_default();
        entry.0.push(job.minutes());
        entry.1 += usize::from(job.conclusion == "failure");
    }
    let mut names: Vec<(String, (Vec<f64>, usize))> = by_name.into_iter().collect();
    names.sort_by(|a, b| {
        let p90 = |minutes: &[f64]| {
            let mut sorted = minutes.to_vec();
            sorted.sort_by(f64::total_cmp);
            percentile(&sorted, 0.9)
        };
        p90(&b.1.0).total_cmp(&p90(&a.1.0))
    });
    let mut out = "\n### Jobs, slowest first\n\n| Job | Runs | Median | 90% within | Slowest |\n|---|---|---|---|---|\n".to_string();
    for (name, (minutes, failed)) in names {
        let extra = if failed > 0 {
            format!(" ({failed} failed)")
        } else {
            String::new()
        };
        out += &row(&name, minutes, &extra);
    }
    out
}

fn recurring_table(repo: &str, runs: &[Run], failed: &[(Job, Vec<String>)]) -> String {
    let mut out = "\n### Tests that failed in more than one place\n\n".to_string();
    let recurring = recurring_failures(runs, failed);
    if recurring.is_empty() {
        out += "None: no test failed on main or on more than one branch.\n";
        return out;
    }
    out += "Failed on main, which each change reached passing them, or on more than one \
            branch: most likely flaky.\n\n\
            | Test | Times | Branches | On main | Last failed in |\n|---|---|---|---|---|\n";
    for test in recurring {
        out += &format!(
            "| `{}` | {} | {} | {} | [run {run}](https://github.com/{repo}/actions/runs/{run}) |\n",
            test.name,
            test.times,
            test.branches,
            if test.on_main { "yes" } else { "no" },
            run = test.last_run,
        );
    }
    out
}

fn flaky_tables(repo: &str, flaky: &[(Job, Vec<String>)]) -> String {
    let mut out = "\n### Flaky tests\n\n".to_string();
    if flaky.is_empty() {
        out += "None: no job failed and then passed on the same commit.\n";
        return out;
    }
    let mut tests: BTreeMap<&str, (usize, u64)> = BTreeMap::new();
    let mut unnamed: BTreeMap<String, Vec<&Job>> = BTreeMap::new();
    for (job, names) in flaky {
        if names.is_empty() {
            unnamed
                .entry(job_and_platform(&job.name))
                .or_default()
                .push(job);
        }
        for name in names {
            let entry = tests.entry(name).or_insert((0, job.run));
            entry.0 += 1;
            entry.1 = entry.1.max(job.run);
        }
    }
    out += "Failed, then passed on the same commit.\n\n";
    if !tests.is_empty() {
        let mut tests: Vec<_> = tests.into_iter().collect();
        tests.sort_by(|a, b| b.1.0.cmp(&a.1.0).then(a.0.cmp(b.0)));
        out += "| Test | Times | Last failed in |\n|---|---|---|\n";
        for (name, (times, run)) in tests {
            out += &format!(
                "| `{name}` | {times} | [run {run}](https://github.com/{repo}/actions/runs/{run}) |\n"
            );
        }
    }
    if !unnamed.is_empty() {
        out += "\nJobs that failed, then passed, with no failed test read from their log:\n\n";
        for (name, jobs) in unnamed {
            let links: Vec<String> = jobs.iter().map(|job| job_link(repo, job)).collect();
            out += &format!("- {name} ×{}: {}\n", jobs.len(), links.join(", "));
        }
    }
    out
}

fn stopped<'a>(attempt: &Attempt, jobs: &'a [Job]) -> Vec<&'a Job> {
    jobs.iter()
        .filter(|job| job.run == attempt.run && job.attempt == attempt.number)
        .filter(|job| job.name != "ci-passed")
        .filter(|job| matches!(job.conclusion.as_str(), "failure" | "cancelled"))
        .collect()
}

fn cause(attempt: &Attempt, jobs: &[Job]) -> Cause {
    let stopped = stopped(attempt, jobs);
    if attempt.conclusion == HELD {
        Cause::Held
    } else if stopped.is_empty() {
        Cause::NothingFailed
    } else if stopped.iter().all(|job| job.runner.is_empty()) {
        Cause::NoRunner
    } else {
        Cause::JobFailed
    }
}

fn attempts_table(
    repo: &str,
    runs: &[Run],
    jobs: &[Job],
    attempts: &[Attempt],
    some_unread: bool,
    failed: &[(Job, Vec<String>)],
) -> String {
    let mut out = "\n### Green runs that took more than one attempt\n\n".to_string();
    let last = |run: u64| runs.iter().find(|r| r.id == run).map_or(0, |r| r.attempts);
    let earlier: Vec<&Attempt> = attempts
        .iter()
        .filter(|attempt| attempt.number < last(attempt.run))
        .collect();
    if earlier.is_empty() {
        out += if some_unread {
            "No earlier attempt could be read.\n"
        } else {
            "None: every green run passed at its first attempt.\n"
        };
        return out;
    }
    let mut rows: BTreeMap<Cause, Stopped> = BTreeMap::new();
    let mut failures = String::new();
    for attempt in earlier {
        let why = cause(attempt, jobs);
        let row = rows.entry(why).or_default();
        row.attempts += 1;
        let on_main = runs
            .iter()
            .any(|run| run.id == attempt.run && run.event != "pull_request");
        let seen = if on_main {
            &mut row.main_runs
        } else {
            &mut row.pull_request_runs
        };
        if !seen.contains(&attempt.run) {
            seen.push(attempt.run);
        }
        let next = attempts
            .iter()
            .find(|next| next.run == attempt.run && next.number == attempt.number + 1);
        match next {
            Some(next) if next.actor == AUTOMATION => row.by_a_workflow += 1,
            Some(_) => row.by_a_person += 1,
            None => {}
        }
        if why == Cause::JobFailed {
            for job in stopped(attempt, jobs) {
                let tests = failed
                    .iter()
                    .find(|(read, _)| read.id == job.id)
                    .map(|(_, tests)| tests.as_slice())
                    .unwrap_or_default();
                let named = if tests.is_empty() {
                    "no failed test read from its log".to_string()
                } else {
                    format!("`{}`", tests.join("`, `"))
                };
                failures += &format!(
                    "- {} ({}, attempt {}): {named}\n",
                    job.name,
                    job_link(repo, job),
                    attempt.number,
                );
            }
        }
    }
    out += "Each attempt before the one that passed, by what stopped it.\n\n\
            | Cause | Attempts | Pull request runs | Runs on main | Run again by a workflow | By a person |\n\
            |---|---|---|---|---|---|\n";
    for (why, row) in rows {
        out += &format!(
            "| {} | {} | {} | {} | {} | {} |\n",
            why.said(),
            row.attempts,
            row.pull_request_runs.len(),
            row.main_runs.len(),
            row.by_a_workflow,
            row.by_a_person,
        );
    }
    if !failures.is_empty() {
        out += "\nThe jobs that failed or were cancelled, then passed:\n\n";
        out += &failures;
    }
    out
}

fn date(seconds: u64) -> String {
    let (year, month, day) = crate::util::civil_date(seconds as i64);
    format!("{year:04}-{month:02}-{day:02}")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(id: u64, event: &str, attempts: u32) -> Run {
        Run {
            id,
            event: event.into(),
            branch: "branch".into(),
            sha: format!("sha{id}"),
            conclusion: "success".into(),
            created: 0,
            attempts,
        }
    }

    fn attempt(run: u64, number: u32, conclusion: &str, actor: &str) -> Attempt {
        Attempt {
            run,
            number,
            conclusion: conclusion.into(),
            actor: actor.into(),
        }
    }

    fn job(id: u64, run: u64, attempt: u32, name: &str, conclusion: &str, runner: &str) -> Job {
        Job {
            id,
            run,
            attempt,
            name: name.into(),
            conclusion: conclusion.into(),
            started: 0,
            completed: 60,
            runner: runner.into(),
        }
    }

    #[test]
    fn an_earlier_attempt_is_told_by_what_stopped_it() {
        let jobs = [
            job(1, 10, 1, "gpui (macos-latest)", "cancelled", ""),
            job(2, 10, 1, "ci-passed", "failure", "GitHub Actions 7"),
            job(
                3,
                11,
                1,
                "headless (windows-latest)",
                "failure",
                "GitHub Actions 8",
            ),
            job(4, 11, 1, "gpui (macos-latest)", "cancelled", ""),
            job(5, 12, 1, "check", "success", "GitHub Actions 9"),
        ];
        let stopped_by = |run, conclusion| cause(&attempt(run, 1, conclusion, "someone"), &jobs);
        assert_eq!(stopped_by(10, "failure"), Cause::NoRunner);
        assert_eq!(stopped_by(11, "failure"), Cause::JobFailed);
        assert_eq!(stopped_by(12, "success"), Cause::NothingFailed);
        assert_eq!(stopped_by(13, HELD), Cause::Held);
    }

    #[test]
    fn green_runs_with_earlier_attempts_are_counted_by_cause_and_their_failed_tests_named() {
        let runs = [
            run(10, "push", 3),
            run(11, "pull_request", 2),
            run(12, "pull_request", 2),
            run(13, "pull_request", 1),
        ];
        let jobs = [
            job(1, 10, 1, "gpui (macos-latest)", "cancelled", ""),
            job(2, 10, 2, "gpui (macos-latest)", "cancelled", ""),
            job(
                3,
                11,
                1,
                "headless (windows-latest)",
                "failure",
                "GitHub Actions 8",
            ),
        ];
        let attempts = [
            attempt(10, 1, "failure", "mergify[bot]"),
            attempt(10, 2, "failure", AUTOMATION),
            attempt(10, 3, "success", AUTOMATION),
            attempt(11, 1, "failure", "someone"),
            attempt(11, 2, "success", "someone"),
            attempt(12, 1, HELD, AUTOMATION),
            attempt(12, 2, "success", AUTOMATION),
        ];
        let failed = [(
            jobs[2].clone(),
            vec!["crate::tests a_flaky_test".to_string()],
        )];
        let table = attempts_table("o/r", &runs, &jobs, &attempts, false, &failed);
        assert!(
            table.contains("| GitHub found no runner for a job | 2 | 0 | 1 | 2 | 0 |"),
            "{table}"
        );
        assert!(
            table.contains("| GitHub held the run until it was approved | 1 | 1 | 0 | 1 | 0 |"),
            "{table}"
        );
        assert!(
            table.contains("| A job failed or was cancelled | 1 | 1 | 0 | 0 | 1 |"),
            "{table}"
        );
        assert!(
            table.contains(
                "- headless (windows-latest) ([job 3](https://github.com/o/r/actions/runs/11/job/3), \
                 attempt 1): `crate::tests a_flaky_test`"
            ),
            "{table}"
        );
        assert!(
            attempts_table("o/r", &runs[3..], &[], &[], false, &[])
                .contains("None: every green run")
        );
    }

    #[test]
    fn a_log_is_read_without_the_flag_an_older_gh_does_not_know() {
        let asked = std::sync::Mutex::new(Vec::new());
        let gh = |args: &[&str]| {
            asked.lock().unwrap().push(args.join(" "));
            if args.contains(&ESCAPES_KEPT) {
                Err(format!("unknown flag: {ESCAPES_KEPT}"))
            } else {
                Ok("FAIL [ 1.0s] crate::tests a_flaky_test".to_string())
            }
        };
        let log = without_a_flag_gh_lacks(&gh, &["api", ESCAPES_KEPT, "jobs/1/logs"]).unwrap();
        assert_eq!(failed_tests(&log), ["crate::tests a_flaky_test"]);
        assert_eq!(
            *asked.lock().unwrap(),
            [
                format!("api {ESCAPES_KEPT} jobs/1/logs"),
                "api jobs/1/logs".to_string()
            ]
        );
        let refused = |_: &[&str]| -> Result<String> { Err("gh: Not Found (HTTP 404)".into()) };
        assert!(without_a_flag_gh_lacks(&refused, &["api", ESCAPES_KEPT, "x"]).is_err());
    }

    #[test]
    fn what_github_did_not_give_is_named_and_not_told_as_nothing_found() {
        let gh = |args: &[&str]| {
            let asked = args
                .iter()
                .find(|arg| arg.starts_with("repos/"))
                .expect("a path");
            if asked.contains("workflows/ci.yml/runs") {
                Ok("10\tpull_request\tbranch\tsha\tsuccess\t0\t2\n".to_string())
            } else if asked.contains("runs/10/jobs") {
                Ok(["1\t1\tcheck\tfailure", "2\t2\tcheck\tsuccess"]
                    .map(|job| format!("{job}\t0\t60\tGitHub Actions 7\n"))
                    .concat())
            } else {
                Err("gh: Server Error (HTTP 502)".to_string())
            }
        };
        let report = report_for(7, 1_000_000_000, &gh).unwrap();
        assert!(!report.contains("None: every green run"), "{report}");
        assert!(!report.contains("no failed test in"), "{report}");
        let link = "https://github.com/";
        let attempts = report
            .lines()
            .find(|line| line.starts_with("Attempts GitHub did not give: "))
            .expect("the attempts not read");
        assert!(attempts.contains(link) && attempts.contains("runs/10/attempts/1"));
        let logs = report
            .lines()
            .find(|line| line.starts_with("Logs GitHub did not give, so their failed tests"))
            .expect("the logs not read");
        assert!(logs.contains("runs/10/job/1)"), "{logs}");
    }
}
