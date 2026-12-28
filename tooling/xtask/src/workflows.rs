#[cfg(unix)]
use crate::scratch_repository::Repository;

fn bash_steps(text: &str) -> Vec<(usize, String)> {
    let may_run_on_windows = text.contains("windows");
    let lines: Vec<&str> = text.lines().collect();
    let indent = |line: &str| line.len() - line.trim_start().len();
    let mut found = Vec::new();
    let mut start = 0;
    while start < lines.len() {
        let line = lines[start];
        if !line.trim_start().starts_with("- ") {
            start += 1;
            continue;
        }
        let item = indent(line);
        let end = (start + 1..lines.len())
            .find(|&n| {
                let next = lines[n];
                !next.trim().is_empty()
                    && (indent(next) < item
                        || (indent(next) == item && next.trim_start().starts_with("- ")))
            })
            .unwrap_or(lines.len());
        let step = &lines[start..end];
        let key = |name: &str| {
            step.iter().position(|line| {
                let trimmed = line.trim_start().trim_start_matches("- ");
                trimmed.starts_with(&format!("{name}:"))
            })
        };
        let shell = key("shell").map(|n| step[n].split(':').nth(1).unwrap_or("").trim());
        let runs_on_bash = match shell {
            Some(shell) => shell == "bash",
            None => !may_run_on_windows,
        };
        if let Some(run) = key("run")
            && runs_on_bash
        {
            let head = step[run]
                .split_once("run:")
                .map(|(_, rest)| rest.trim())
                .unwrap_or("");
            let script = if head == "|" || head == ">" {
                let base = indent(step[run]);
                step[run + 1..]
                    .iter()
                    .take_while(|line| line.trim().is_empty() || indent(line) > base)
                    .map(|line| line.get(base + 2..).unwrap_or("").to_string())
                    .collect::<Vec<_>>()
                    .join("\n")
            } else {
                head.to_string()
            };
            found.push((start + run + 1, script));
        }
        start += 1;
    }
    found
}

fn parse(text: &str) -> yaml_rust2::Yaml {
    yaml_rust2::YamlLoader::load_from_str(text)
        .unwrap()
        .remove(0)
}

fn workflow(name: &str) -> yaml_rust2::Yaml {
    let path = crate::util::root().join(".github/workflows").join(name);
    parse(&std::fs::read_to_string(path).unwrap())
}

fn workflow_files() -> Vec<std::path::PathBuf> {
    let github = crate::util::root().join(".github");
    let mut files: Vec<std::path::PathBuf> = std::fs::read_dir(github.join("workflows"))
        .unwrap()
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| path.extension().is_some_and(|ext| ext == "yml"))
        .collect();
    files.extend(
        std::fs::read_dir(github.join("actions"))
            .unwrap()
            .flatten()
            .map(|entry| entry.path().join("action.yml"))
            .filter(|path| path.is_file()),
    );
    files
}

#[test]
fn every_app_test_a_workflow_names_exists() {
    let source = crate::util::root().join("apps/gpui/src");
    let mut named = 0;
    for file in workflow_files() {
        let text = std::fs::read_to_string(&file).unwrap();
        for path in text
            .split(|c: char| !(c.is_ascii_alphanumeric() || c == '_' || c == ':'))
            .filter(|word| word.starts_with("e2e::"))
        {
            let (module, test) = path.rsplit_once("::").unwrap();
            let module = source.join(module.replace("::", "/"));
            let defined = [module.with_extension("rs"), module.join("mod.rs")]
                .iter()
                .filter_map(|file| std::fs::read_to_string(file).ok())
                .any(|code| code.contains(&format!("fn {test}(")));
            assert!(
                defined,
                "{} names the test {path}, which is not there, so its step runs nothing: \
                 name the test where it is now.",
                file.display()
            );
            named += 1;
        }
    }
    assert!(named > 0, "no workflow names an app test");
}

#[cfg(unix)]
#[test]
fn every_workflow_step_parses_in_bash() {
    let mut checked = 0;
    for path in workflow_files() {
        let text = std::fs::read_to_string(&path).unwrap();
        for (line, script) in bash_steps(&text) {
            let mut bash = std::process::Command::new("bash")
                .arg("-n")
                .stdin(std::process::Stdio::piped())
                .stderr(std::process::Stdio::piped())
                .spawn()
                .unwrap();
            use std::io::Write as _;
            bash.stdin
                .take()
                .unwrap()
                .write_all(script.as_bytes())
                .unwrap();
            let out = bash.wait_with_output().unwrap();
            assert!(
                out.status.success(),
                "{}:{line} does not parse in bash: {}",
                path.display(),
                String::from_utf8_lossy(&out.stderr)
            );
            checked += 1;
        }
    }
    assert!(checked > 20, "only {checked} steps found");
}

#[test]
fn every_workflow_is_valid_yaml() {
    let mut checked = 0;
    for path in workflow_files() {
        let text = std::fs::read_to_string(&path).unwrap();
        let docs = yaml_rust2::YamlLoader::load_from_str(&text)
            .unwrap_or_else(|error| panic!("{} is not valid YAML: {error}", path.display()));
        assert_eq!(docs.len(), 1, "{} is not one YAML document", path.display());
        checked += 1;
    }
    assert!(checked > 5, "only {checked} workflows found");
}

const NOT_EMPTY: &[&str] = &[
    "env",
    "with",
    "jobs",
    "steps",
    "permissions",
    "defaults",
    "outputs",
    "inputs",
    "secrets",
    "strategy",
    "matrix",
    "services",
    "concurrency",
    "runs",
];

fn empty_sections(yaml: &yaml_rust2::Yaml, path: &str) -> Vec<String> {
    use yaml_rust2::Yaml;
    match yaml {
        Yaml::Hash(map) => map
            .iter()
            .flat_map(|(key, value)| {
                let key = key.as_str().unwrap_or_default();
                let here = format!("{path}.{key}");
                let empty = matches!(value, Yaml::Null) && NOT_EMPTY.contains(&key);
                empty
                    .then(|| here.clone())
                    .into_iter()
                    .chain(empty_sections(value, &here))
            })
            .collect(),
        Yaml::Array(items) => items
            .iter()
            .enumerate()
            .flat_map(|(index, item)| empty_sections(item, &format!("{path}[{index}]")))
            .collect(),
        _ => Vec::new(),
    }
}

#[test]
fn no_workflow_leaves_a_section_empty() {
    let broken = parse(
        "on:
  workflow_dispatch:
env:
jobs:
  a:
    steps:
      - uses: x
        with:
",
    );
    assert_eq!(
        empty_sections(&broken, ""),
        [".env", ".jobs.a.steps[0].with"],
        "an empty `workflow_dispatch:` is how GitHub spells a trigger without inputs"
    );
    for path in workflow_files() {
        let workflow = parse(&std::fs::read_to_string(&path).unwrap());
        let empty = empty_sections(&workflow, "");
        assert!(
            empty.is_empty(),
            "{} leaves {empty:?} empty",
            path.display()
        );
    }
}

