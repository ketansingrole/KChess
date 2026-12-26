use std::path::Path;

use crate::runner_retry::{Gh, QUEUE_BRANCH, attempt_jobs, failed_for_more_than_a_runner};
use crate::util::{Result, git, output, repository, root, say};

pub const ARTIFACT_PREFIX: &str = "tested-tree-";

const CI_WORKFLOW: &str = ".github/workflows/ci.yml";

const RETESTED_JOBS: [&str; 5] = [
    "gpui (macos-latest)",
    "gpui (windows-latest)",
    "gpui (ubuntu-latest)",
    "headless (windows-latest)",
    "headless (macos-latest)",
];

const MACOS_JOBS: [(&str, &str); 2] = [
    ("gpui-macos-passed", "gpui (macos-latest)"),
    ("headless-macos-passed", "headless (macos-latest)"),
];

const ARTIFACTS: &str = ".total_count, (.artifacts[] | [.workflow_run.id, .expired] | @tsv)";

const RUN: &str = r#"[.status, (.conclusion // ""), .event, .head_branch, (.head_repository.full_name // ""), .path, .run_attempt, .head_sha] | @tsv"#;

const JOBS: &str = r#".jobs[] | [.name, (.conclusion // "")] | @tsv"#;

pub fn run(args: &[String]) -> Result {
    let [tree] = args else {
        return Err("queue-tested needs the tree to look for.".into());
    };
    if !is_object_id(tree) {
        return Err(format!("queue-tested takes a git tree's id, not {tree}."));
    }
    let gh = |args: &[&str]| output("gh", args);
    let tested = match tested_by(&repository(), tree, &gh) {
        Ok(Some(run)) => {
            say(&format!("Merge queue run {run} tested tree {tree}."));
            true
        }
        Ok(None) => {
            say(&format!("No merge queue run tested tree {tree}."));
            false
        }
        Err(cause) => {
            say(&format!(
                "Could not tell whether the merge queue tested {tree}: {cause}"
            ));
            false
        }
    };
    println!("tested={tested}");
    let attempt = std::env::var("GITHUB_RUN_ATTEMPT").unwrap_or_default();
    let superseded = !tested && superseded(&root(), &repository(), &attempt, &gh);
    println!("superseded={superseded}");
    Ok(())
}

fn superseded(checkout: &Path, repo: &str, attempt: &str, gh: Gh) -> bool {
    if attempt != "1" {
        say("A run started again runs every job.");
        return false;
    }
    match superseding_run(checkout, repo, gh) {
        Ok(Some(run)) => {
            say(&format!(
                "Merge queue run {run} tested main's tip, which holds this commit and runs the \
                 app's and the headless jobs."
            ));
            true
        }
        Ok(None) => {
            say("No later commit on main stands in for this one.");
            false
        }
        Err(cause) => {
            say(&format!(
                "Could not tell whether a later commit on main stands in for this one: {cause}"
            ));
            false
        }
    }
}

fn superseding_run(checkout: &Path, repo: &str, gh: Gh) -> Result<Option<String>> {
    let ask = |args: &[&str]| git(checkout, args, &[0]).map(|text| text.trim().to_string());
    ask(&["fetch", "--quiet", "--no-tags", "origin", "main"])?;
    let tip = ask(&["rev-parse", "FETCH_HEAD"])?;
    let head = ask(&["rev-parse", "HEAD"])?;
    if tip == head
        || ask(&["merge-base", &head, &tip])? != head
        || !crate::check::reaches_the_build(checkout, &format!("{tip}^1"), &tip)?
    {
        return Ok(None);
    }
    tested_by(repo, &ask(&["rev-parse", &format!("{tip}^{{tree}}")])?, gh)
}

pub fn macos(args: &[String]) -> Result {
    let [tree] = args else {
        return Err("macos-passed needs the tree to look for.".into());
    };
    if !is_object_id(tree) {
        return Err(format!("macos-passed takes a git tree's id, not {tree}."));
    }
    let gh = |args: &[&str]| output("gh", args);
    let passed = macos_jobs_passed(&repository(), tree, &gh).unwrap_or_else(|cause| {
        say(&format!("Every macOS job runs: {cause}"));
        Vec::new()
    });
    for (name, job) in MACOS_JOBS {
        println!("{name}={}", passed.contains(&job));
    }
    Ok(())
}

