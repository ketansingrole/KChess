use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;
use std::process::Command;
use std::time::{Duration, Instant};

use base64::Engine as _;

use crate::runner_retry::{
    self, Clock, DEQUEUED_FOR_CHECKS, Gh, MERGIFY, PATIENCE, QUEUE_COMMAND, SUMMARY_JOB,
    WORKFLOW_BOT,
};
use crate::util::{Result, git, output, repository, root, say, unix_now, unix_seconds};

const MAIN: &str = "main";

const HOLD: &str = "hold";

const NEEDS_MERGE: &str = "needs-merge";

const ADR_INDEX: &str = "docs/adr/README.md";

const MARKER: &str = "<!-- keep-queued";

const FAILED_ALONE: &str = "failed tested alone";

const MERGIFY_REPORT: &str = "<!-- mergify:report ";

const CI_WORKFLOW: &str = ".github/workflows/ci.yml";

const RUNNER_RETRY_WORKFLOW: &str = "runner-retry.yml";

const HELD_RUN_LOOKS: usize = 12;

const LOOK_AGAIN: Duration = Duration::from_secs(5);

const BOT_NAME: &str = "github-actions[bot]";

const BOT_EMAIL: &str = "41898282+github-actions[bot]@users.noreply.github.com";

const PULLS: &str = r#".[] | [.number, .user.login, .draft, (.head.repo.full_name // ""), .head.ref, .head.sha, .base.ref, ([.labels[].name] | join(","))] | @tsv"#;

pub fn run(args: &[String]) -> Result {
    if !args.is_empty() {
        return Err("keep-queued takes no arguments.".into());
    }
    let repo = repository();
    let checkout = root();
    let gh = |args: &[&str]| output("gh", args);
    let deadline = Instant::now() + PATIENCE;
    let now = unix_now;
    let wait = |length: Duration| {
        if Instant::now() + length > deadline {
            return false;
        }
        std::thread::sleep(length);
        true
    };
    let clock = Clock {
        unix_now: &now,
        wait_unless_past_deadline: &wait,
    };
    remote_git(
        &checkout,
        &[
            "fetch",
            "--no-tags",
            "origin",
            "+refs/heads/main:refs/remotes/origin/main",
        ],
    )?;
    let main = git(&checkout, &["rev-parse", "origin/main"], &[0])?
        .trim()
        .to_string();
    let pulls = parse_pulls(&gh(&[
        "api",
        "--paginate",
        &format!("repos/{repo}/pulls?state=open&per_page=100"),
        "--jq",
        PULLS,
    ])?);
    let mut failures = Vec::new();
    let mut merged_cleanly = Vec::new();
    for pull in &pulls {
        if let Err(reason) = eligible(pull, &repo) {
            say(&format!("#{} is left: {reason}", pull.number));
            continue;
        }
        match keep_merged(&repo, &checkout, &main, pull, &gh, &clock) {
            Ok((said, clean)) => {
                say(&said);
                if clean {
                    merged_cleanly.push(pull);
                }
            }
            Err(cause) => failures.push(format!("#{}: {cause}", pull.number)),
        }
    }
    for pull in merged_cleanly {
        match requeue_after_checks(&repo, pull, &gh, &clock) {
            Ok(said) => say(&said),
            Err(cause) => failures.push(format!("#{}: {cause}", pull.number)),
        }
    }
    if failures.is_empty() {
        Ok(())
    } else {
        Err(failures.join("\n"))
    }
}

#[derive(Debug, PartialEq)]
struct Pull {
    number: u64,
    author: String,
    draft: bool,
    head_repository: String,
    branch: String,
    sha: String,
    base: String,
    labels: Vec<String>,
}

impl Pull {
    fn labelled(&self, label: &str) -> bool {
        self.labels.iter().any(|name| name == label)
    }
}

fn parse_pulls(tsv: &str) -> Vec<Pull> {
    tsv.lines()
        .filter_map(|line| match line.split('\t').collect::<Vec<_>>()[..] {
            [
                number,
                author,
                draft,
                head_repository,
                branch,
                sha,
                base,
                labels,
            ] => Some(Pull {
                number: number.parse().ok()?,
                author: author.into(),
                draft: draft == "true",
                head_repository: head_repository.into(),
                branch: branch.into(),
                sha: sha.into(),
                base: base.into(),
                labels: labels
                    .split(',')
                    .filter(|name| !name.is_empty())
                    .map(Into::into)
                    .collect(),
            }),
            _ => None,
        })
        .collect()
}