fn jobs_without_a_time_limit(workflow: &yaml_rust2::Yaml) -> Vec<String> {
    use yaml_rust2::Yaml;
    let Some(jobs) = workflow["jobs"].as_hash() else {
        return Vec::new();
    };
    jobs.iter()
        .filter(|(_, job)| job["uses"].is_badvalue())
        .filter(|(_, job)| match &job["timeout-minutes"] {
            Yaml::Integer(minutes) => *minutes <= 0,
            Yaml::Real(minutes) => minutes.parse::<f64>().is_ok_and(|minutes| minutes <= 0.0),
            Yaml::String(expression) => !expression.trim_start().starts_with("${{"),
            _ => true,
        })
        .map(|(name, _)| name.as_str().unwrap_or_default().to_string())
        .collect()
}

#[test]
fn every_job_has_a_time_limit() {
    let sample = parse(
        "jobs:
  limited:
    runs-on: x
    timeout-minutes: 10
  computed:
    runs-on: x
    timeout-minutes: ${{ inputs.minutes }}
  unlimited:
    runs-on: x
  zero:
    runs-on: x
    timeout-minutes: 0
  reusable:
    uses: ./.github/workflows/other.yml
",
    );
    assert_eq!(jobs_without_a_time_limit(&sample), ["unlimited", "zero"]);
    let workflows = crate::util::root().join(".github/workflows");
    let mut checked = 0;
    for path in workflow_files()
        .into_iter()
        .filter(|path| path.starts_with(&workflows))
    {
        let workflow = parse(&std::fs::read_to_string(&path).unwrap());
        let unlimited = jobs_without_a_time_limit(&workflow);
        assert!(
            unlimited.is_empty(),
            "{} has jobs without `timeout-minutes`: {unlimited:?}; give each about twice its \
             slowest green run",
            path.display()
        );
        checked += workflow["jobs"].as_hash().map_or(0, |jobs| jobs.len());
    }
    assert!(checked > 30, "only {checked} jobs found");
}

const RUST_CACHE_ACTION: &str = "./.github/actions/rust-cache";

fn rust_caches<'a>(yaml: &'a yaml_rust2::Yaml, path: &str) -> Vec<(String, &'a yaml_rust2::Yaml)> {
    use yaml_rust2::Yaml;
    match yaml {
        Yaml::Hash(map) => {
            let mut found = Vec::new();
            if yaml["uses"].as_str().is_some_and(|uses| {
                uses.starts_with("Swatinem/rust-cache@") || uses == RUST_CACHE_ACTION
            }) {
                found.push((path.to_string(), yaml));
            }
            found.extend(map.iter().flat_map(|(key, value)| {
                rust_caches(
                    value,
                    &format!("{path}.{}", key.as_str().unwrap_or_default()),
                )
            }));
            found
        }
        Yaml::Array(items) => items
            .iter()
            .enumerate()
            .flat_map(|(index, item)| rust_caches(item, &format!("{path}[{index}]")))
            .collect(),
        _ => Vec::new(),
    }
}

fn caches_saved_from_any_branch(yaml: &yaml_rust2::Yaml, path: &str) -> Vec<String> {
    use yaml_rust2::Yaml;
    rust_caches(yaml, path)
        .into_iter()
        .filter(|(_, step)| !match &step["with"]["save-if"] {
            Yaml::Boolean(save) => !save,
            Yaml::String(condition) => {
                condition == "false"
                    || condition.contains("refs/heads/main")
                    || condition == "${{ inputs.save-if }}"
            }
            _ => false,
        })
        .map(|(path, _)| path)
        .collect()
}

fn caches_not_keyed_by_the_build(
    yaml: &yaml_rust2::Yaml,
    path: &str,
    in_action: bool,
) -> Vec<String> {
    rust_caches(yaml, path)
        .into_iter()
        .filter(|(_, step)| {
            let with = &step["with"];
            let direct = step["uses"]
                .as_str()
                .is_some_and(|uses| uses.starts_with("Swatinem/"))
                && !in_action;
            let unhashed = !with["add-rust-environment-hash-key"].is_badvalue();
            let ignored_key = !with["shared-key"].is_badvalue() && !with["key"].is_badvalue();
            direct || unhashed || ignored_key
        })
        .map(|(path, _)| path)
        .collect()
}

fn rust_caches_nested_in_action(yaml: &yaml_rust2::Yaml, name: &str) -> Vec<String> {
    if format!("./.github/actions/{name}") == RUST_CACHE_ACTION {
        return Vec::new();
    }
    rust_caches(yaml, &format!("actions/{name}"))
        .into_iter()
        .map(|(path, _)| path)
        .collect()
}

#[test]
fn no_action_nests_the_rust_cache() {
    let nesting = parse(
        "runs:
  steps:
    - run: true
    - if: always()
      uses: ./.github/actions/rust-cache
      with:
        save-if: false
",
    );
    assert_eq!(
        rust_caches_nested_in_action(&nesting, "other"),
        ["actions/other.runs.steps[1]"]
    );
    assert!(rust_caches_nested_in_action(&nesting, "rust-cache").is_empty());

    let root = crate::util::root().join(".github/actions");
    for entry in std::fs::read_dir(&root).unwrap().flatten() {
        let path = entry.path().join("action.yml");
        let Ok(text) = std::fs::read_to_string(&path) else {
            continue;
        };
        let name = entry.file_name().to_string_lossy().into_owned();
        let found = rust_caches_nested_in_action(&parse(&text), &name);
        assert!(
            found.is_empty(),
            "{} restores a Rust cache inside an action, where its post step loses `save-if`: \
             {found:?}; restore it in the job",
            path.display()
        );
    }
}

#[test]
fn only_main_saves_a_rust_cache() {
    let steps = parse(
        "jobs:
  a:
    steps:
      - uses: Swatinem/rust-cache@abc
      - uses: Swatinem/rust-cache@abc
        with:
          save-if: ${{ github.ref == 'refs/heads/main' }}
      - uses: Swatinem/rust-cache@abc
        with:
          save-if: false
      - uses: Swatinem/rust-cache@abc
        with:
          save-if: ${{ matrix.os == 'x' }}
      - uses: actions/checkout@abc
",
    );
    assert_eq!(
        caches_saved_from_any_branch(&steps, ""),
        [".jobs.a.steps[0]", ".jobs.a.steps[3]"]
    );
    for path in workflow_files() {
        let workflow = parse(&std::fs::read_to_string(&path).unwrap());
        let any = caches_saved_from_any_branch(&workflow, "");
        assert!(
            any.is_empty(),
            "{} saves a Rust cache from any branch at {any:?}",
            path.display()
        );
    }
}