fn is_object_id(text: &str) -> bool {
    matches!(text.len(), 40 | 64) && text.bytes().all(|byte| byte.is_ascii_hexdigit())
}

struct Artifacts {
    total: usize,
    runs: Vec<(String, bool)>,
}

struct Run {
    status: String,
    conclusion: String,
    event: String,
    branch: String,
    repository: String,
    path: String,
    attempt: String,
    sha: String,
}

impl Run {
    fn is_the_queues(&self, repo: &str) -> bool {
        self.event == "pull_request"
            && self.branch.starts_with(QUEUE_BRANCH)
            && self.repository == repo
            && self.path == CI_WORKFLOW
    }
}

fn artifacts_of(repo: &str, tree: &str, gh: Gh) -> Result<Artifacts> {
    let answer = gh(&[
        "api",
        &format!("repos/{repo}/actions/artifacts?name={ARTIFACT_PREFIX}{tree}&per_page=100"),
        "--jq",
        ARTIFACTS,
    ])?;
    parse_artifacts(&answer)
        .ok_or_else(|| format!("GitHub listed the artifacts of tree {tree} as {answer:?}."))
}

fn parse_artifacts(answer: &str) -> Option<Artifacts> {
    let mut lines = answer.lines();
    let total = lines.next()?.trim().parse().ok()?;
    let runs = lines
        .map(|line| {
            let (id, expired) = line.trim().split_once('\t')?;
            let numbered = !id.is_empty() && id.bytes().all(|byte| byte.is_ascii_digit());
            numbered.then_some((id.to_string(), expired.parse().ok()?))
        })
        .collect::<Option<_>>()?;
    Some(Artifacts { total, runs })
}

fn run_of(repo: &str, id: &str, gh: Gh) -> Result<String> {
    gh(&[
        "api",
        &format!("repos/{repo}/actions/runs/{id}"),
        "--jq",
        RUN,
    ])
}

fn parse_run(answer: &str) -> Option<Run> {
    let fields: Vec<&str> = answer.trim_end_matches(['\r', '\n']).split('\t').collect();
    let [
        status,
        conclusion,
        event,
        branch,
        repository,
        path,
        attempt,
        sha,
    ] = fields[..]
    else {
        return None;
    };
    Some(Run {
        status: status.into(),
        conclusion: conclusion.into(),
        event: event.into(),
        branch: branch.into(),
        repository: repository.into(),
        path: path.into(),
        attempt: attempt.into(),
        sha: sha.into(),
    })
}

fn commit_holds_tree(repo: &str, sha: &str, tree: &str, gh: Gh) -> Result<bool> {
    if !is_object_id(sha) {
        return Err(format!("GitHub named a run's commit {sha:?}."));
    }
    let held = gh(&[
        "api",
        &format!("repos/{repo}/git/commits/{sha}"),
        "--jq",
        ".tree.sha",
    ])?;
    Ok(held.trim() == tree)
}

fn tested_by(repo: &str, tree: &str, gh: Gh) -> Result<Option<String>> {
    let mut passed_but_for_macos = None;
    for (id, expired) in artifacts_of(repo, tree, gh)?.runs {
        if expired {
            continue;
        }
        let answer = run_of(repo, &id, gh)?;
        if !queue_run_passed(repo, &answer) {
            continue;
        }
        let holds = |run: Run| commit_holds_tree(repo, &run.sha, tree, gh);
        if !parse_run(&answer).map(holds).transpose()?.unwrap_or(false) {
            continue;
        }
        let jobs = gh(&[
            "api",
            &format!("repos/{repo}/actions/runs/{id}/jobs?per_page=100"),
            "--jq",
            JOBS,
        ])?;
        if every_retested_job_passed(&jobs) {
            return Ok(Some(id));
        }
        if every_retested_job_but_macos_passed(&jobs) {
            passed_but_for_macos.get_or_insert(id);
        }
    }
    if passed_but_for_macos.is_some() {
        let macos = macos_jobs_passed(repo, tree, gh)?;
        if MACOS_JOBS.iter().any(|(_, job)| !macos.contains(job)) {
            return Ok(None);
        }
    }
    Ok(passed_but_for_macos)
}