fn eligible(pull: &Pull, repo: &str) -> std::result::Result<(), String> {
    let owner = repo.split('/').next().unwrap_or_default();
    if pull.author != owner {
        return Err(format!("{} opened it, not {owner}.", pull.author));
    }
    if pull.head_repository != repo {
        return Err(format!(
            "its branch is in {:?}, not this repository.",
            pull.head_repository
        ));
    }
    if pull.base != MAIN {
        return Err(format!("it merges into {}, not {MAIN}.", pull.base));
    }
    if pull.draft {
        return Err("it is a draft.".into());
    }
    if pull.labelled(HOLD) {
        return Err(format!("it is held (`{HOLD}`)."));
    }
    Ok(())
}

fn keep_merged(
    repo: &str,
    checkout: &Path,
    main: &str,
    pull: &Pull,
    gh: Gh,
    clock: &Clock,
) -> Result<(String, bool)> {
    let number = pull.number;
    let local = format!("refs/keep-queued/{number}");
    remote_git(
        checkout,
        &[
            "fetch",
            "--no-tags",
            "origin",
            &format!("+refs/heads/{}:{local}", pull.branch),
        ],
    )?;
    let fetched = git(checkout, &["rev-parse", &local], &[0])?;
    if fetched.trim() != pull.sha {
        return Ok((
            format!("#{number} moved while it was read; its push starts this again."),
            false,
        ));
    }
    let work = tempfile::tempdir().map_err(|cause| format!("No folder to merge in: {cause}"))?;
    let message = format!("Merge {MAIN} into {}", pull.branch);
    match merge_main(
        checkout,
        &work.path().join("tree"),
        &pull.sha,
        main,
        &message,
    )? {
        Merged::Clean => {
            unlabel(repo, pull, gh)?;
            Ok((format!("#{number} merges with {MAIN} as it is."), true))
        }
        Merged::Wrote(commit) => {
            remote_git(
                checkout,
                &[
                    "push",
                    "origin",
                    &format!("{commit}:refs/heads/{}", pull.branch),
                ],
            )?;
            unlabel(repo, pull, gh)?;
            let ci = start_ci(repo, &commit, &pull.branch, main, gh, clock)?;
            Ok((
                format!("#{number}: {MAIN} merged in as {commit}, writing {ADR_INDEX}; {ci}"),
                false,
            ))
        }
        Merged::NeedsPerson(files) => {
            ask_person(repo, pull, &files, gh)?;
            Ok((
                format!(
                    "#{number} needs a person to merge {MAIN}: {}",
                    files.join(", ")
                ),
                false,
            ))
        }
    }
}

#[derive(Debug, PartialEq)]
enum Merged {
    Clean,
    Wrote(String),
    NeedsPerson(Vec<String>),
}

fn conflicts(repo: &Path, head: &str, main: &str) -> Result<Vec<String>> {
    let answer = git(
        repo,
        &[
            "merge-tree",
            "--write-tree",
            "--name-only",
            "--no-messages",
            head,
            main,
        ],
        &[0, 1],
    )?;
    let files: BTreeSet<String> = answer
        .lines()
        .skip(1)
        .filter(|line| !line.is_empty())
        .map(Into::into)
        .collect();
    Ok(files.into_iter().collect())
}

fn merge_main(repo: &Path, work: &Path, head: &str, main: &str, message: &str) -> Result<Merged> {
    let conflicted = conflicts(repo, head, main)?;
    if conflicted.is_empty() {
        return Ok(Merged::Clean);
    }
    let by_hand: Vec<String> = conflicted
        .iter()
        .filter(|file| *file != ADR_INDEX)
        .cloned()
        .collect();
    if !by_hand.is_empty() {
        return Ok(Merged::NeedsPerson(by_hand));
    }
    let tree = work.to_string_lossy();
    git(
        repo,
        &["worktree", "add", "--detach", "--quiet", &tree, head],
        &[0],
    )?;
    let merged = merge_in(work, main, message);
    let removed = git(repo, &["worktree", "remove", "--force", &tree], &[0]);
    let merged = merged?;
    removed?;
    Ok(merged)
}