#[test]
fn rust_caches_are_keyed_by_the_build() {
    let steps = parse(
        "jobs:
  a:
    steps:
      - uses: Swatinem/rust-cache@abc
        with:
          shared-key: check
      - uses: ./.github/actions/rust-cache
        with:
          shared-key: check
      - uses: ./.github/actions/rust-cache
        with:
          shared-key: check
          add-rust-environment-hash-key: false
      - uses: ./.github/actions/rust-cache
        with:
          shared-key: check
          key: linux
",
    );
    assert_eq!(
        caches_not_keyed_by_the_build(&steps, "", false),
        [".jobs.a.steps[0]", ".jobs.a.steps[2]", ".jobs.a.steps[3]"]
    );
    assert_eq!(
        caches_not_keyed_by_the_build(&steps, "", true),
        [".jobs.a.steps[2]", ".jobs.a.steps[3]"],
        "the action itself uses rust-cache"
    );
    for path in workflow_files() {
        let workflow = parse(&std::fs::read_to_string(&path).unwrap());
        let in_action = path.ends_with("actions/rust-cache/action.yml");
        let keyed = caches_not_keyed_by_the_build(&workflow, "", in_action);
        assert!(
            keyed.is_empty(),
            "{} caches Rust at {keyed:?} other than through `{RUST_CACHE_ACTION}` with its keys",
            path.display()
        );
    }
    let action = parse(
        &std::fs::read_to_string(crate::util::root().join(".github/actions/rust-cache/action.yml"))
            .unwrap(),
    );
    let steps = action["runs"]["steps"]
        .as_vec()
        .expect("the action's steps");
    let prune = steps
        .iter()
        .position(|step| {
            step["run"]
                .as_str()
                .is_some_and(|run| run.contains("rustup toolchain uninstall"))
        })
        .expect("a step that uninstalls the other toolchains");
    let cache = steps
        .iter()
        .position(|step| {
            step["uses"]
                .as_str()
                .is_some_and(|uses| uses.starts_with("Swatinem/rust-cache@"))
        })
        .expect("rust-cache");
    assert!(
        prune < cache,
        "the toolchains go before rust-cache hashes them"
    );
}

fn release_profile_caches(yaml: &yaml_rust2::Yaml, path: &str) -> Vec<String> {
    rust_caches(yaml, path)
        .into_iter()
        .filter(|(_, step)| {
            step["with"]["shared-key"]
                .as_str()
                .is_some_and(|key| key == "package" || key.contains("'package'"))
        })
        .map(|(path, _)| path)
        .collect()
}

#[test]
fn the_release_profile_keeps_no_rust_cache() {
    let steps = parse(
        "jobs:
  a:
    steps:
      - uses: ./.github/actions/rust-cache
        with:
          shared-key: package
      - uses: ./.github/actions/rust-cache
        with:
          shared-key: ${{ inputs.fast && 'package-fast' || 'package' }}
      - uses: ./.github/actions/rust-cache
        with:
          shared-key: package-fast
",
    );
    assert_eq!(
        release_profile_caches(&steps, ""),
        [".jobs.a.steps[0]", ".jobs.a.steps[1]"]
    );
    for path in workflow_files() {
        let workflow = parse(&std::fs::read_to_string(&path).unwrap());
        let found = release_profile_caches(&workflow, "");
        assert!(
            found.is_empty(),
            "{} caches the release profile's build at {found:?}",
            path.display()
        );
    }
}

const VENDOR_GPUI_ACTION: &str = "./.github/actions/vendor-gpui";

fn vendor_builds_apart_from_their_rust_cache(workflow: &yaml_rust2::Yaml) -> Vec<String> {
    use yaml_rust2::Yaml;
    let is_true =
        |value: &Yaml| matches!(value, Yaml::Boolean(true)) || value.as_str() == Some("true");
    let mut apart = Vec::new();
    let Some(jobs) = workflow["jobs"].as_hash() else {
        return apart;
    };
    for (job, body) in jobs {
        let job = job.as_str().unwrap_or_default();
        let mut keeping_cache = None;
        let (mut put_back, mut kept) = (false, false);
        for (index, step) in body["steps"].as_vec().into_iter().flatten().enumerate() {
            let uses = step["uses"].as_str().unwrap_or_default();
            let with = &step["with"];
            if uses == RUST_CACHE_ACTION && is_true(&with["vendored-gpui"]) {
                keeping_cache = step["id"].as_str().map(|id| (id, index));
            }
            if uses != VENDOR_GPUI_ACTION {
                continue;
            }
            let of_the_cache = keeping_cache.is_some_and(|(id, _)| {
                with["rust-cache-hit"].as_str()
                    == Some(format!("${{{{ steps.{id}.outputs.cache-hit }}}}").as_str())
            });
            let in_order = if is_true(&with["keep"]) {
                kept = true;
                put_back
            } else {
                put_back = true;
                !kept
            };
            if !of_the_cache || !in_order {
                apart.push(format!(".jobs.{job}.steps[{index}]"));
            }
        }
        if let Some((_, index)) = keeping_cache
            && !(put_back && kept)
        {
            apart.push(format!(".jobs.{job}.steps[{index}]"));
        }
    }
    apart
}

fn action(name: &str) -> yaml_rust2::Yaml {
    let path = crate::util::root().join(format!(".github/actions/{name}/action.yml"));
    parse(&std::fs::read_to_string(path).unwrap())
}

#[test]
fn vendored_gpui_is_kept_in_its_jobs_rust_cache() {
    let workflow = parse(
        "jobs:
  together:
    steps:
      - id: cache
        uses: ./.github/actions/rust-cache
        with:
          vendored-gpui: true
      - uses: ./.github/actions/vendor-gpui
        with:
          rust-cache-hit: ${{ steps.cache.outputs.cache-hit }}
      - uses: ./.github/actions/vendor-gpui
        with:
          keep: true
          rust-cache-hit: ${{ steps.cache.outputs.cache-hit }}
  left-out-of-the-cache:
    steps:
      - id: cache
        uses: ./.github/actions/rust-cache
      - uses: ./.github/actions/vendor-gpui
        with:
          rust-cache-hit: ${{ steps.cache.outputs.cache-hit }}
      - uses: ./.github/actions/vendor-gpui
        with:
          keep: true
          rust-cache-hit: ${{ steps.other.outputs.cache-hit }}
  never-kept:
    steps:
      - id: cache
        uses: ./.github/actions/rust-cache
        with:
          vendored-gpui: true
      - uses: ./.github/actions/vendor-gpui
        with:
          rust-cache-hit: ${{ steps.cache.outputs.cache-hit }}
",
    );
    assert_eq!(
        vendor_builds_apart_from_their_rust_cache(&workflow),
        [
            ".jobs.left-out-of-the-cache.steps[1]",
            ".jobs.left-out-of-the-cache.steps[2]",
            ".jobs.never-kept.steps[0]"
        ]
    );
    let mut users = 0;
    for path in workflow_files() {
        let text = std::fs::read_to_string(&path).unwrap();
        users += text.matches(VENDOR_GPUI_ACTION).count();
        let apart = vendor_builds_apart_from_their_rust_cache(&parse(&text));
        assert!(
            apart.is_empty(),
            "{} keeps the vendored GPUI's build apart from its job's Rust cache at {apart:?}",
            path.display()
        );
    }
    assert!(users > 0, "some job caches the vendored GPUI's build");

    let vendor = action("vendor-gpui");
    let own_caches: Vec<&str> = vendor["runs"]["steps"]
        .as_vec()
        .into_iter()
        .flatten()
        .filter_map(|step| step["uses"].as_str())
        .collect();
    assert!(
        own_caches.is_empty(),
        "two caches can come from two builds: {own_caches:?}"
    );
    let rust_cache = action("rust-cache");
    let cache = rust_cache["runs"]["steps"]
        .as_vec()
        .into_iter()
        .flatten()
        .find(|step| {
            step["uses"]
                .as_str()
                .is_some_and(|uses| uses.starts_with("Swatinem/rust-cache@"))
        })
        .expect("rust-cache");
    assert_eq!(
        cache["env"]["KCHESS_VENDORED_GPUI"].as_str(),
        Some("${{ hashFiles('vendor/**') }}"),
        "rust-cache is given the vendored sources' hash"
    );
    assert!(
        cache["with"]["env-vars"].as_str().is_some_and(|vars| vars
            .split_whitespace()
            .any(|var| var == "KCHESS_VENDORED_GPUI")),
        "rust-cache hashes the vendored sources into its key"
    );
    assert_eq!(
        cache["with"]["cache-directories"].as_str(),
        Some("${{ inputs.vendored-gpui == 'true' && '.vendored-gpui' || '' }}"),
        "rust-cache keeps the vendored build"
    );
}

