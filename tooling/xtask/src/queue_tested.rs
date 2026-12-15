use crate::runner_retry::Gh;
use crate::util::{Result, output, repository, say};

pub const ARTIFACT_PREFIX: &str = "tested-tree-";

const QUEUE_BRANCH: &str = "mergify/merge-queue/";

const CI_WORKFLOW: &str = ".github/workflows/ci.yml";

const RETESTED_JOBS: [&str; 5] = [
    "gpui (macos-latest)",
    "gpui (windows-latest)",
    "gpui (ubuntu-latest)",
    "headless (windows-latest)",
    "headless (macos-latest)",
];

const ARTIFACT_RUNS: &str = ".artifacts[] | select(.expired == false) | .workflow_run.id";

const RUN: &str = r#"[.status, (.conclusion // ""), .event, .head_branch, (.head_repository.full_name // ""), .path] | @tsv"#;

const JOBS: &str = r#".jobs[] | [.name, (.conclusion // "")] | @tsv"#;

pub fn run(args: &[String]) -> Result {
    let [tree] = args else {
        return Err("queue-tested needs the tree to look for.".into());
    };
    if !is_tree(tree) {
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
    Ok(())
}

fn is_tree(text: &str) -> bool {
    matches!(text.len(), 40 | 64) && text.bytes().all(|byte| byte.is_ascii_hexdigit())
}

fn tested_by(repo: &str, tree: &str, gh: Gh) -> Result<Option<String>> {
    let runs = gh(&[
        "api",
        &format!("repos/{repo}/actions/artifacts?name={ARTIFACT_PREFIX}{tree}&per_page=20"),
        "--jq",
        ARTIFACT_RUNS,
    ])?;
    for id in runs.lines().map(str::trim) {
        if id.is_empty() || !id.bytes().all(|byte| byte.is_ascii_digit()) {
            continue;
        }
        let run = gh(&[
            "api",
            &format!("repos/{repo}/actions/runs/{id}"),
            "--jq",
            RUN,
        ])?;
        if !queue_run_passed(repo, &run) {
            continue;
        }
        let jobs = gh(&[
            "api",
            &format!("repos/{repo}/actions/runs/{id}/jobs?per_page=100"),
            "--jq",
            JOBS,
        ])?;
        if every_retested_job_passed(&jobs) {
            return Ok(Some(id.to_string()));
        }
    }
    Ok(None)
}

fn queue_run_passed(repo: &str, run: &str) -> bool {
    let fields: Vec<&str> = run.trim_end_matches(['\r', '\n']).split('\t').collect();
    let [status, conclusion, event, branch, repository, path] = fields.as_slice() else {
        return false;
    };
    *status == "completed"
        && *conclusion == "success"
        && *event == "pull_request"
        && branch.starts_with(QUEUE_BRANCH)
        && *repository == repo
        && *path == CI_WORKFLOW
}

fn every_retested_job_passed(jobs: &str) -> bool {
    RETESTED_JOBS.iter().all(|job| {
        let mut conclusions = jobs
            .lines()
            .filter_map(|line| line.trim_end_matches('\r').split_once('\t'))
            .filter(|(name, _)| name == job)
            .map(|(_, conclusion)| conclusion)
            .peekable();
        conclusions.peek().is_some() && conclusions.all(|conclusion| conclusion == "success")
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const REPO: &str = "owner/kchess";

    const TREE: &str = "0123456789abcdef0123456789abcdef01234567";

    fn queue_run() -> String {
        format!(
            "completed\tsuccess\tpull_request\tmergify/merge-queue/12cd2e4e55\t{REPO}\t{CI_WORKFLOW}\n"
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
                path if path.contains("/artifacts?") => "7\n8\n".to_string(),
                "repos/owner/kchess/actions/runs/7" => queue_run().replace("success", "failure"),
                "repos/owner/kchess/actions/runs/8" => queue_run(),
                "repos/owner/kchess/actions/runs/8/jobs?per_page=100" => jobs_with(&[]),
                other => return Err(format!("unexpected {other}")),
            })
        };
        assert_eq!(tested_by(REPO, TREE, &gh), Ok(Some("8".to_string())));
        assert_eq!(
            asked.borrow()[0],
            format!("repos/{REPO}/actions/artifacts?name=tested-tree-{TREE}&per_page=20")
        );
        let none = |args: &[&str]| {
            if args[1].contains("/artifacts?") {
                Ok(String::new())
            } else {
                Err("asked about a run".to_string())
            }
        };
        assert_eq!(tested_by(REPO, TREE, &none), Ok(None));
        let down = |_: &[&str]| Err("GitHub is down".to_string());
        assert!(tested_by(REPO, TREE, &down).is_err());
    }

    #[test]
    fn only_a_tree_id_is_looked_up() {
        assert!(is_tree(TREE));
        assert!(is_tree(&TREE.repeat(2)[..64]));
        for text in ["", "main", &TREE[..39], &format!("{}&x=1", &TREE[..36])] {
            assert!(!is_tree(text), "{text}");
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