fn merge_in(work: &Path, main: &str, message: &str) -> Result<Merged> {
    let name = format!("user.name={BOT_NAME}");
    let email = format!("user.email={BOT_EMAIL}");
    let as_bot = ["-c", name.as_str(), "-c", email.as_str()];
    git(
        work,
        &[&as_bot[..], &["merge", "--no-ff", "--no-commit", main]].concat(),
        &[0, 1],
    )?;
    let stage = |number: u8| git(work, &["show", &format!(":{number}:{ADR_INDEX}")], &[0]).ok();
    let person = |files: Vec<String>| -> Result<Merged> {
        git(work, &["merge", "--abort"], &[0])?;
        Ok(Merged::NeedsPerson(files))
    };
    let index = stage(2)
        .zip(stage(3))
        .and_then(|(ours, theirs)| merge_adr_index(stage(1).as_deref(), &ours, &theirs));
    let Some(index) = index else {
        return person(vec![ADR_INDEX.into()]);
    };
    std::fs::write(work.join(ADR_INDEX), index).map_err(|cause| format!("{ADR_INDEX}: {cause}"))?;
    git(work, &["add", "--", ADR_INDEX], &[0])?;
    let unmerged = git(work, &["diff", "--name-only", "--diff-filter=U"], &[0])?;
    if !unmerged.trim().is_empty() {
        return person(unmerged.lines().map(Into::into).collect());
    }
    git(
        work,
        &[
            &as_bot[..],
            &[
                "commit",
                "--quiet",
                "--no-verify",
                "-m",
                message,
                "-m",
                &format!(
                    "`cargo xtask keep-queued` (.github/workflows/keep-queued.yml) wrote {ADR_INDEX}."
                ),
            ],
        ]
        .concat(),
        &[0],
    )?;
    let commit = git(work, &["rev-parse", "HEAD"], &[0])?.trim().to_string();
    Ok(Merged::Wrote(commit))
}

struct Index<'a> {
    head: Vec<&'a str>,
    rows: BTreeMap<&'a str, &'a str>,
    order: Vec<&'a str>,
    tail: Vec<&'a str>,
}

impl<'a> Index<'a> {
    fn row(&self, target: &str) -> Option<&'a str> {
        self.rows.get(target).copied()
    }
}

fn row_target(line: &str) -> Option<&str> {
    line.strip_prefix("| [")?
        .split_once("](")?
        .1
        .split_once(')')
        .map(|(target, _)| target)
}

fn parse_index(text: &str) -> Option<Index<'_>> {
    let mut index = Index {
        head: Vec::new(),
        rows: BTreeMap::new(),
        order: Vec::new(),
        tail: Vec::new(),
    };
    for line in text.lines() {
        match row_target(line) {
            Some(_) if !index.tail.is_empty() => return None,
            Some(target) => {
                if index.rows.insert(target, line).is_some() {
                    return None;
                }
                index.order.push(target);
            }
            None if index.rows.is_empty() => index.head.push(line),
            None => index.tail.push(line),
        }
    }
    Some(index)
}

fn three_way<T: PartialEq + Clone>(base: Option<T>, ours: T, theirs: T) -> Option<T> {
    if ours == theirs || base.as_ref() == Some(&theirs) {
        Some(ours)
    } else if base.as_ref() == Some(&ours) {
        Some(theirs)
    } else {
        None
    }
}

fn merge_adr_index(base: Option<&str>, ours: &str, theirs: &str) -> Option<String> {
    let eol = if ours.contains("\r\n") { "\r\n" } else { "\n" };
    let base = match base {
        Some(text) => Some(parse_index(text)?),
        None => None,
    };
    let ours = parse_index(ours)?;
    let theirs = parse_index(theirs)?;
    let head = three_way(
        base.as_ref().map(|index| index.head.clone()),
        ours.head.clone(),
        theirs.head.clone(),
    )?;
    let tail = three_way(
        base.as_ref().map(|index| index.tail.clone()),
        ours.tail.clone(),
        theirs.tail.clone(),
    )?;
    let mut targets = ours.order.clone();
    for &target in &theirs.order {
        if !ours.rows.contains_key(target) {
            let at = targets
                .iter()
                .position(|&listed| listed > target)
                .unwrap_or(targets.len());
            targets.insert(at, target);
        }
    }
    let mut rows = Vec::new();
    for target in targets {
        let row = three_way(
            base.as_ref().map(|index| index.row(target)),
            ours.row(target),
            theirs.row(target),
        )?;
        rows.extend(row);
    }
    let lines: Vec<&str> = head.into_iter().chain(rows).chain(tail).collect();
    Some(format!("{}{eol}", lines.join(eol)))
}

fn person_comment(sha: &str, files: &[String]) -> String {
    let named: Vec<String> = files.iter().map(|file| format!("`{file}`")).collect();
    format!(
        "{MAIN} does not merge into this branch by itself: {} {} by hand. Once it is merged and \
         CI passes, the pull request rejoins the queue.\n\n{MARKER} {sha} {} -->",
        named.join(", "),
        if files.len() == 1 {
            "needs merging"
        } else {
            "need merging"
        },
        files.join(" ")
    )
}