#[cfg(unix)]
#[test]
fn the_vendored_build_goes_into_the_rust_cache_and_back_with_its_dates() {
    use std::path::Path;
    let vendor = action("vendor-gpui");
    let run = |dir: &Path, step: &str, whole: &str| {
        let script = vendor["runs"]["steps"]
            .as_vec()
            .unwrap()
            .iter()
            .find(|candidate| candidate["name"].as_str() == Some(step))
            .and_then(|step| step["run"].as_str())
            .unwrap_or_else(|| panic!("no step `{step}`"));
        let done = std::process::Command::new("bash")
            .args(["--noprofile", "--norc", "-eo", "pipefail", "-c", script])
            .env("WHOLE", whole)
            .current_dir(dir)
            .status()
            .unwrap();
        assert!(done.success(), "{step}");
    };
    let write = |dir: &Path, file: &str| {
        let file = dir.join(file);
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        std::fs::write(file, "built").unwrap();
    };
    let targets = ["target/debug/build", "target/llvm-cov-target/debug/build"];
    let packages: Vec<String> = (0..60).map(|index| format!("gpui_part_{index}")).collect();
    let vendored: Vec<String> = targets
        .iter()
        .flat_map(|target| {
            packages
                .iter()
                .map(move |package| format!("{target}/{package}/1a/out/build/lib.rlib"))
        })
        .collect();
    let registry = "target/debug/build/gpui-kit/3c/out/libgpui_kit.rlib";
    for whole in ["true", "false"] {
        let dir = tempfile::tempdir().unwrap();
        let dir = dir.path();
        packages
            .iter()
            .for_each(|package| write(dir, &format!("vendor/{package}/Cargo.toml")));
        vendored.iter().for_each(|file| write(dir, file));
        write(dir, registry);
        let dated = |file: &str| dir.join(file).metadata().unwrap().modified().unwrap();
        let dates_of_all = || vendored.iter().map(|file| dated(file)).collect::<Vec<_>>();
        let dates = dates_of_all();

        run(dir, "Keep the vendored build", "");
        for file in &vendored {
            assert!(!dir.join(file).exists(), "{file} is left to rust-cache");
            assert!(dir.join(".vendored-gpui").join(file).exists(), "{file}");
        }
        assert!(dir.join(registry).exists());

        run(dir, "Put the vendored build back", whole);
        assert!(!dir.join(".vendored-gpui").exists());
        assert!(dir.join(registry).exists());
        if whole == "true" {
            assert_eq!(dates_of_all(), dates, "Cargo compares the dates");
        } else {
            assert!(!vendored.iter().any(|file| dir.join(file).exists()));
        }
        run(dir, "Put the vendored build back", whole);
    }
}

#[test]
fn fast_packaging_reuses_the_warmed_vendor_build() {
    for (file, job) in [
        ("ci.yml", "package"),
        ("ci.yml", "package-cache"),
        ("windows-upgrade.yml", "build"),
    ] {
        let yaml = workflow(file);
        let caches: Vec<_> = rust_caches(&yaml["jobs"][job], "")
            .iter()
            .map(|(_, step)| {
                (
                    step["with"]["shared-key"].as_str(),
                    step["with"]["vendored-gpui"].as_bool(),
                )
            })
            .collect();
        assert_eq!(
            caches,
            [(Some("package-fast"), Some(true))],
            "{file}: {job} must share the package cache, vendored build included"
        );
    }
}

fn xtask_sources(metadata: &serde_json::Value) -> Vec<String> {
    use std::collections::{BTreeSet, HashMap};
    let root = std::path::Path::new(metadata["workspace_root"].as_str().unwrap_or_default());
    let manifests: HashMap<&str, &str> = metadata["packages"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|package| Some((package["id"].as_str()?, package["manifest_path"].as_str()?)))
        .collect();
    let built_from: HashMap<&str, Vec<&str>> = metadata["resolve"]["nodes"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|node| {
            let deps = node["deps"]
                .as_array()
                .into_iter()
                .flatten()
                .filter(|dep| {
                    dep["dep_kinds"]
                        .as_array()
                        .into_iter()
                        .flatten()
                        .any(|kind| {
                            kind["kind"].is_null() || kind["kind"].as_str() == Some("build")
                        })
                })
                .filter_map(|dep| dep["pkg"].as_str())
                .collect();
            Some((node["id"].as_str()?, deps))
        })
        .collect();
    let mut todo: Vec<&str> = metadata["packages"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|package| package["name"].as_str() == Some("xtask"))
        .filter_map(|package| package["id"].as_str())
        .collect();
    let mut seen = BTreeSet::new();
    while let Some(id) = todo.pop() {
        if seen.insert(id) {
            todo.extend(built_from.get(id).into_iter().flatten());
        }
    }
    let mut folders: Vec<String> = seen
        .into_iter()
        .filter_map(|id| {
            let folder = std::path::Path::new(manifests.get(id)?).parent()?;
            let relative = folder.strip_prefix(root).ok()?;
            Some(
                relative
                    .components()
                    .map(|part| part.as_os_str().to_string_lossy())
                    .collect::<Vec<_>>()
                    .join("/"),
            )
        })
        .collect();
    folders.sort();
    folders
}

fn hashed_files(key: &str) -> Vec<String> {
    key.split("hashFiles(")
        .skip(1)
        .flat_map(|call| {
            call.split(')')
                .next()
                .unwrap_or_default()
                .split(',')
                .map(|pattern| pattern.trim().trim_matches('\'').to_string())
                .collect::<Vec<_>>()
        })
        .collect()
}