fn macos_jobs_passed(repo: &str, tree: &str, gh: Gh) -> Result<Vec<&'static str>> {
    let artifacts = artifacts_of(repo, tree, gh)?;
    if artifacts.total != artifacts.runs.len() {
        return Err(format!("too many runs name tree {tree} to read them all."));
    }
    let mut passed = Vec::new();
    for (id, expired) in artifacts.runs {
        if expired {
            return Err(format!("run {id} tested tree {tree} too long ago."));
        }
        let answer = run_of(repo, &id, gh)?;
        let run = parse_run(&answer)
            .ok_or_else(|| format!("GitHub described run {id} as {answer:?}."))?;
        if !run.is_the_queues(repo) {
            continue;
        }
        if run.status != "completed" || run.attempt != "1" {
            return Err(format!(
                "run {id} of tree {tree} is {} on attempt {}.",
                run.status, run.attempt
            ));
        }
        if !commit_holds_tree(repo, &run.sha, tree, gh)? {
            return Err(format!("run {id} names tree {tree} but tested another."));
        }
        let jobs = attempt_jobs(repo, &id, &run.attempt, gh)?;
        let failure = match run.conclusion.as_str() {
            "success" => None,
            "failure" => failed_for_more_than_a_runner(&jobs, &|_| Ok(true))?,
            other => Some(format!("it ended {other:?}.")),
        };
        if let Some(reason) = failure {
            return Err(format!("run {id} failed on tree {tree}: {reason}"));
        }
        passed.extend(MACOS_JOBS.iter().map(|(_, job)| *job).filter(|job| {
            jobs.iter()
                .any(|ran| ran.name == *job && ran.conclusion == "success")
        }));
    }
    Ok(passed)
}

fn queue_run_passed(repo: &str, answer: &str) -> bool {
    parse_run(answer).is_some_and(|run| {
        run.status == "completed" && run.conclusion == "success" && run.is_the_queues(repo)
    })
}

fn every_retested_job_but_macos_passed(jobs: &str) -> bool {
    RETESTED_JOBS
        .iter()
        .filter(|job| MACOS_JOBS.iter().all(|(_, macos)| macos != *job))
        .all(|job| job_passed(jobs, job))
}

fn every_retested_job_passed(jobs: &str) -> bool {
    RETESTED_JOBS.iter().all(|job| job_passed(jobs, job))
}