fn ask_person(repo: &str, pull: &Pull, files: &[String], gh: Gh) -> Result {
    let number = pull.number;
    let body = person_comment(&pull.sha, files);
    let marker = body.lines().last().unwrap_or_default();
    let asked = gh(&[
        "api",
        "--paginate",
        &format!("repos/{repo}/issues/{number}/comments?per_page=100"),
        "--jq",
        &format!(r#".[] | select(.user.login == "{WORKFLOW_BOT}") | .body | @json"#),
    ])?
    .lines()
    .filter_map(|line| serde_json::from_str::<String>(line).ok())
    .any(|sent| sent.lines().last() == Some(marker));
    if !asked {
        gh(&[
            "api",
            &format!("repos/{repo}/issues/{number}/comments"),
            "-f",
            &format!("body={body}"),
            "--jq",
            ".id",
        ])?;
    }
    if !pull.labelled(NEEDS_MERGE) {
        gh(&[
            "api",
            &format!("repos/{repo}/issues/{number}/labels"),
            "-f",
            &format!("labels[]={NEEDS_MERGE}"),
            "--jq",
            ".[].name",
        ])?;
    }
    Ok(())
}

fn unlabel(repo: &str, pull: &Pull, gh: Gh) -> Result {
    if pull.labelled(NEEDS_MERGE) {
        gh(&[
            "api",
            "-X",
            "DELETE",
            &format!("repos/{repo}/issues/{}/labels/{NEEDS_MERGE}", pull.number),
            "--jq",
            ".[].name",
        ])?;
    }
    Ok(())
}

fn start_ci(
    repo: &str,
    sha: &str,
    branch: &str,
    main: &str,
    gh: Gh,
    clock: &Clock,
) -> Result<String> {
    for look in 0..HELD_RUN_LOOKS {
        if look > 0 && !(clock.wait_unless_past_deadline)(LOOK_AGAIN) {
            break;
        }
        let held = gh(&[
            "api",
            &format!("repos/{repo}/actions/runs?head_sha={sha}&status=action_required"),
            "--jq",
            r#".workflow_runs[] | select(.event == "pull_request") | "\(.id)\t\(.path)""#,
        ])?;
        let runs: Vec<(&str, &str)> = held
            .lines()
            .filter_map(|line| line.split_once('\t'))
            .collect();
        if runs.iter().any(|(_, path)| *path == CI_WORKFLOW) {
            for (id, _) in &runs {
                gh(&[
                    "api",
                    "-X",
                    "POST",
                    &format!("repos/{repo}/actions/runs/{id}/approve"),
                ])?;
            }
            return Ok(format!("its held runs ({}) are approved.", runs.len()));
        }
    }
    gh(&[
        "workflow",
        "run",
        "ci.yml",
        "--repo",
        repo,
        "--ref",
        branch,
        "-f",
        &format!("base={main}"),
    ])?;
    Ok(format!("CI runs on it as a pull request onto {main}."))
}

#[derive(Debug, PartialEq)]
struct Dequeue {
    title: String,
    completed: String,
    report: Option<Report>,
    ci: String,
    runner_retry_busy: bool,
    queued_since_head: usize,
}

#[derive(Debug, PartialEq)]
struct Report {
    code: String,
    failed_alone: bool,
}

fn parse_report(body: &str) -> Option<Report> {
    let json = body.lines().find_map(|line| {
        line.trim()
            .strip_prefix(MERGIFY_REPORT)?
            .strip_suffix("-->")
    })?;
    let report: serde_json::Value = serde_json::from_str(json.trim()).ok()?;
    let code = report["dequeue_reason"]["code"].as_str()?.to_string();
    let failed_alone = report["notes"].as_array().is_some_and(|notes| {
        notes.iter().any(|note| {
            note["lines"].as_array().is_some_and(|lines| {
                lines
                    .iter()
                    .filter_map(serde_json::Value::as_str)
                    .any(|line| line.contains(FAILED_ALONE))
            })
        })
    });
    Some(Report { code, failed_alone })
}

fn requeue_decision(dequeue: &Dequeue) -> std::result::Result<i64, String> {
    if !dequeue.title.starts_with(DEQUEUED_FOR_CHECKS) {
        return Err(format!("Mergify says {:?}.", dequeue.title));
    }
    let Some(report) = &dequeue.report else {
        return Err("Mergify left no report of why it dequeued it.".into());
    };
    if report.code != "CHECKS_FAILED" {
        return Err(format!("Mergify's last report says {}.", report.code));
    }
    if report.failed_alone {
        return Err("it failed tested alone on top of main: the failure is its own.".into());
    }
    if dequeue.ci != "success" {
        return Err(format!("its own {SUMMARY_JOB} is {:?}.", dequeue.ci));
    }
    if dequeue.runner_retry_busy {
        return Err("Runner retry is still running; its end looks again.".into());
    }
    if dequeue.queued_since_head > 0 {
        return Err("it was queued again once on this commit already; queue it by hand.".into());
    }
    unix_seconds(&dequeue.completed)
        .ok_or_else(|| format!("GitHub gave its dequeue as {:?}.", dequeue.completed))
}

fn requeue_after_checks(repo: &str, pull: &Pull, gh: Gh, clock: &Clock) -> Result<String> {
    let number = pull.number;
    let sha = &pull.sha;
    let check = gh(&[
        "api",
        &format!("repos/{repo}/commits/{sha}/check-runs?check_name=Mergify%20Merge%20Queue"),
        "--jq",
        r#".check_runs[0] | [.status // "", .output.title // "", .completed_at // ""] | @tsv"#,
    ])?;
    let [status, title, completed] =
        check.trim_end_matches('\n').split('\t').collect::<Vec<_>>()[..]
    else {
        return Err(format!(
            "GitHub described #{number}'s Mergify check as {check:?}."
        ));
    };
    if status != "completed" || !title.starts_with(DEQUEUED_FOR_CHECKS) {
        return Ok(format!("#{number} is not dequeued for failed checks."));
    }
    let report = gh(&[
        "api",
        "--paginate",
        &format!("repos/{repo}/issues/{number}/comments?per_page=100"),
        "--jq",
        &format!(
            r#".[] | select(.user.login == "{MERGIFY}" and (.body | contains("mergify:report"))) | .body | @json"#
        ),
    ])?
    .lines()
    .filter_map(|line| serde_json::from_str::<String>(line).ok())
    .next_back()
    .and_then(|body| parse_report(&body));
    let ci = gh(&[
        "api",
        &format!("repos/{repo}/commits/{sha}/check-runs?check_name={SUMMARY_JOB}"),
        "--jq",
        r#"[.check_runs[]] | sort_by(.started_at) | last | .conclusion // """#,
    ])?
    .trim()
    .to_string();
    let busy = |status: &str| -> Result<bool> {
        let count = gh(&[
            "api",
            &format!(
                "repos/{repo}/actions/workflows/{RUNNER_RETRY_WORKFLOW}/runs?status={status}&per_page=1"
            ),
            "--jq",
            ".total_count",
        ])?;
        Ok(count.trim() != "0")
    };
    let runner_retry_busy = busy("in_progress")? || busy("queued")?;
    let appeared = gh(&[
        "api",
        "--paginate",
        &format!("repos/{repo}/commits/{sha}/check-runs?per_page=100"),
        "--jq",
        ".check_runs[].started_at // empty",
    ])?
    .lines()
    .min()
    .unwrap_or_default()
    .to_string();
    let queued_since_head = gh(&[
        "api",
        "--paginate",
        &format!("repos/{repo}/issues/{number}/comments?per_page=100"),
        "--jq",
        &format!(
            r#".[] | select(.user.login == "{WORKFLOW_BOT}" and (.body | startswith("{QUEUE_COMMAND}"))) | .created_at"#
        ),
    ])?
    .lines()
    .filter(|sent| *sent >= appeared.as_str())
    .count();
    let dequeue = Dequeue {
        title: title.into(),
        completed: completed.into(),
        report,
        ci,
        runner_retry_busy,
        queued_since_head,
    };
    match requeue_decision(&dequeue) {
        Ok(dequeued) => runner_retry::queue_again(repo, number, sha, dequeued, gh, clock),
        Err(reason) => Ok(format!("#{number} stays out of the queue: {reason}")),
    }
}

fn remote_git(repo: &Path, args: &[&str]) -> Result<String> {
    let mut command = Command::new("git");
    command.current_dir(repo).args(args);
    crate::util::without_git_location(&mut command);
    if let Some(token) = std::env::var("GH_TOKEN")
        .ok()
        .filter(|token| !token.is_empty())
    {
        let basic =
            base64::engine::general_purpose::STANDARD.encode(format!("x-access-token:{token}"));
        command
            .env("GIT_CONFIG_COUNT", "1")
            .env("GIT_CONFIG_KEY_0", "http.https://github.com/.extraheader")
            .env(
                "GIT_CONFIG_VALUE_0",
                format!("AUTHORIZATION: basic {basic}"),
            );
    }
    let out = command
        .output()
        .map_err(|cause| format!("Could not run git: {cause}"))?;
    if !out.status.success() {
        return Err(format!(
            "git {} failed: {}",
            args.join(" "),
            String::from_utf8_lossy(&out.stderr).trim()
        ));
    }
    Ok(String::from_utf8_lossy(&out.stdout).into_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    const OWNER_REPO: &str = "owner/repo";

    fn pull() -> Pull {
        Pull {
            number: 7,
            author: "owner".into(),
            draft: false,
            head_repository: OWNER_REPO.into(),
            branch: "topic".into(),
            sha: "abc".into(),
            base: MAIN.into(),
            labels: vec![],
        }
    }

    #[test]
    fn only_the_owners_own_ready_unheld_branches_onto_main_are_kept_queued() {
        assert_eq!(eligible(&pull(), OWNER_REPO), Ok(()));
        let left = [
            Pull {
                author: "someone".into(),
                ..pull()
            },
            Pull {
                head_repository: "someone/repo".into(),
                ..pull()
            },
            Pull {
                head_repository: String::new(),
                ..pull()
            },
            Pull {
                base: "release".into(),
                ..pull()
            },
            Pull {
                draft: true,
                ..pull()
            },
            Pull {
                labels: vec!["ui".into(), HOLD.into()],
                ..pull()
            },
        ];
        for pull in left {
            assert!(eligible(&pull, OWNER_REPO).is_err(), "{pull:?}");
        }
    }

    #[test]
    fn pull_requests_are_read_from_githubs_listing() {
        let listing = "7\towner\tfalse\towner/repo\ttopic\tabc\tmain\tui,hold\n8\towner\ttrue\t\tgone\tdef\tmain\t\n";
        let pulls = parse_pulls(listing);
        assert_eq!(
            pulls[0],
            Pull {
                labels: vec!["ui".into(), HOLD.into()],
                ..pull()
            }
        );
        assert!(
            pulls[1].draft && pulls[1].labels.is_empty() && pulls[1].head_repository.is_empty()
        );
    }

    const INDEX_HEAD: &str = "# Records\n\n| ADR | Decision |\n|---|---|\n";

    fn index(rows: &[&str]) -> String {
        let rows: String = rows
            .iter()
            .map(|row| format!("| [{}]({row}.md) | {row} |\n", &row[..4]))
            .collect();
        format!("{INDEX_HEAD}{rows}")
    }

    #[test]
    fn the_adr_index_keeps_both_sides_rows_in_number_order() {
        let base = index(&["0001-a", "0002-b"]);
        let ours = index(&["0001-a", "0002-b", "0004-ours"]);
        let theirs = index(&["0001-a", "0002-b", "0003-theirs", "0004-theirs"]);
        assert_eq!(
            merge_adr_index(Some(&base), &ours, &theirs),
            Some(index(&[
                "0001-a",
                "0002-b",
                "0003-theirs",
                "0004-ours",
                "0004-theirs"
            ]))
        );
    }

    #[test]
    fn the_adr_index_takes_a_row_changed_on_one_side_and_refuses_one_changed_on_both() {
        let base = index(&["0001-a", "0002-b"]);
        let renamed = base.replace("| 0002-b |", "| renamed |");
        let ours = format!("{renamed}| [0003](0003-c.md) | c |\n");
        assert_eq!(
            merge_adr_index(Some(&base), &ours, &index(&["0001-a", "0002-b", "0005-d"])),
            Some(format!(
                "{renamed}| [0003](0003-c.md) | c |\n| [0005](0005-d.md) | 0005-d |\n"
            ))
        );
        let other = base.replace("| 0002-b |", "| other |");
        assert_eq!(merge_adr_index(Some(&base), &renamed, &other), None);
        let reworded = base.replace("# Records", "# Decisions");
        let headed = base.replace("# Records", "# Why");
        assert_eq!(merge_adr_index(Some(&base), &reworded, &headed), None);
    }

    #[test]
    fn rows_keep_their_order_and_new_ones_go_in_by_number() {
        let base = "# Records\n\n| [0002](0002-z.md) | z |\n| [0002](0002-a.md) | a |\n| [0004](0004-d.md) | d |\n";
        let ours = format!("{base}| [0005](0005-e.md) | e |\n");
        let theirs = base.replace(
            "| [0004](0004-d.md) | d |\n",
            "| [0003](0003-c.md) | c |\n| [0004](0004-d.md) | d |\n",
        );
        assert_eq!(
            merge_adr_index(Some(base), &ours, &theirs),
            Some(
                "# Records\n\n| [0002](0002-z.md) | z |\n| [0002](0002-a.md) | a |\n| [0003](0003-c.md) | c |\n| [0004](0004-d.md) | d |\n| [0005](0005-e.md) | e |\n"
                    .to_string()
            )
        );
    }

    #[test]
    fn an_adr_index_keeps_its_line_endings() {
        let base = "# Records\r\n\r\n| [0001](0001-a.md) | a |\r\n";
        let ours = format!("{base}| [0002](0002-b.md) | b |\r\n");
        assert_eq!(merge_adr_index(Some(base), &ours, base), Some(ours.clone()));
    }

    #[test]
    fn the_repositorys_adr_index_merged_with_itself_is_unchanged() {
        let text = std::fs::read_to_string(root().join(ADR_INDEX)).unwrap();
        assert_eq!(merge_adr_index(Some(&text), &text, &text), Some(text));
    }

    #[test]
    fn a_person_is_asked_once_for_each_head_and_set_of_files() {
        let files = vec![
            "apps/gpui/src/e2e/mod.rs".to_string(),
            ADR_INDEX.to_string(),
        ];
        let body = person_comment("abc", &files);
        assert!(body.starts_with(
            "main does not merge into this branch by itself: `apps/gpui/src/e2e/mod.rs`, `docs/adr/README.md` need merging by hand."
        ));
        assert_eq!(
            body.lines().last(),
            Some("<!-- keep-queued abc apps/gpui/src/e2e/mod.rs docs/adr/README.md -->")
        );
        assert_ne!(
            person_comment("def", &files).lines().last(),
            body.lines().last()
        );
    }

    fn report(notes: &str) -> String {
        format!(
            "<!---\nDO NOT EDIT\n-->\n\n{MERGIFY_REPORT}{{\"schema\": \"mergify.report/2\", \"dequeue_reason\": {{\"code\": \"CHECKS_FAILED\"}}, \"notes\": [{{\"lines\": [\"{notes}\"]}}]}} -->\n\n### Left the queue\n"
        )
    }

    #[test]
    fn mergifys_report_says_whether_the_failure_was_the_pull_requests_alone() {
        assert_eq!(
            parse_report(&report(
                "The failure is in this pull request. It failed tested alone on top of `main`."
            )),
            Some(Report {
                code: "CHECKS_FAILED".into(),
                failed_alone: true,
            })
        );
        assert_eq!(
            parse_report(&report(
                "Not proven to be this pull request's failure. It failed in a batch with #1032, and was not tested alone."
            )),
            Some(Report {
                code: "CHECKS_FAILED".into(),
                failed_alone: false,
            })
        );
        assert_eq!(parse_report("Tick the box to add this pull request"), None);
    }

    fn dequeue() -> Dequeue {
        Dequeue {
            title: format!("{DEQUEUED_FOR_CHECKS} for this one"),
            completed: "2026-12-10T20:20:58Z".into(),
            report: Some(Report {
                code: "CHECKS_FAILED".into(),
                failed_alone: false,
            }),
            ci: "success".into(),
            runner_retry_busy: false,
            queued_since_head: 0,
        }
    }

    #[test]
    fn a_green_pull_request_dequeued_for_a_batchs_failure_is_queued_again_once_per_commit() {
        assert_eq!(
            requeue_decision(&dequeue()),
            Ok(unix_seconds("2026-12-10T20:20:58Z").unwrap())
        );
        let left = [
            Dequeue {
                title: "Dequeued — conflict with base branch".into(),
                ..dequeue()
            },
            Dequeue {
                report: None,
                ..dequeue()
            },
            Dequeue {
                report: Some(Report {
                    code: "CONFLICT_WITH_BASE_BRANCH".into(),
                    failed_alone: false,
                }),
                ..dequeue()
            },
            Dequeue {
                report: Some(Report {
                    code: "CHECKS_FAILED".into(),
                    failed_alone: true,
                }),
                ..dequeue()
            },
            Dequeue {
                ci: "failure".into(),
                ..dequeue()
            },
            Dequeue {
                ci: String::new(),
                ..dequeue()
            },
            Dequeue {
                runner_retry_busy: true,
                ..dequeue()
            },
            Dequeue {
                queued_since_head: 1,
                ..dequeue()
            },
        ];
        for dequeue in left {
            assert!(requeue_decision(&dequeue).is_err(), "{dequeue:?}");
        }
    }

    struct Repository {
        folder: tempfile::TempDir,
    }

    impl Repository {
        fn new(files: &[(&str, &str)]) -> Repository {
            let repository = Repository {
                folder: tempfile::tempdir().unwrap(),
            };
            repository.git(&["init", "--quiet", "--initial-branch", MAIN]);
            repository.commit(files);
            repository
        }

        fn path(&self) -> &Path {
            self.folder.path()
        }

        fn git(&self, args: &[&str]) -> String {
            git(self.path(), args, &[0]).unwrap().trim().to_string()
        }

        fn commit(&self, files: &[(&str, &str)]) -> String {
            for (file, text) in files {
                let path = self.path().join(file);
                std::fs::create_dir_all(path.parent().unwrap()).unwrap();
                std::fs::write(path, text).unwrap();
            }
            self.git(&["add", "--all"]);
            self.git(&[
                "-c",
                "user.name=Test",
                "-c",
                "user.email=test@example.com",
                "commit",
                "--quiet",
                "-m",
                "change",
            ]);
            self.git(&["rev-parse", "HEAD"])
        }

        fn read(&self, commit: &str, file: &str) -> String {
            self.git(&["show", &format!("{commit}:{file}")])
        }

        fn merge(&self, head: &str, main: &str) -> Merged {
            let work = tempfile::tempdir().unwrap();
            let merged = merge_main(
                self.path(),
                &work.path().join("tree"),
                head,
                main,
                "Merge main",
            )
            .unwrap();
            assert_eq!(self.git(&["worktree", "list"]).lines().count(), 1);
            merged
        }
    }

    fn diverged(topic: &[(&str, &str)], main: &[(&str, &str)]) -> (Repository, String, String) {
        let repository = Repository::new(&[
            ("apps/a.rs", "// one\nfn a() {}\n"),
            ("crates/b.rs", "// one\n// two\nfn b() {}\n"),
            (ADR_INDEX, &index(&["0001-a", "0002-b"])),
        ]);
        repository.git(&["checkout", "--quiet", "-b", "topic"]);
        let head = repository.commit(topic);
        repository.git(&["checkout", "--quiet", MAIN]);
        let main = repository.commit(main);
        (repository, head, main)
    }

    #[test]
    fn main_merges_in_when_only_the_adr_index_conflicts() {
        let (repository, head, main) = diverged(
            &[
                ("apps/a.rs", "fn a() {}\n"),
                (ADR_INDEX, &index(&["0001-a", "0002-b", "0003-topic"])),
            ],
            &[
                ("crates/b.rs", "// one\nfn b() {}\n"),
                (ADR_INDEX, &index(&["0001-a", "0002-b", "0003-main"])),
            ],
        );
        let Merged::Wrote(commit) = repository.merge(&head, &main) else {
            panic!("main did not merge in");
        };
        assert_eq!(
            repository.git(&["rev-list", "--parents", "-n", "1", &commit]),
            format!("{commit} {head} {main}")
        );
        assert_eq!(
            format!("{}\n", repository.read(&commit, ADR_INDEX)),
            index(&["0001-a", "0002-b", "0003-main", "0003-topic"])
        );
        assert_eq!(repository.read(&commit, "apps/a.rs"), "fn a() {}");
        assert_eq!(repository.read(&commit, "crates/b.rs"), "// one\nfn b() {}");
    }

    #[test]
    fn any_other_conflict_leaves_the_branch_to_a_person() {
        let (repository, head, main) = diverged(
            &[
                ("crates/b.rs", "// one\n// two\nfn b() -> u8 { 1 }\n"),
                (ADR_INDEX, &index(&["0001-a", "0002-b", "0003-topic"])),
            ],
            &[
                ("crates/b.rs", "// one\n// two\nfn b() -> u8 { 2 }\n"),
                (ADR_INDEX, &index(&["0001-a", "0002-b", "0003-main"])),
            ],
        );
        assert_eq!(
            repository.merge(&head, &main),
            Merged::NeedsPerson(vec!["crates/b.rs".into()])
        );
        assert_eq!(repository.git(&["rev-parse", "topic"]), head);
    }

    #[test]
    fn an_adr_index_both_sides_changed_alike_is_aborted_for_a_person() {
        let (repository, head, main) = diverged(
            &[(
                ADR_INDEX,
                &index(&["0001-a", "0002-b"]).replace("| 0002-b |", "| topic |"),
            )],
            &[(
                ADR_INDEX,
                &index(&["0001-a", "0002-b"]).replace("| 0002-b |", "| main |"),
            )],
        );
        assert_eq!(
            repository.merge(&head, &main),
            Merged::NeedsPerson(vec![ADR_INDEX.into()])
        );
    }

    #[test]
    fn a_branch_that_merges_cleanly_is_left_as_it_is() {
        let (repository, head, main) = diverged(
            &[("apps/a.rs", "// one\nfn a() -> u8 { 1 }\n")],
            &[("crates/b.rs", "// one\n// two\nfn b() -> u8 { 2 }\n")],
        );
        assert_eq!(repository.merge(&head, &main), Merged::Clean);
    }
}