#[test]
fn xtask_program_is_keyed_by_its_sources() {
    let metadata = serde_json::json!({
        "workspace_root": "/repo",
        "packages": [
            {"id": "xtask", "name": "xtask", "manifest_path": "/repo/tooling/xtask/Cargo.toml"},
            {"id": "used", "name": "used", "manifest_path": "/repo/crates/used/Cargo.toml"},
            {"id": "deeper", "name": "deeper", "manifest_path": "/repo/crates/deeper/Cargo.toml"},
            {"id": "tests", "name": "tests", "manifest_path": "/repo/crates/tests/Cargo.toml"},
            {"id": "serde", "name": "serde", "manifest_path": "/home/.cargo/registry/serde/Cargo.toml"}
        ],
        "resolve": {"nodes": [
            {"id": "xtask", "deps": [
                {"pkg": "used", "dep_kinds": [{"kind": null}]},
                {"pkg": "serde", "dep_kinds": [{"kind": null}]},
                {"pkg": "tests", "dep_kinds": [{"kind": "dev"}]}
            ]},
            {"id": "used", "deps": [{"pkg": "deeper", "dep_kinds": [{"kind": "build"}]}]},
            {"id": "deeper", "deps": []},
            {"id": "tests", "deps": []},
            {"id": "serde", "deps": []}
        ]}
    });
    assert_eq!(
        xtask_sources(&metadata),
        ["crates/deeper", "crates/used", "tooling/xtask"]
    );
    assert_eq!(
        hashed_files("x-${{ runner.os }}-${{ hashFiles('a/**', 'Cargo.lock') }}"),
        ["a/**", "Cargo.lock"]
    );

    let sources = xtask_sources(&crate::util::cargo_metadata(false).unwrap());
    assert!(
        sources.contains(&"tooling/xtask".to_string()),
        "{sources:?}"
    );
    let action = parse(
        &std::fs::read_to_string(crate::util::root().join(".github/actions/xtask/action.yml"))
            .unwrap(),
    );
    let steps = action["runs"]["steps"]
        .as_vec()
        .expect("the xtask action's steps");
    let restore = steps
        .iter()
        .find(|step| step["id"].as_str() == Some("cache"))
        .expect("the xtask action restores xtask's program");
    let hashed = hashed_files(restore["with"]["key"].as_str().unwrap_or_default());
    let missing: Vec<String> = sources
        .iter()
        .map(|folder| format!("{folder}/**"))
        .chain(
            [
                "Cargo.toml",
                "Cargo.lock",
                "rust-toolchain.toml",
                ".cargo/config.toml",
            ]
            .map(String::from),
        )
        .filter(|pattern| !hashed.contains(pattern))
        .collect();
    assert!(
        missing.is_empty(),
        "the key of xtask's program leaves out {missing:?}"
    );
}

fn release_steps_building_xtask(
    steps: &yaml_rust2::Yaml,
    path: &str,
    action: &dyn Fn(&str) -> Option<yaml_rust2::Yaml>,
    restored: &mut bool,
) -> Vec<String> {
    let mut found = Vec::new();
    for (index, step) in steps.as_vec().into_iter().flatten().enumerate() {
        let at = format!("{path}[{index}]");
        if let Some(uses) = step["uses"].as_str() {
            if uses == "./.github/actions/xtask" && step["if"].is_badvalue() {
                *restored = true;
            } else if let Some(steps) = uses
                .strip_prefix("./.github/actions/")
                .and_then(action)
                .map(|action| action["runs"]["steps"].clone())
            {
                found.extend(release_steps_building_xtask(&steps, &at, action, restored));
            }
        }
        let script = step["run"].as_str().unwrap_or_default();
        let lines = || {
            script
                .lines()
                .filter(|line| !line.trim_start().starts_with('#'))
        };
        if lines().any(|line| line.contains("cargo xtask")) {
            found.push(format!("{at} compiles xtask (`cargo xtask`)"));
        } else if !*restored && lines().any(|line| line.contains("target/debug/xtask")) {
            found.push(format!("{at} runs xtask's program before restoring it"));
        }
    }
    found
}

#[test]
fn release_jobs_run_the_program_main_built() {
    let fixture = parse(
        "steps:
  - run: target/debug/xtask early
  - uses: ./.github/actions/xtask
  - run: |
      # cargo xtask, only named
      target/debug/xtask fine
  - uses: ./.github/actions/nested
",
    );
    let conditional = parse(
        "steps:
  - if: false
    uses: ./.github/actions/xtask
  - run: target/debug/xtask late
",
    );
    assert_eq!(
        release_steps_building_xtask(&conditional["steps"], "", &|_| None, &mut false),
        ["[1] runs xtask's program before restoring it"]
    );
    let nested = |name: &str| {
        (name == "nested").then(|| parse("runs:\n  steps:\n    - run: cargo xtask package\n"))
    };
    assert_eq!(
        release_steps_building_xtask(&fixture["steps"], "", &nested, &mut false),
        [
            "[0] runs xtask's program before restoring it",
            "[3][0] compiles xtask (`cargo xtask`)"
        ]
    );

    let root = crate::util::root().join(".github");
    let action = |name: &str| {
        std::fs::read_to_string(root.join(format!("actions/{name}/action.yml")))
            .ok()
            .map(|text| parse(&text))
    };
    for name in ["release.yml", "app-store-build.yml"] {
        let workflow = workflow(name);
        for (job, body) in workflow["jobs"].as_hash().into_iter().flatten() {
            let path = format!("{name}:{}.steps", job.as_str().unwrap_or_default());
            let found = release_steps_building_xtask(&body["steps"], &path, &action, &mut false);
            assert!(found.is_empty(), "{found:#?}");
        }
    }
}

#[cfg(unix)]
fn release_decision(repo: &std::path::Path, event: &str, reference: &str, base: &str) -> String {
    let outputs = changes_decision(
        repo,
        event,
        reference,
        base,
        "echo code=true\necho packaging=false",
    );
    let output = |name: &str| output_named(&outputs, name);
    format!("{}/{}", output("release"), output("release-profile"))
}

#[cfg(unix)]
fn output_named(outputs: &str, name: &str) -> String {
    outputs
        .lines()
        .find_map(|line| line.strip_prefix(name)?.strip_prefix('='))
        .unwrap_or_else(|| panic!("no {name}= in {outputs}"))
        .to_string()
}

#[cfg(unix)]
fn program(path: &std::path::Path, text: &str) {
    use std::os::unix::fs::PermissionsExt as _;
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, text).unwrap();
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o755)).unwrap();
}

#[cfg(unix)]
fn run_step(script: &str, folder: &std::path::Path, env: &[(&str, &str)]) -> String {
    let outputs = folder.join("outputs");
    std::fs::write(&outputs, "").unwrap();
    let out = std::process::Command::new("bash")
        .args(["-e", "-c", script])
        .current_dir(folder)
        .envs(env.iter().copied())
        .env("GITHUB_OUTPUT", &outputs)
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    std::fs::read_to_string(&outputs).unwrap()
}

#[cfg(unix)]
fn changes_decision(
    repo: &std::path::Path,
    event: &str,
    reference: &str,
    base: &str,
    scope: &str,
) -> String {
    let workflow = workflow("ci.yml");
    let script = workflow["jobs"]["changes"]["steps"]
        .as_vec()
        .unwrap()
        .iter()
        .find(|step| step["id"].as_str() == Some("docs"))
        .and_then(|step| step["run"].as_str())
        .unwrap();
    program(
        &repo.join("target/debug/xtask"),
        &format!("#!/bin/sh\n{scope}\n"),
    );
    let pr_base = if event == "pull_request" { base } else { "" };
    run_step(
        script,
        repo,
        &[
            ("BASE", base),
            ("PR_BASE", pr_base),
            ("EVENT", event),
            ("GITHUB_REF", reference),
        ],
    )
}

#[cfg(unix)]
fn manifest(version: &str) -> String {
    format!("[workspace.package]\nversion = \"{version}\"\n\n[workspace]\n")
}