fn job_passed(jobs: &str, job: &str) -> bool {
    let mut conclusions = jobs
        .lines()
        .filter_map(|line| line.trim_end_matches('\r').split_once('\t'))
        .filter(|(name, _)| *name == job)
        .map(|(_, conclusion)| conclusion)
        .peekable();
    conclusions.peek().is_some() && conclusions.all(|conclusion| conclusion == "success")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::scratch_repository::Repository;

    const REPO: &str = "owner/kchess";

    const TREE: &str = "0123456789abcdef0123456789abcdef01234567";

    const COMMIT: &str = "89abcdef0123456789abcdef0123456789abcdef";

    fn queue_run() -> String {
        format!(
            "completed\tsuccess\tpull_request\tmergify/merge-queue/12cd2e4e55\t{REPO}\t{CI_WORKFLOW}\t1\t{COMMIT}\n"
        )
    }

    fn jobs_with(changed: &[(&str, Option<&str>)]) -> String {
        let mut lines = vec![
            "changes\tsuccess".to_string(),
            "package\tskipped".to_string(),
        ];
        for job in RETESTED_JOBS {
            match changed.iter().find(|(name, _)| *name == job) {
                Some((_, None)) => {}
                Some((_, Some(conclusion))) => lines.push(format!("{job}\t{conclusion}")),
                None => lines.push(format!("{job}\tsuccess")),
            }
        }
        lines.join("\n")
    }

    #[test]
    fn a_passed_queue_run_of_this_repository_counts() {
        assert!(queue_run_passed(REPO, &queue_run()));
        assert!(every_retested_job_passed(&jobs_with(&[])));
    }

    #[test]
    fn a_run_outside_the_queue_does_not_count() {
        let run = queue_run().replace("mergify/merge-queue/12cd2e4e55", "claude/a-branch");
        assert!(!queue_run_passed(REPO, &run));
        let run = queue_run().replace("pull_request", "push");
        assert!(!queue_run_passed(REPO, &run));
        let run = queue_run().replace(CI_WORKFLOW, ".github/workflows/stress.yml");
        assert!(!queue_run_passed(REPO, &run));
    }

    #[test]
    fn a_forks_run_does_not_count() {
        let run = queue_run().replace(REPO, "someone/kchess");
        assert!(!queue_run_passed(REPO, &run));
    }

    #[test]
    fn a_run_that_did_not_pass_does_not_count() {
        for (from, to) in [
            ("completed\tsuccess", "completed\tfailure"),
            ("completed\tsuccess", "completed\tcancelled"),
            ("completed\tsuccess", "in_progress\t"),
        ] {
            assert!(!queue_run_passed(REPO, &queue_run().replace(from, to)));
        }
        assert!(!queue_run_passed(REPO, ""));
    }

    #[test]
    fn a_job_that_did_not_run_and_pass_does_not_count() {
        for job in RETESTED_JOBS {
            assert!(
                !every_retested_job_passed(&jobs_with(&[(job, None)])),
                "{job}"
            );
            for conclusion in ["skipped", "failure", "cancelled", ""] {
                assert!(
                    !every_retested_job_passed(&jobs_with(&[(job, Some(conclusion))])),
                    "{job} {conclusion}"
                );
            }
        }
    }

    #[test]
    fn the_tree_is_looked_up_by_its_artifact_and_its_run_is_checked() {
        let asked = std::cell::RefCell::new(Vec::new());
        let gh = |args: &[&str]| {
            asked.borrow_mut().push(args[1].to_string());
            Ok(match args[1] {
                path if path.contains("/artifacts?") => "2\n7\tfalse\n8\tfalse\n".to_string(),
                "repos/owner/kchess/actions/runs/7" => queue_run().replace("success", "failure"),
                "repos/owner/kchess/actions/runs/8" => queue_run(),
                "repos/owner/kchess/actions/runs/8/jobs?per_page=100" => jobs_with(&[]),
                path if path.ends_with(&format!("/git/commits/{COMMIT}")) => format!("{TREE}\n"),
                other => return Err(format!("unexpected {other}")),
            })
        };
        assert_eq!(tested_by(REPO, TREE, &gh), Ok(Some("8".to_string())));
        assert_eq!(
            asked.borrow()[0],
            format!("repos/{REPO}/actions/artifacts?name=tested-tree-{TREE}&per_page=100")
        );
        let none = |args: &[&str]| {
            if args[1].contains("/artifacts?") {
                Ok("0\n".to_string())
            } else {
                Err("asked about a run".to_string())
            }
        };
        assert_eq!(tested_by(REPO, TREE, &none), Ok(None));
        let down = |_: &[&str]| Err("GitHub is down".to_string());
        assert!(tested_by(REPO, TREE, &down).is_err());
    }

    const RUST: (&str, &str) = ("crates/kchess-core/src/lib.rs", "pub fn later() {}\n");

    const DOCUMENT: (&str, &str) = ("docs/later.md", "Later.\n");

    struct Main {
        origin: Repository,
        checkout: tempfile::TempDir,
    }

    impl Main {
        fn pushed(later: &[&[(&str, &str)]]) -> Self {
            let origin = Repository::new(&[("README.md", "KChess\n")]);
            origin.commit(&[("crates/kchess-core/src/lib.rs", "")]);
            let checkout = tempfile::tempdir().unwrap();
            let from = origin.path().to_str().unwrap();
            git(checkout.path(), &["clone", "--quiet", from, "."], &[0]).unwrap();
            for files in later {
                origin.commit(files);
            }
            Self { origin, checkout }
        }

        fn superseded_when_tested(&self, tested: &str) -> bool {
            let tree = self
                .origin
                .git(&["rev-parse", &format!("{tested}^{{tree}}")]);
            let gh = |args: &[&str]| {
                Ok(match args[1] {
                    path if path.contains(&format!("tested-tree-{tree}&")) => {
                        "1\n8\tfalse\n".to_string()
                    }
                    path if path.contains("/artifacts?") => "0\n".to_string(),
                    path if path.contains("/git/commits/") => format!("{tree}\n"),
                    path if path.ends_with("/runs/8") => queue_run(),
                    _ => jobs_with(&[]),
                })
            };
            superseded(self.checkout.path(), REPO, "1", &gh)
        }
    }

    #[test]
    fn an_earlier_push_of_a_batch_is_superseded_by_the_tested_tip() {
        assert!(Main::pushed(&[&[RUST]]).superseded_when_tested("main"));
        assert!(Main::pushed(&[&[DOCUMENT], &[RUST]]).superseded_when_tested("main"));
    }

    #[test]
    fn the_tip_of_main_is_not_superseded() {
        assert!(!Main::pushed(&[]).superseded_when_tested("main"));
    }

    #[test]
    fn a_commit_the_tip_does_not_hold_is_not_superseded() {
        let main = Main::pushed(&[]);
        main.origin
            .git(&["checkout", "--quiet", "-B", "main", "HEAD^"]);
        main.origin.commit(&[RUST]);
        assert!(!main.superseded_when_tested("main"));
    }

    #[test]
    fn an_untested_tip_supersedes_nothing() {
        let main = Main::pushed(&[&[RUST], &[("crates/kchess-core/src/more.rs", "")]]);
        assert!(!main.superseded_when_tested("main^"));
    }

    #[test]
    fn a_tip_that_changes_only_documents_supersedes_nothing() {
        let main = Main::pushed(&[&[RUST], &[DOCUMENT]]);
        assert!(!main.superseded_when_tested("main"));
    }

    #[test]
    fn a_run_started_again_is_not_superseded() {
        let main = Main::pushed(&[&[RUST]]);
        let unasked = |_: &[&str]| panic!("asked GitHub");
        for attempt in ["2", ""] {
            assert!(!superseded(main.checkout.path(), REPO, attempt, &unasked));
        }
    }

    #[test]
    fn a_question_that_fails_supersedes_nothing() {
        let main = Main::pushed(&[&[RUST]]);
        let asked = std::cell::Cell::new(false);
        let down = |_: &[&str]| {
            asked.set(true);
            Err("GitHub is down".to_string())
        };
        assert!(!superseded(main.checkout.path(), REPO, "1", &down));
        assert!(asked.get());
        let gone = main.checkout.path().join("gone");
        git(
            main.checkout.path(),
            &["remote", "set-url", "origin", gone.to_str().unwrap()],
            &[0],
        )
        .unwrap();
        assert!(!main.superseded_when_tested("main"));
    }

    const GPUI: &str = "gpui (macos-latest)";

    const HEADLESS: &str = "headless (macos-latest)";

    const NEVER_STARTED: &str = "cancelled\t\t0";

    #[derive(Clone)]
    struct Recorded {
        id: u32,
        run: String,
        tree: &'static str,
        jobs: Vec<(&'static str, &'static str)>,
    }

    impl Recorded {
        fn new(id: u32, conclusion: &str, changed: &[(&'static str, &'static str)]) -> Self {
            let mut jobs = vec![("changes", "success\tx\t9"), ("package", "skipped\t\t0")];
            for job in RETESTED_JOBS {
                let ended = changed.iter().find(|(name, _)| *name == job);
                jobs.push((job, ended.map_or("success\tx\t9", |(_, ended)| ended)));
            }
            if conclusion == "failure" {
                jobs.push(("ci-passed", "failure\tx\t3"));
            }
            jobs.retain(|(_, ended)| !ended.is_empty());
            Self {
                id,
                run: queue_run().replace("success", conclusion),
                tree: TREE,
                jobs,
            }
        }

        fn wanting_a_runner(id: u32, job: &'static str) -> Self {
            Self::new(id, "failure", &[(job, NEVER_STARTED)])
        }

        fn described(mut self, from: &str, to: &str) -> Self {
            assert!(self.run.contains(from));
            self.run = self.run.replace(from, to);
            self
        }
    }

    fn listing(runs: &[Recorded]) -> String {
        let lines: String = runs
            .iter()
            .map(|run| format!("{}\tfalse\n", run.id))
            .collect();
        format!("{}\n{lines}", runs.len())
    }

    fn github(listing: &str, runs: &[Recorded], path: &str) -> Result<String> {
        if path.contains("/actions/artifacts?") {
            return Ok(listing.to_string());
        }
        if let Some(sha) = path.strip_prefix("repos/owner/kchess/git/commits/") {
            let id: u32 = sha.trim_start_matches('0').parse().unwrap();
            let run = runs.iter().find(|run| run.id == id).unwrap();
            return Ok(format!("{}\n", run.tree));
        }
        let rest = path
            .strip_prefix("repos/owner/kchess/actions/runs/")
            .unwrap();
        let (id, asked) = rest.split_once('/').unwrap_or((rest, ""));
        let run = runs.iter().find(|run| run.id.to_string() == id).unwrap();
        Ok(match asked {
            "" => run.run.replace(COMMIT, &format!("{:0>40}", run.id)),
            "jobs?per_page=100" => run
                .jobs
                .iter()
                .map(|(name, ended)| format!("{name}\t{}\n", ended.split('\t').next().unwrap()))
                .collect(),
            "attempts/1/jobs?per_page=100" => run
                .jobs
                .iter()
                .map(|(name, ended)| format!("5\t{name}\t{ended}\n"))
                .collect(),
            other => return Err(format!("unexpected {other}")),
        })
    }

    fn path_of<'a>(args: &[&'a str]) -> &'a str {
        args.iter().find(|arg| arg.starts_with("repos/")).unwrap()
    }

    fn macos_passed_in(runs: &[Recorded]) -> Result<Vec<&'static str>> {
        let listing = listing(runs);
        macos_jobs_passed(REPO, TREE, &|args| github(&listing, runs, path_of(args)))
    }

    fn main_tested_by(runs: &[Recorded]) -> Result<Option<String>> {
        let listing = listing(runs);
        tested_by(REPO, TREE, &|args| github(&listing, runs, path_of(args)))
    }

    #[test]
    fn a_macos_job_that_passed_beside_one_without_a_runner_is_not_run_again() {
        let runs = [Recorded::wanting_a_runner(7, HEADLESS)];
        assert_eq!(macos_passed_in(&runs), Ok(vec![GPUI]));
        let runs = [Recorded::wanting_a_runner(7, GPUI)];
        assert_eq!(macos_passed_in(&runs), Ok(vec![HEADLESS]));
        let neither = [(GPUI, NEVER_STARTED), (HEADLESS, NEVER_STARTED)];
        assert_eq!(
            macos_passed_in(&[Recorded::new(7, "failure", &neither)]),
            Ok(vec![])
        );
        assert_eq!(macos_passed_in(&[]), Ok(vec![]));
    }

    #[test]
    fn the_macos_passes_of_every_run_of_the_tree_count() {
        let latest_left_gpui_out =
            Recorded::new(9, "failure", &[(GPUI, ""), (HEADLESS, NEVER_STARTED)]);
        let runs = [
            latest_left_gpui_out,
            Recorded::wanting_a_runner(7, HEADLESS),
        ];
        assert_eq!(macos_passed_in(&runs), Ok(vec![GPUI]));
        let runs = [
            Recorded::wanting_a_runner(9, GPUI),
            Recorded::wanting_a_runner(7, HEADLESS),
        ];
        assert_eq!(macos_passed_in(&runs), Ok(vec![HEADLESS, GPUI]));
    }

    #[test]
    fn any_real_failure_on_the_tree_runs_every_macos_job() {
        let passed = Recorded::wanting_a_runner(7, HEADLESS);
        for job in RETESTED_JOBS {
            for ended in [
                "failure\tx\t9",
                "timed_out\tx\t9",
                "cancelled\tx\t9",
                "cancelled\tx\t0",
                "cancelled\t\t2",
                "\t\t0",
            ] {
                let failed = Recorded::new(8, "failure", &[(job, ended)]);
                for runs in [
                    [failed.clone(), passed.clone()],
                    [passed.clone(), failed.clone()],
                ] {
                    assert!(macos_passed_in(&runs).is_err(), "{job} {ended:?}");
                }
            }
        }
        let only_the_summary = Recorded::new(8, "failure", &[]);
        assert!(macos_passed_in(&[only_the_summary]).is_err());
    }

    #[test]
    fn an_artifact_naming_a_tree_its_run_did_not_test_counts_for_nothing() {
        let mut forged = Recorded::wanting_a_runner(7, HEADLESS);
        forged.tree = COMMIT;
        assert!(macos_passed_in(&[forged]).is_err());
        let mut forged = Recorded::new(7, "success", &[]);
        forged.tree = COMMIT;
        assert_eq!(main_tested_by(&[forged]), Ok(None));
    }

    #[test]
    fn a_macos_pass_outside_this_repositorys_queue_does_not_count() {
        for (from, to) in [
            ("mergify/merge-queue/12cd2e4e55", "claude/a-branch"),
            ("pull_request", "push"),
            (CI_WORKFLOW, ".github/workflows/stress.yml"),
            (REPO, "someone/kchess"),
        ] {
            let run = Recorded::wanting_a_runner(7, HEADLESS).described(from, to);
            assert_eq!(macos_passed_in(&[run]), Ok(vec![]), "{to}");
        }
    }

    #[test]
    fn a_run_that_has_not_ended_plainly_runs_every_macos_job() {
        for (from, to) in [
            ("completed\tfailure", "in_progress\t"),
            ("completed\tfailure", "completed\tcancelled"),
            ("\t1\t", "\t2\t"),
            ("\t1\t", "\t"),
        ] {
            let unclear = Recorded::wanting_a_runner(8, HEADLESS).described(from, to);
            let runs = [unclear, Recorded::wanting_a_runner(7, HEADLESS)];
            assert!(macos_passed_in(&runs).is_err(), "{to:?}");
        }
    }

    #[test]
    fn a_list_of_runs_that_is_not_whole_runs_every_macos_job() {
        let runs = [Recorded::wanting_a_runner(7, HEADLESS)];
        for listing in ["1\n7\ttrue\n", "2\n7\tfalse\n", "1\n7\n", "x\n", ""] {
            let gh = |args: &[&str]| github(listing, &runs, path_of(args));
            assert!(macos_jobs_passed(REPO, TREE, &gh).is_err(), "{listing:?}");
        }
    }

    #[test]
    fn github_failing_at_any_question_runs_every_macos_job() {
        let runs = [
            Recorded::wanting_a_runner(9, GPUI),
            Recorded::wanting_a_runner(7, HEADLESS),
        ];
        let listing = listing(&runs);
        for failing in 0..7 {
            let asked = std::cell::Cell::new(0);
            let gh = |args: &[&str]| {
                let question = asked.replace(asked.get() + 1);
                if question == failing {
                    return Err("GitHub is down".to_string());
                }
                github(&listing, &runs, path_of(args))
            };
            assert!(macos_jobs_passed(REPO, TREE, &gh).is_err(), "{failing}");
            assert_eq!(asked.get(), failing + 1);
        }
    }

    #[test]
    fn main_counts_the_macos_jobs_its_queue_run_left_out() {
        let earlier = Recorded::wanting_a_runner(7, HEADLESS);
        let landed = Recorded::new(9, "success", &[(GPUI, "")]);
        assert_eq!(
            main_tested_by(&[landed.clone(), earlier.clone()]),
            Ok(Some("9".to_string()))
        );
        assert_eq!(main_tested_by(std::slice::from_ref(&landed)), Ok(None));
        let failed = Recorded::new(8, "failure", &[(GPUI, "failure\tx\t9")]);
        assert!(main_tested_by(&[landed, failed, earlier.clone()]).is_err());
        for elsewhere in [
            "gpui (windows-latest)",
            "gpui (ubuntu-latest)",
            "headless (windows-latest)",
        ] {
            let run = Recorded::new(9, "success", &[(elsewhere, "")]);
            assert_eq!(main_tested_by(&[run, earlier.clone()]), Ok(None));
        }
        assert_eq!(
            main_tested_by(&[
                Recorded::wanting_a_runner(9, GPUI),
                Recorded::wanting_a_runner(7, HEADLESS)
            ]),
            Ok(None)
        );
    }

    #[test]
    fn the_macos_jobs_are_among_the_retested_ones() {
        let macos: Vec<&str> = RETESTED_JOBS
            .into_iter()
            .filter(|job| job.contains("macos"))
            .collect();
        assert_eq!(MACOS_JOBS.map(|(_, job)| job).to_vec(), macos);
    }

    #[test]
    fn only_a_tree_id_is_looked_up() {
        assert!(is_object_id(TREE));
        assert!(is_object_id(&TREE.repeat(2)[..64]));
        for text in ["", "main", &TREE[..39], &format!("{}&x=1", &TREE[..36])] {
            assert!(!is_object_id(text), "{text}");
        }
    }

    #[test]
    fn the_retested_jobs_are_cis_app_and_headless_jobs() {
        let text = std::fs::read_to_string(crate::util::root().join(CI_WORKFLOW)).unwrap();
        let workflow = &yaml_rust2::YamlLoader::load_from_str(&text).unwrap()[0];
        let mut jobs: Vec<String> = ["gpui", "headless"]
            .iter()
            .flat_map(|job| {
                workflow["jobs"][*job]["strategy"]["matrix"]["os"]
                    .as_vec()
                    .unwrap()
                    .iter()
                    .map(move |os| format!("{job} ({})", os.as_str().unwrap()))
            })
            .collect();
        jobs.sort();
        let mut listed: Vec<String> = RETESTED_JOBS.iter().map(|job| job.to_string()).collect();
        listed.sort();
        assert_eq!(jobs, listed);
    }
}