#[cfg(unix)]
fn released_repository() -> (Repository, String) {
    let repo = Repository::new(&[("Cargo.toml", &manifest("2026.11.7"))]);
    repo.git(&["tag", "v2026.11.7"]);
    let released = repo.git(&["rev-parse", "HEAD"]);
    (repo, released)
}

#[cfg(unix)]
#[test]
fn a_change_outside_the_build_runs_no_platform_tests() {
    let (repo, released) = released_repository();
    let settings = repo.commit(&[(".mergify.yml", "")]);
    let main = "refs/heads/main";
    let pull = "refs/pull/1/merge";
    let build = |event: &str, reference: &str, base: &str, scope: &str| {
        output_named(
            &changes_decision(repo.path(), event, reference, base, scope),
            "build",
        )
    };
    let outside = "echo code=true\necho build=false";
    assert_eq!(build("pull_request", pull, &released, outside), "false");
    assert_eq!(build("push", main, &released, outside), "false");
    assert_eq!(
        build(
            "pull_request",
            pull,
            &released,
            "echo code=true\necho build=true"
        ),
        "true"
    );
    assert_eq!(
        build("pull_request", pull, &released, "echo code=true"),
        "true"
    );
    assert_eq!(build("pull_request", pull, &released, "exit 1"), "true");
    assert_eq!(
        build(
            "pull_request",
            pull,
            &released,
            "echo code=false\necho build=true"
        ),
        "false"
    );
    assert_eq!(build("schedule", main, "", outside), "false");
    repo.commit(&[("Cargo.toml", &manifest("2026.11.8"))]);
    assert_eq!(build("pull_request", pull, &settings, outside), "true");
    assert_eq!(build("push", main, &settings, outside), "true");

    let workflow = workflow("ci.yml");
    for job in ["gpui", "headless"] {
        assert_eq!(
            workflow["jobs"][job]["if"].as_str(),
            Some(
                "needs.changes.outputs.build == 'true' && needs.changes.outputs.superseded != 'true'"
            ),
            "{job}"
        );
    }
    assert_eq!(
        workflow["jobs"]["check"]["if"].as_str(),
        Some("needs.changes.outputs.code == 'true'")
    );
}

#[cfg(unix)]
fn packaging_decision(event: &str, pr: bool, release: bool, queue: bool) -> String {
    let workflow = workflow("ci.yml");
    let step = steps_of(&workflow, "changes")
        .iter()
        .find(|step| step["id"].as_str() == Some("diff"))
        .unwrap();
    assert_eq!(
        step["env"]["QUEUE"].as_str(),
        Some("${{ steps.tree.outputs.tree != '' }}")
    );
    let run = tempfile::tempdir().unwrap();
    program(
        &run.path().join("target/debug/xtask"),
        "#!/bin/sh\necho packaging=true\n",
    );
    run_step(
        step["run"].as_str().unwrap(),
        run.path(),
        &[
            ("BASE", "base"),
            ("EVENT", event),
            ("PR", &pr.to_string()),
            ("RELEASE", &release.to_string()),
            ("QUEUE", &queue.to_string()),
        ],
    )
}

#[cfg(unix)]
#[test]
fn the_merge_queue_does_not_package_what_its_pull_requests_packaged() {
    for (event, pr, release, queue, packaging) in [
        ("pull_request", true, false, false, true),
        ("pull_request", true, false, true, false),
        ("pull_request", true, true, true, true),
        ("workflow_dispatch", true, false, false, true),
        ("workflow_dispatch", false, false, false, true),
        ("schedule", false, false, false, true),
        ("push", false, false, false, false),
        ("push", false, true, false, true),
    ] {
        assert_eq!(
            packaging_decision(event, pr, release, queue),
            format!("packaging={packaging}\n"),
            "{event} pr {pr} release {release} queue {queue}"
        );
    }
}

#[cfg(unix)]
#[test]
fn a_push_of_an_untagged_version_is_a_release_commit() {
    let (repo, released) = released_repository();
    let bump = repo.commit(&[("Cargo.toml", &manifest("2026.11.8"))]);
    repo.commit(&[("fix.rs", "")]);
    let main = "refs/heads/main";
    assert_eq!(
        release_decision(repo.path(), "push", main, &released),
        "true/true"
    );
    assert_eq!(
        release_decision(repo.path(), "pull_request", "refs/pull/1/merge", &released),
        "true/false"
    );
    assert_eq!(
        release_decision(repo.path(), "push", main, &bump),
        "true/true"
    );
    assert_eq!(
        release_decision(repo.path(), "pull_request", "refs/pull/2/merge", &bump),
        "false/false"
    );
    assert_eq!(
        release_decision(repo.path(), "push", "refs/heads/other", &bump),
        "false/false"
    );
    repo.git(&["tag", "v2026.11.8", &bump]);
    assert_eq!(
        release_decision(repo.path(), "push", main, &bump),
        "false/false"
    );
}

#[cfg(unix)]
fn macos_decision(
    head_ref: &str,
    number: &str,
    labels: Option<&str>,
    packaging: bool,
    scope: Option<bool>,
) -> String {
    let workflow = workflow("ci.yml");
    let script = workflow["jobs"]["changes"]["steps"]
        .as_vec()
        .unwrap()
        .iter()
        .find(|step| step["id"].as_str() == Some("macos"))
        .and_then(|step| step["run"].as_str())
        .unwrap();
    let run = tempfile::tempdir().unwrap();
    program(
        &run.path().join("target/debug/xtask"),
        &match scope {
            Some(macos) => format!("#!/bin/sh\necho code=true\necho macos={macos}\n"),
            None => "#!/bin/sh\nexit 1\n".into(),
        },
    );
    program(
        &run.path().join("bin/gh"),
        &match labels {
            Some(labels) => format!("#!/bin/sh\nprintf '%s\\n' {labels}\n"),
            None => "#!/bin/sh\nexit 1\n".into(),
        },
    );
    let path = format!(
        "{}:{}",
        run.path().join("bin").display(),
        std::env::var("PATH").unwrap()
    );
    let is_pull_request = !(number.is_empty() && head_ref.is_empty());
    run_step(
        script,
        run.path(),
        &[
            ("PATH", &path),
            ("GH_REPO", "owner/kchess"),
            ("PR", &is_pull_request.to_string()),
            ("BASE", "base"),
            ("PACKAGING", &packaging.to_string()),
            ("HEAD_REF", head_ref),
            ("NUMBER", number),
        ],
    )
}

#[cfg(unix)]
#[test]
fn a_pull_request_leaves_macos_to_its_run_in_the_merge_queue() {
    let own = "claude/a-branch";
    let queue = "mergify/merge-queue/8cb75ea36d";
    for (head_ref, number, labels, packaging, scope, macos) in [
        (
            own,
            "7",
            Some("hold enhancement"),
            false,
            Some(false),
            false,
        ),
        (own, "7", Some(""), false, Some(false), false),
        (own, "7", Some("hold macos"), false, Some(false), true),
        (own, "7", Some("macos-only"), false, Some(false), false),
        (own, "7", Some(""), false, Some(true), true),
        (own, "7", None, false, Some(false), true),
        (own, "7", Some(""), false, None, true),
        (own, "7", Some(""), true, Some(false), true),
        (queue, "8", Some(""), false, Some(false), true),
        (own, "", None, false, Some(false), false),
        (own, "", None, false, Some(true), true),
        ("", "", None, false, Some(false), true),
    ] {
        assert_eq!(
            macos_decision(head_ref, number, labels, packaging, scope),
            format!("macos={macos}\n"),
            "{head_ref:?} #{number:?} labels {labels:?} packaging {packaging} scope {scope:?}"
        );
    }
}

fn steps_of<'a>(workflow: &'a yaml_rust2::Yaml, job: &str) -> &'a Vec<yaml_rust2::Yaml> {
    workflow["jobs"][job]["steps"].as_vec().unwrap()
}

#[test]
fn main_tests_nothing_again_that_the_merge_queue_tested() {
    let workflow = workflow("ci.yml");
    let gate = "steps.tests.outputs.run == 'true'";
    for job in ["gpui", "headless"] {
        let steps = steps_of(&workflow, job);
        let decided = steps
            .iter()
            .position(|step| step["id"].as_str() == Some("tests"))
            .unwrap_or_else(|| panic!("{job} has no `tests` step"));
        let restored = steps
            .iter()
            .position(|step| step["id"].as_str() == Some("cache"))
            .unwrap();
        assert!(
            restored < decided,
            "{job}: the cache is read before it is restored"
        );
        let ungated: Vec<&str> = steps[decided + 1..]
            .iter()
            .filter(|step| !step["if"].as_str().unwrap_or_default().contains(gate))
            .filter_map(|step| step["run"].as_str().or(step["uses"].as_str()))
            .filter(|work| {
                work.contains("cargo ")
                    || work.contains("apt-get")
                    || work.ends_with("/headless-tests")
                    || work.ends_with("/install-tools")
            })
            .collect();
        assert!(ungated.is_empty(), "{job}: {ungated:#?}");
    }
    let changes = steps_of(&workflow, "changes");
    let asked = changes
        .iter()
        .find(|step| step["id"].as_str() == Some("tested"))
        .unwrap();
    let when = asked["if"].as_str().unwrap();
    for condition in [
        "github.event_name == 'push'",
        "github.ref == 'refs/heads/main'",
        "steps.docs.outputs.release != 'true'",
    ] {
        assert!(when.contains(condition), "{condition}: {when}");
    }
    assert!(
        asked["run"]
            .as_str()
            .unwrap()
            .contains("xtask queue-tested \"$(git rev-parse 'HEAD^{tree}')\"")
    );
    let named = format!(
        "{}${{{{ steps.tree.outputs.tree }}}}",
        crate::queue_tested::ARTIFACT_PREFIX
    );
    assert!(
        changes
            .iter()
            .any(|step| step["with"]["name"].as_str() == Some(named.as_str())),
        "no artifact named {named}"
    );
    assert_eq!(
        workflow["jobs"]["changes"]["outputs"]["superseded"].as_str(),
        Some("${{ steps.tested.outputs.superseded || 'false' }}")
    );
    let skipped: Vec<&str> = workflow["jobs"]
        .as_hash()
        .unwrap()
        .iter()
        .filter(|(_, job)| {
            job["if"]
                .as_str()
                .is_some_and(|when| when.contains("outputs.superseded"))
        })
        .filter_map(|(name, _)| name.as_str())
        .collect();
    assert_eq!(skipped, ["gpui", "headless"]);
    let tree = changes
        .iter()
        .find(|step| step["id"].as_str() == Some("tree"))
        .unwrap();
    assert!(
        tree["run"]
            .as_str()
            .unwrap()
            .contains("git rev-parse 'HEAD^{tree}'")
    );
    let queue_only = tree["if"].as_str().unwrap();
    for condition in [
        "startsWith(github.head_ref, 'mergify/merge-queue/')",
        "github.event.pull_request.head.repo.full_name == github.repository",
    ] {
        assert!(queue_only.contains(condition), "{condition}: {queue_only}");
    }
}

#[test]
fn every_macos_job_of_ci_waits_for_the_merge_queue() {
    let workflow = workflow("ci.yml");
    let left_out = "${{ needs.changes.outputs.macos == 'false' && 'macos-latest' || 'none' }}";
    let mut found = Vec::new();
    for (name, job) in workflow["jobs"].as_hash().unwrap() {
        let name = name.as_str().unwrap();
        let matrix = &job["strategy"]["matrix"];
        let on_macos = matrix["os"]
            .as_vec()
            .is_some_and(|list| list.iter().any(|os| os.as_str() == Some("macos-latest")));
        let nightly = job["if"]
            .as_str()
            .is_some_and(|when| when.contains("github.event_name == 'schedule'"));
        assert!(
            !job["runs-on"]
                .as_str()
                .unwrap_or_default()
                .contains("macos"),
            "{name} names its macOS runner outside a matrix"
        );
        if on_macos && !nightly {
            assert_eq!(
                matrix["exclude"][0]["os"].as_str(),
                Some(left_out),
                "{name}"
            );
            found.push(name);
        }
    }
    assert_eq!(found, ["gpui", "headless", "package"]);
}

#[test]
fn the_merge_queue_leaves_out_only_the_macos_job_that_passed_on_its_tree() {
    let text =
        std::fs::read_to_string(crate::util::root().join(".github/workflows/ci.yml")).unwrap();
    let workflow = &yaml_rust2::YamlLoader::load_from_str(&text).unwrap()[0];
    let jobs = &workflow["jobs"];
    for job in ["gpui", "headless"] {
        let passed = format!("{job}-macos-passed");
        assert_eq!(
            jobs["changes"]["outputs"][passed.as_str()].as_str(),
            Some(format!("${{{{ steps.macos-passed.outputs.{passed} || 'false' }}}}").as_str())
        );
        let excluded = jobs[job]["strategy"]["matrix"]["exclude"].as_vec().unwrap();
        assert_eq!(excluded.len(), 2, "{job}");
        assert_eq!(
            excluded[1]["os"].as_str(),
            Some(
                format!(
                    "${{{{ needs.changes.outputs.{passed} == 'true' && 'macos-latest' || 'none' }}}}"
                )
                .as_str()
            )
        );
        assert_eq!(
            jobs[job]["if"].as_str(),
            Some(
                "needs.changes.outputs.build == 'true' && needs.changes.outputs.superseded != 'true'"
            )
        );
        let others = systems_of(&jobs[job]);
        assert!(others.iter().any(|os| os != "macos-latest"), "{others:?}");
    }
    let changes = steps_of(workflow, "changes");
    let place = |id: &str| {
        changes
            .iter()
            .position(|step| step["id"].as_str() == Some(id))
            .unwrap()
    };
    let asked = place("macos-passed");
    assert_eq!(
        changes[asked]["if"].as_str(),
        Some("steps.tree.outputs.tree != '' && github.run_attempt == 1")
    );
    assert_eq!(
        changes[asked]["run"].as_str(),
        Some("target/debug/xtask macos-passed \"$TREE\" | tee -a \"$GITHUB_OUTPUT\"")
    );
    let named = changes
        .iter()
        .position(|step| {
            step["with"]["name"]
                .as_str()
                .is_some_and(|name| name.starts_with(crate::queue_tested::ARTIFACT_PREFIX))
        })
        .unwrap();
    assert!(place("tree") < asked && asked < named);
}

fn systems_of(job: &yaml_rust2::Yaml) -> Vec<String> {
    match job["strategy"]["matrix"]["os"].as_vec() {
        Some(list) => list
            .iter()
            .filter_map(|os| os.as_str().map(str::to_string))
            .collect(),
        None => job["runs-on"]
            .as_str()
            .map(str::to_string)
            .into_iter()
            .collect(),
    }
}

#[test]
fn main_saves_the_packaging_caches_a_push_leaves_nothing_to_restore() {
    let ci = workflow("ci.yml");
    assert_eq!(
        ci["jobs"]["changes"]["outputs"]["rust-caches"].as_str(),
        Some("${{ steps.docs.outputs.rust-caches }}")
    );
    let warm = &ci["jobs"]["package-cache"];
    let when = warm["if"].as_str().unwrap();
    assert!(
        when.contains("github.event_name == 'push' && needs.changes.outputs.rust-caches == 'true'"),
        "{when}"
    );
    let steps = steps_of(&ci, "package-cache");
    let cache = steps
        .iter()
        .find(|step| step["uses"].as_str() == Some(RUST_CACHE_ACTION))
        .unwrap();
    assert_eq!(cache["with"]["shared-key"].as_str(), Some("package-fast"));
    assert!(
        cache["with"]["save-if"]
            .as_str()
            .unwrap()
            .contains("refs/heads/main")
    );
    let build = steps
        .iter()
        .find(|step| step["run"].as_str() == Some("cargo xtask package --build-only"))
        .unwrap();
    assert_eq!(
        build["if"].as_str(),
        Some("steps.cache.outputs.cache-hit != 'true'"),
        "a cache still whole is built again"
    );

    let saved = systems_of(warm);
    let upgrade = workflow("windows-upgrade.yml");
    let mut readers = 0;
    for (name, workflow) in [("ci.yml", &ci), ("windows-upgrade.yml", &upgrade)] {
        for (job, body) in workflow["jobs"].as_hash().unwrap() {
            let job = job.as_str().unwrap();
            let reads = rust_caches(body, "")
                .iter()
                .any(|(_, step)| step["with"]["shared-key"].as_str() == Some("package-fast"));
            if !reads || job == "package-cache" {
                continue;
            }
            readers += 1;
            for system in systems_of(body) {
                assert!(
                    saved.contains(&system),
                    "{name}: {job} reads package-fast on {system}, which package-cache does not save"
                );
            }
        }
    }
    assert_eq!(
        readers, 2,
        "the package jobs and the Windows upgrade's build"
    );
}

#[test]
fn packages_take_their_profile_from_the_release_profile() {
    let ci = workflow("ci.yml");
    let env = &ci["jobs"]["package"]["env"];
    for name in [
        "CARGO_PROFILE_RELEASE_LTO",
        "CARGO_PROFILE_RELEASE_CODEGEN_UNITS",
        "CARGO_PROFILE_RELEASE_OPT_LEVEL",
    ] {
        let value = env[name].as_str().unwrap_or_default();
        assert!(
            value.contains("needs.changes.outputs.release-profile "),
            "the package job's {name} is `{value}`"
        );
    }
    let fast = ci["jobs"]["windows-upgrade"]["with"]["fast"]
        .as_str()
        .unwrap_or_default();
    assert_eq!(
        fast,
        "${{ needs.changes.outputs.release-profile != 'true' }}"
    );
}

#[test]
fn macos_release_builds_link_with_thin_lto() {
    let lto = |name: &str, job: &str| {
        workflow(name)["jobs"][job]["env"]["CARGO_PROFILE_RELEASE_LTO"]
            .as_str()
            .unwrap_or_default()
            .to_string()
    };
    let by_os = "matrix.os == 'macos-latest' && 'thin' || 'fat'";
    assert_eq!(
        lto("ci.yml", "package"),
        format!("${{{{ needs.changes.outputs.release-profile != 'true' && 'off' || {by_os} }}}}")
    );
    assert_eq!(lto("release.yml", "package"), format!("${{{{ {by_os} }}}}"));
    assert_eq!(lto("app-store-build.yml", "package"), "thin");
    assert_eq!(
        lto("windows-upgrade.yml", "build"),
        "${{ inputs.fast && 'off' || 'fat' }}"
    );
}

#[test]
fn asc_is_installed_at_its_pinned_release() {
    let workflows = crate::util::root().join(".github/workflows");
    let mut unpinned = Vec::new();
    for entry in std::fs::read_dir(&workflows).unwrap() {
        let path = entry.unwrap().path();
        let text = std::fs::read_to_string(&path).unwrap();
        let name = path.file_name().unwrap().to_string_lossy().to_string();
        let runs_asc = bash_steps(&text).iter().any(|(_, script)| {
            script
                .lines()
                .any(|line| line.trim_start().starts_with("asc "))
        });
        if text.contains("brew install asc")
            || (runs_asc && !text.contains("uses: ./.github/actions/install-asc"))
        {
            unpinned.push(name);
        }
    }
    unpinned.sort();
    assert!(
        unpinned.is_empty(),
        "asc not from install-asc in {unpinned:?}"
    );
}

fn holders_of(yaml: &yaml_rust2::Yaml, name: &str) -> Vec<yaml_rust2::Yaml> {
    use yaml_rust2::Yaml;
    match yaml {
        Yaml::Hash(map) => {
            let set_here = !yaml["env"][name].is_badvalue();
            set_here
                .then(|| yaml.clone())
                .into_iter()
                .chain(map.values().flat_map(|value| holders_of(value, name)))
                .collect()
        }
        Yaml::Array(items) => items
            .iter()
            .flat_map(|item| holders_of(item, name))
            .collect(),
        _ => Vec::new(),
    }
}

#[test]
fn only_the_headless_tests_use_the_binaries_their_build_made() {
    use kchess_testkit::build::USE_BUILT;
    let naming: Vec<_> = workflow_files()
        .into_iter()
        .map(|path| std::fs::read_to_string(path).unwrap())
        .filter(|text| text.contains(USE_BUILT))
        .collect();
    let [action] = naming.as_slice() else {
        panic!(
            "{} workflow files name {USE_BUILT}: only the headless-tests action may, so Linux \
             `check` still tests a service built without the test hooks (ADR 0065)",
            naming.len()
        );
    };
    assert_eq!(action.matches(USE_BUILT).count(), 1);
    let holders = holders_of(&parse(action), USE_BUILT);
    let [step] = holders.as_slice() else {
        panic!("{USE_BUILT} is set in no step's `env`");
    };
    let command = step["run"].as_str().expect("a step that runs the tests");
    let words: Vec<&str> = command.split_whitespace().collect();
    assert!(words.starts_with(&["cargo", "nextest", "run"]), "{command}");
    assert!(words.contains(&"--workspace"), "{command}");
    for package in ["kchess-service", "kchess-core", "kchess-cli"] {
        let excluded = words.windows(2).any(|pair| pair == ["--exclude", package])
            || words.contains(&format!("--exclude={package}").as_str());
        assert!(
            !excluded,
            "{command} leaves out {package}, whose build makes a binary the tests start"
        );
    }
}
