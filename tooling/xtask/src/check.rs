use std::io::Read;
use std::path::Path;
use std::process::Command;

use crate::members::{self, APP};
use crate::util::{Result, available, output, root, run, run_with, say};

const FLOORS: [(&str, f64); 3] = [("lines", 80.0), ("regions", 79.0), ("functions", 79.0)];

const UI_FLOORS: [(&str, f64); 3] = [("lines", 78.0), ("regions", 77.0), ("functions", 77.0)];

const UI_CRATE_FLOORS: [(&str, f64); 28] = [
    ("kchess-page-analysis", 77.0),
    ("kchess-page-books", 82.0),
    ("kchess-page-computer", 73.0),
    ("kchess-page-database", 85.0),
    ("kchess-page-editor", 77.0),
    ("kchess-page-friends", 78.0),
    ("kchess-page-history", 87.0),
    ("kchess-page-home", 79.0),
    ("kchess-page-insights", 73.0),
    ("kchess-page-local", 83.0),
    ("kchess-page-online", 70.0),
    ("kchess-page-openings", 75.0),
    ("kchess-page-players", 81.0),
    ("kchess-page-practice", 81.0),
    ("kchess-page-puzzles", 79.0),
    ("kchess-page-settings", 79.0),
    ("kchess-page-studies", 90.0),
    ("kchess-page-teams", 83.0),
    ("kchess-page-tournaments", 75.0),
    ("kchess-page-watch", 87.0),
    ("kchess-ui", 79.0),
    ("kchess-ui-app", 74.0),
    ("kchess-ui-audio", 63.0),
    ("kchess-ui-board", 75.0),
    ("kchess-ui-data", 73.0),
    ("kchess-ui-explorer", 89.0),
    ("kchess-ui-nav", 60.0),
    ("kchess-ui-reader", 52.0),
];

fn step(name: &str, work: impl FnOnce() -> Result) -> Result {
    say(&format!("Checking {name}…"));
    work().map_err(|cause| format!("{name}: {cause}"))
}

fn format() -> Result {
    run("cargo", &["fmt", "--all", "--check"])
}

fn clippy_workspace() -> Result {
    run(
        "cargo",
        &[
            "clippy",
            "--workspace",
            "--all-targets",
            "--features",
            "kchess-gpui/bench",
            "--locked",
            "--",
            "-D",
            "warnings",
        ],
    )?;
    run(
        "cargo",
        &[
            "clippy", "-p", APP, "--bin", "KChess", "--locked", "--", "-D", "warnings",
        ],
    )
}

fn lints() -> Result {
    format()?;
    clippy_workspace()
}

#[cfg(test)]
const DENY_UNWRAP: &str = "#![cfg_attr(not(test), deny(clippy::unwrap_used, clippy::expect_used))]";

#[cfg(test)]
fn unwrap_free_roots(metadata: &serde_json::Value) -> Vec<String> {
    let repo = Path::new(metadata["workspace_root"].as_str().unwrap_or_default());
    let shipped: Vec<&str> = members::shipped().collect();
    let mut roots = Vec::new();
    for package in metadata["packages"].as_array().into_iter().flatten() {
        let name = package["name"].as_str().unwrap_or_default();
        if members::role(name) == members::Role::TestSupport {
            continue;
        }
        for target in package["targets"].as_array().into_iter().flatten() {
            let kind = target["kind"][0].as_str().unwrap_or_default();
            if kind == "lib" || (kind == "bin" && shipped.contains(&name)) {
                let path = Path::new(target["src_path"].as_str().unwrap_or_default());
                let relative = path.strip_prefix(repo).unwrap_or(path);
                roots.push(relative.to_string_lossy().replace('\\', "/"));
            }
        }
    }
    roots
}

fn nextest() -> bool {
    available("cargo", &["nextest", "--version"])
}

fn test_commands(packages: &[String], nextest: bool) -> Vec<Vec<String>> {
    let app = packages.is_empty() || packages.iter().any(|package| package == APP);
    let others: Vec<&String> = packages.iter().filter(|package| *package != APP).collect();
    let mut commands = Vec::new();
    if packages.is_empty() || !others.is_empty() {
        let mut command: Vec<String> = if nextest {
            ["nextest", "run", "--locked", "--no-tests=warn"]
                .map(String::from)
                .to_vec()
        } else {
            ["test", "--locked"].map(String::from).to_vec()
        };
        if packages.is_empty() {
            command.extend(["--workspace", "--exclude", APP].map(String::from));
        }
        for package in others {
            command.extend(["-p".to_string(), package.clone()]);
        }
        commands.push(command);
    }
    if app {
        commands.push(["test", "--locked", "-p", APP].map(String::from).to_vec());
    }
    commands
}

fn run_tests(packages: &[String]) -> Result {
    let nextest = nextest();
    if !nextest {
        say(
            "cargo-nextest is not installed (`cargo install cargo-nextest`): running `cargo test`.",
        );
    }
    for args in test_commands(packages, nextest) {
        run_with(Command::new("cargo").args(&args))?;
    }
    Ok(())
}

fn run_tests_slowly(packages: &[String], slow: &crate::slow::Slow, base: &str) -> Result {
    let nextest = nextest();
    let commands = test_commands(packages, nextest);
    for args in &commands {
        let mut build = args.clone();
        build.push("--no-run".to_string());
        run_with(Command::new("cargo").args(&build))?;
    }
    crate::slow::announce(slow);
    for args in &commands {
        run_with(&mut crate::slow::command(args))?;
    }
    let tests = crate::slow::changed_tests(&root(), base)?;
    if tests.is_empty() {
        say("No test changed since main: nothing to repeat.");
        return Ok(());
    }
    say(&format!(
        "Repeating {} changed test(s) {} times: {}",
        tests.len(),
        slow.repeat,
        tests.join(", ")
    ));
    for args in crate::slow::repeat_commands(packages, &tests, slow.repeat, nextest) {
        run_with(&mut crate::slow::command(&args))?;
    }
    Ok(())
}

fn uncovered(app: bool) -> Vec<String> {
    members::uncovered()
        .filter(|package| {
            app || matches!(
                members::role(package),
                members::Role::Tooling | members::Role::TestSupport
            )
        })
        .map(|package| package.to_string())
        .collect()
}

pub fn ui_tests(_: &[String]) -> Result {
    if available("cargo", &["llvm-cov", "--version"]) {
        coverage(&UI)
    } else {
        say(
            "cargo-llvm-cov is not installed: running the UI crates' tests without their coverage gate (CI runs it).",
        );
        let packages: Vec<String> = members::ui().map(str::to_string).collect();
        run_tests(&packages)
    }
}

fn tests(app: bool) -> Result {
    if available("cargo", &["llvm-cov", "--version"]) {
        coverage(&WORKSPACE)?;
        run_tests(&uncovered(app))?;
    } else {
        say(
            "cargo-llvm-cov is not installed: running the tests without the coverage gate (CI runs it).",
        );
        if app {
            run_tests(&[])?;
        } else {
            let others: Vec<String> = workspace_packages()?
                .members
                .into_iter()
                .filter(|name| name != APP)
                .collect();
            run_tests(&others)?;
        }
    }
    Ok(())
}

const COVERAGE_TOOLS: [&str; 3] = ["component", "add", "llvm-tools-preview"];

struct Gate {
    name: &'static str,
    packages: fn() -> Vec<&'static str>,
    floors: [(&'static str, f64); 3],
    crate_floors: &'static [(&'static str, f64)],
    report: &'static str,
}

const WORKSPACE: Gate = Gate {
    name: "Rust",
    packages: covered_packages,
    floors: FLOORS,
    crate_floors: &[],
    report: "summary.json",
};

const UI: Gate = Gate {
    name: "UI crates'",
    packages: ui_packages,
    floors: UI_FLOORS,
    crate_floors: &UI_CRATE_FLOORS,
    report: "ui-summary.json",
};

fn covered_packages() -> Vec<&'static str> {
    let mut args = vec!["--workspace"];
    for package in members::uncovered() {
        args.extend(["--exclude", package]);
    }
    args
}

fn ui_packages() -> Vec<&'static str> {
    members::ui().flat_map(|package| ["-p", package]).collect()
}

fn coverage_commands<'a>(
    nextest: bool,
    packages: &[&'a str],
    report: &'a str,
) -> [(&'static str, Vec<&'a str>); 2] {
    [
        ("rustup", COVERAGE_TOOLS.to_vec()),
        ("cargo", coverage_args(nextest, packages, report)),
    ]
}

fn coverage_args<'a>(nextest: bool, packages: &[&'a str], report: &'a str) -> Vec<&'a str> {
    let mut args = vec!["llvm-cov"];
    if nextest {
        args.push("nextest");
    }
    args.extend_from_slice(packages);
    args.extend([
        "--locked",
        "--failure-mode",
        "all",
        "--summary-only",
        "--json",
        "--output-path",
        report,
    ]);
    args
}

fn coverage(gate: &Gate) -> Result {
    let report = root().join("test-results/rust-coverage").join(gate.report);
    std::fs::create_dir_all(report.parent().unwrap_or(&root()))
        .map_err(|cause| cause.to_string())?;
    let path = report.to_string_lossy().to_string();
    let packages = (gate.packages)();
    for (program, args) in coverage_commands(nextest(), &packages, &path) {
        run(program, &args)?;
    }
    let text = std::fs::read_to_string(&report).map_err(|cause| cause.to_string())?;
    let summary: serde_json::Value =
        serde_json::from_str(&text).map_err(|cause| cause.to_string())?;
    let (measured, mut below) = against_floors(&summary["data"][0]["totals"], &gate.floors)?;
    say(&format!("{} coverage: {}.", gate.name, measured.join(", ")));
    let (crates, crates_below) =
        crates_against_floors(&summary["data"][0]["files"], gate.crate_floors)?;
    if !crates.is_empty() {
        say(&format!("Each crate's lines: {}.", crates.join(", ")));
    }
    below.extend(crates_below);
    if below.is_empty() {
        Ok(())
    } else {
        Err(below.join("; "))
    }
}

fn against_floors(
    totals: &serde_json::Value,
    floors: &[(&str, f64)],
) -> Result<(Vec<String>, Vec<String>)> {
    let mut below = Vec::new();
    let mut measured = Vec::new();
    for (metric, floor) in floors {
        let percent = totals[metric]["percent"]
            .as_f64()
            .ok_or_else(|| format!("The coverage report has no {metric}."))?;
        measured.push(format!("{metric} {percent:.2}%"));
        if percent < *floor {
            below.push(format!(
                "{metric} coverage {percent:.2}% is below the {floor}% floor"
            ));
        }
    }
    Ok((measured, below))
}

fn crates_against_floors(
    files: &serde_json::Value,
    floors: &[(&str, f64)],
) -> Result<(Vec<String>, Vec<String>)> {
    let mut lines = std::collections::BTreeMap::<&str, (u64, u64)>::new();
    for file in files.as_array().map(Vec::as_slice).unwrap_or_default() {
        let name = file["filename"]
            .as_str()
            .unwrap_or_default()
            .replace('\\', "/");
        let Some((package, _)) = floors
            .iter()
            .find(|(package, _)| name.contains(&format!("/crates/{package}/")))
        else {
            continue;
        };
        let summary = &file["summary"]["lines"];
        let entry = lines.entry(package).or_default();
        entry.0 += summary["covered"].as_u64().unwrap_or_default();
        entry.1 += summary["count"].as_u64().unwrap_or_default();
    }
    let mut measured = Vec::new();
    let mut below = Vec::new();
    for (package, floor) in floors {
        let (covered, count) = lines
            .get(package)
            .copied()
            .filter(|(_, count)| *count > 0)
            .ok_or_else(|| format!("The coverage report has no lines of {package}."))?;
        let percent = 100.0 * covered as f64 / count as f64;
        measured.push(format!("{package} {percent:.2}%"));
        if percent < *floor {
            below.push(format!(
                "{package}'s line coverage {percent:.2}% is below its {floor}% floor"
            ));
        }
    }
    Ok((measured, below))
}

pub fn check(args: &[String]) -> Result {
    let app = with_app_tests(args);
    crate::sweep::build_folder(false)?;
    gpui_libraries()?;
    step("format and lints", lints)?;
    step("notices", crate::licenses::check_notices)?;
    step("workspace hack", crate::hack::check)?;
    step("fuzz targets", fuzz_targets)?;
    step("icons", crate::icons::check)?;
    step("release metadata", crate::release::verify)?;
    step("tests", || tests(app))?;
    say("`check` passed.");
    Ok(())
}

fn with_app_tests(args: &[String]) -> bool {
    !args.iter().any(|arg| arg == "--without-app-tests")
}

fn fuzz_targets() -> Result {
    let target = root().join("target/fuzz");
    run(
        "cargo",
        &[
            "check",
            "--manifest-path",
            "fuzz/Cargo.toml",
            "--bins",
            "--locked",
            "--target-dir",
            &target.to_string_lossy(),
        ],
    )
    .map_err(|cause| {
        format!("{cause}\nWhen fuzz/Cargo.lock is out of date, `cargo xtask hack` writes it.")
    })
}

const FUZZED: [&str; 2] = ["kchess-domain", "kchess-readers"];

fn package_of(file: &str) -> Option<String> {
    package_in(&root(), file)
}

fn package_in(repo: &Path, file: &str) -> Option<String> {
    let mut dir = std::path::Path::new(file).parent();
    while let Some(current) = dir {
        let manifest = repo.join(current).join("Cargo.toml");
        if let Ok(text) = std::fs::read_to_string(&manifest)
            && let Some(name) = text
                .lines()
                .skip_while(|line| line.trim() != "[package]")
                .find_map(|line| line.trim().strip_prefix("name = "))
        {
            return Some(name.trim_matches('"').to_string());
        }
        dir = current.parent();
    }
    None
}

#[derive(Debug, PartialEq)]
enum Scope {
    Nothing,
    Lints,
    Everything,
    Packages(Vec<String>),
}

const EVERYTHING: [&str; 5] = [
    "Cargo.toml",
    "Cargo.lock",
    "rust-toolchain.toml",
    ".config/nextest.toml",
    "tooling/macos-dev-runner.sh",
];

const LINT_SETTINGS: [&str; 4] = [
    "rustfmt.toml",
    ".rustfmt.toml",
    "clippy.toml",
    ".clippy.toml",
];

const READ_BY_XTASK: [&str; 3] = ["apps/", "crates/", "tooling/"];

fn scope_of(file: &str, package: Option<String>) -> Scope {
    if EVERYTHING.contains(&file) || file.starts_with(".cargo/") {
        return Scope::Everything;
    }
    if LINT_SETTINGS.contains(&file) {
        return Scope::Lints;
    }
    let mut packages: Vec<String> = package.into_iter().collect();
    if is_workflow(file)
        || (file.ends_with(".rs") && READ_BY_XTASK.iter().any(|dir| file.starts_with(dir)))
    {
        packages.push("xtask".into());
    }
    if packages.is_empty() {
        Scope::Nothing
    } else {
        Scope::Packages(packages)
    }
}

#[derive(Debug, PartialEq)]
enum Selection {
    Nothing,
    Lints,
    Packages(Vec<String>),
    Everything,
}

fn select(scopes: &[Scope], packages: &Packages) -> Selection {
    if scopes.contains(&Scope::Everything) {
        return Selection::Everything;
    }
    let changed: Vec<String> = scopes
        .iter()
        .filter_map(|scope| match scope {
            Scope::Packages(names) => Some(names.clone()),
            _ => None,
        })
        .flatten()
        .collect();
    let members: Vec<String> = with_dependents(&changed, &packages.uses)
        .into_iter()
        .filter(|name| packages.members.contains(name))
        .collect();
    if !members.is_empty() {
        Selection::Packages(members)
    } else if scopes.contains(&Scope::Lints) {
        Selection::Lints
    } else {
        Selection::Nothing
    }
}

impl Selection {
    fn tests(&self, package: &str) -> bool {
        match self {
            Selection::Everything => true,
            Selection::Packages(packages) => packages.iter().any(|name| name == package),
            Selection::Nothing | Selection::Lints => false,
        }
    }
}

type Check = fn() -> Result;

fn steps_for(files: &[String], selection: &Selection) -> Vec<(&'static str, Check)> {
    let any = |reads: fn(&str) -> bool| files.iter().any(|file| reads(file));
    let mut steps: Vec<(&'static str, Check)> = Vec::new();
    if any(crate::licenses::reads) {
        steps.push(("notices", crate::licenses::check_notices));
    }
    if any(crate::hack::reads) {
        steps.push(("workspace hack", crate::hack::check));
    }
    if any(crate::gpui_lints::reads) {
        steps.push(("GPUI lints", || crate::gpui_lints::check(&root())));
    }
    if any(|file| file.starts_with("fuzz/")) || FUZZED.iter().any(|fuzzed| selection.tests(fuzzed))
    {
        steps.push(("fuzz targets", fuzz_targets));
    }
    steps
}

fn changed_files(repo: &Path, base: &str, uncommitted: bool) -> Result<Vec<String>> {
    let range = if uncommitted {
        base.to_string()
    } else {
        format!("{base}..HEAD")
    };
    let git = |args: &[&str]| crate::util::git(repo, args, &[0]);
    let mut files: Vec<String> = git(&["diff", "--name-only", "--no-renames", &range])?
        .lines()
        .map(str::to_string)
        .collect();
    if uncommitted {
        files.extend(
            git(&["ls-files", "--others", "--exclude-standard"])?
                .lines()
                .map(str::to_string),
        );
    }
    Ok(files)
}

const GPUI_LIBRARIES: [(&str, &str); 8] = [
    ("alsa", "libasound2-dev"),
    ("fontconfig", "libfontconfig-dev"),
    ("wayland-client", "libwayland-dev"),
    ("x11-xcb", "libx11-xcb-dev"),
    ("xcb", "libxcb1-dev"),
    ("xkbcommon", "libxkbcommon-dev"),
    ("xkbcommon-x11", "libxkbcommon-x11-dev"),
    ("vulkan", "libvulkan-dev"),
];

fn missing_gpui_libraries(found: impl Fn(&str) -> bool) -> Vec<&'static str> {
    GPUI_LIBRARIES
        .iter()
        .filter(|(library, _)| !found(library))
        .map(|(_, package)| *package)
        .collect()
}

fn gpui_libraries() -> Result {
    if !cfg!(target_os = "linux") {
        return Ok(());
    }
    let missing = missing_gpui_libraries(|library| {
        Command::new("pkg-config")
            .args(["--exists", library])
            .status()
            .is_ok_and(|status| status.success())
    });
    if missing.is_empty() {
        return Ok(());
    }
    Err(format!(
        "the app (GPUI) cannot build here: its system libraries are missing. Install them with\n  \
         sudo apt-get install -y pkg-config {}",
        missing.join(" ")
    ))
}

pub fn fast(args: &[String]) -> Result {
    let slow = crate::slow::parse(args)?;
    crate::sweep::build_folder(false)?;
    let base = crate::util::merge_base(&root())?;
    let files = changed_files(&root(), &base, true)?;
    let scopes: Vec<Scope> = files
        .iter()
        .map(|file| scope_of(file, package_of(file)))
        .collect();
    let selection = select(&scopes, &workspace_packages()?);
    for (name, check) in steps_for(&files, &selection) {
        step(name, check)?;
    }
    if selection == Selection::Nothing {
        say("No change since main reaches the workspace's build.");
        return Ok(());
    }
    gpui_libraries()?;
    step("format", format)?;
    step("lints", clippy_workspace)?;
    let packages = match selection {
        Selection::Everything => Vec::new(),
        Selection::Packages(packages) => packages,
        Selection::Nothing | Selection::Lints => return Ok(()),
    };
    let name = if packages.is_empty() {
        "tests".to_string()
    } else {
        format!("tests of {}", packages.join(", "))
    };
    match slow {
        Some(slow) => step(&format!("{name}, slowly"), || {
            run_tests_slowly(&packages, &slow, &base)
        }),
        None => step(&name, || run_tests(&packages)),
    }
}

#[derive(Debug, Default)]
struct Packages {
    members: Vec<String>,
    uses: Vec<(String, Vec<String>)>,
}

pub fn members() -> Result<Vec<String>> {
    let text = output(
        "cargo",
        &["metadata", "--no-deps", "--format-version", "1", "--locked"],
    )?;
    let metadata: serde_json::Value =
        serde_json::from_str(&text).map_err(|cause| cause.to_string())?;
    Ok(packages_in(&metadata).members)
}

fn workspace_packages() -> Result<Packages> {
    let text = output("cargo", &["metadata", "--format-version", "1", "--locked"])?;
    let metadata: serde_json::Value =
        serde_json::from_str(&text).map_err(|cause| cause.to_string())?;
    Ok(packages_in(&metadata))
}

fn packages_in(metadata: &serde_json::Value) -> Packages {
    let names: std::collections::HashMap<&str, &str> = metadata["packages"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|package| Some((package["id"].as_str()?, package["name"].as_str()?)))
        .collect();
    let name = |id: &serde_json::Value| id.as_str().and_then(|id| names.get(id)).copied();
    let members = metadata["workspace_members"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(name)
        .map(str::to_string)
        .collect();
    let uses = metadata["resolve"]["nodes"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|node| {
            let uses = node["deps"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|dependency| name(&dependency["pkg"]))
                .map(str::to_string)
                .collect();
            Some((name(&node["id"])?.to_string(), uses))
        })
        .collect();
    Packages { members, uses }
}

fn with_dependents(changed: &[String], dependencies: &[(String, Vec<String>)]) -> Vec<String> {
    let mut packages = changed.to_vec();
    loop {
        let before = packages.len();
        for (name, uses) in dependencies {
            if !packages.contains(name) && uses.iter().any(|used| packages.contains(used)) {
                packages.push(name.clone());
            }
        }
        if packages.len() == before {
            break;
        }
    }
    packages.sort();
    packages.dedup();
    packages
}

pub fn main_pushes(input: &str) -> Vec<(String, String)> {
    input
        .lines()
        .filter_map(|line| {
            let fields: Vec<&str> = line.split_whitespace().collect();
            let [local_ref, local_sha, remote_ref, ..] = fields.as_slice() else {
                return None;
            };
            (*remote_ref == "refs/heads/main" && !local_sha.bytes().all(|b| b == b'0'))
                .then(|| ((*local_ref).to_string(), (*local_sha).to_string()))
        })
        .collect()
}

pub fn push_problem(pushes: &[(String, String)], head: &str, status: &str) -> Option<String> {
    if let Some((reference, sha)) = pushes.iter().find(|(_, sha)| sha != head) {
        return Some(format!(
            "{reference} ({}) is not the checked-out HEAD; check it out to verify it.",
            &sha[..sha.len().min(12)]
        ));
    }
    (!status.trim().is_empty()).then(|| {
        format!(
            "the working tree has uncommitted or untracked files, which `cargo xtask check` would include:\n{}",
            status.trim_end()
        )
    })
}

pub fn pre_push() -> Result {
    let mut input = String::new();
    std::io::stdin()
        .read_to_string(&mut input)
        .map_err(|cause| cause.to_string())?;
    let pushes = main_pushes(&input);
    if pushes.is_empty() {
        return Ok(());
    }
    if std::env::var("KCHESS_SKIP_PRE_PUSH").as_deref() == Ok("1") {
        say("KCHESS_SKIP_PRE_PUSH=1: pushing to main without `cargo xtask check`.");
        return Ok(());
    }
    let head = output("git", &["rev-parse", "HEAD"])?;
    let status = output(
        "git",
        &["status", "--porcelain", "--untracked-files=normal"],
    )?;
    if let Some(problem) = push_problem(&pushes, head.trim(), &status) {
        return Err(format!(
            "Push to main refused: {problem}\nSkip on purpose with KCHESS_SKIP_PRE_PUSH=1 git push …"
        ));
    }
    say("Pushing to main: running `cargo xtask check`…");
    check(&[]).map_err(|cause| format!("Push to main refused: {cause}"))
}

pub fn install_hooks() -> Result {
    let current = output("git", &["config", "--get", "core.hooksPath"]).unwrap_or_default();
    if !current.trim().is_empty() && current.trim() != ".githooks" {
        say(&format!(
            "core.hooksPath is {}; leaving it.",
            current.trim()
        ));
        return Ok(());
    }
    run("git", &["config", "core.hooksPath", ".githooks"])
}

fn is_workflow(file: &str) -> bool {
    file.starts_with(".github/workflows/") || file.starts_with(".github/actions/")
}

const RUST_CACHE_KEY_DIRS: [&str; 3] = [
    "vendor/",
    ".github/actions/rust-cache/",
    ".github/actions/vendor-gpui/",
];

const RUST_CACHE_KEY_VARIABLES: [&str; 6] = ["CARGO", "CC", "CFLAGS", "CXX", "CMAKE", "RUST"];

fn rust_cache_key_variables(text: &str) -> Vec<String> {
    let named = |line: &str| {
        line.split(|c: char| !(c.is_ascii_alphanumeric() || c == '_' || c == ':' || c == '='))
            .filter_map(|word| word.split_once([':', '=']).map(|(name, _)| name))
            .any(|name| {
                !name.is_empty()
                    && !name.contains(|c: char| c.is_ascii_lowercase())
                    && RUST_CACHE_KEY_VARIABLES
                        .iter()
                        .any(|prefix| name.starts_with(prefix))
            })
    };
    let mut lines: Vec<String> = text
        .lines()
        .map(str::trim)
        .filter(|line| !line.starts_with('#') && named(line))
        .map(str::to_string)
        .collect();
    lines.sort();
    lines
}

fn toolchain_channel(text: &str) -> Vec<&str> {
    text.lines()
        .map(str::trim)
        .filter(|line| line.starts_with("channel"))
        .collect()
}

fn empties_rust_caches(file: &str, old: Option<&str>, new: Option<&str>) -> bool {
    let (old, new) = (old.unwrap_or_default(), new.unwrap_or_default());
    if RUST_CACHE_KEY_DIRS.iter().any(|dir| file.starts_with(dir)) {
        true
    } else if file == "rust-toolchain.toml" {
        toolchain_channel(old) != toolchain_channel(new)
    } else if is_workflow(file) {
        rust_cache_key_variables(old) != rust_cache_key_variables(new)
    } else {
        false
    }
}

pub fn is_document(file: &str) -> bool {
    file.starts_with("docs/")
        || file.starts_with("site/")
        || (!file.contains('/') && file.ends_with(".md") && !crate::licenses::reads(file))
}

const PACKAGING_FILES: [&str; 8] = [
    "rust-toolchain.toml",
    ".cargo/config.toml",
    "apps/gpui/build.rs",
    "crates/kchess-upstream/src/stockfish.rs",
    "tooling/windows-upgrade-test.ps1",
    ".github/workflows/ci.yml",
    ".github/workflows/release.yml",
    ".github/workflows/windows-upgrade.yml",
];

const PARTLY_PACKAGING: [&str; 2] = ["Cargo.toml", "Cargo.lock"];

fn changes_packaging(file: &str, old: Option<&str>, new: Option<&str>) -> bool {
    let (Some(old), Some(new)) = (old, new) else {
        return true;
    };
    if file == "Cargo.lock" {
        outside_packages(old) != outside_packages(new)
    } else {
        packaging_lines(old) != packaging_lines(new)
    }
}

fn packaging_lines(manifest: &str) -> Vec<(String, String)> {
    let mut section = String::new();
    let mut in_members = false;
    let mut lines = Vec::new();
    for line in manifest.lines().map(str::trim) {
        if in_members {
            in_members = !line.contains(']');
            continue;
        }
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        if line.starts_with('[') {
            section = line.to_string();
            continue;
        }
        if section == "[workspace]" && line.starts_with("members") {
            in_members = !line.contains(']');
            continue;
        }
        let member_path = section == "[workspace.dependencies]"
            && line
                .split_once('=')
                .map(|(_, value)| value.trim())
                .and_then(|value| value.strip_prefix('{')?.strip_suffix('}'))
                .is_some_and(|table| {
                    let table = table.trim();
                    table.starts_with("path") && !table.contains(',')
                });
        if member_path || section.starts_with("[workspace.lints") {
            continue;
        }
        lines.push((section.clone(), line.to_string()));
    }
    lines.sort();
    lines
}

fn outside_packages(lock: &str) -> Vec<String> {
    let mut packages: Vec<String> = lock
        .split("[[package]]")
        .filter(|block| block.lines().any(|line| line.starts_with("source = ")))
        .map(|block| {
            block
                .lines()
                .filter(|line| {
                    ["name = ", "version = ", "source = ", "checksum = "]
                        .iter()
                        .any(|key| line.starts_with(key))
                })
                .collect::<Vec<_>>()
                .join("\n")
        })
        .collect();
    packages.sort();
    packages
}

const PACKAGING_DIRS: [&str; 5] = [
    "apps/gpui/build/",
    "crates/kchess-voice/",
    "crates/kchess-delta/",
    "tooling/xtask/src/package/",
    ".github/actions/",
];

fn packaging_modules(repo: &Path) -> Result<Vec<String>> {
    let src = repo.join("tooling/xtask/src");
    let mut files: Vec<std::path::PathBuf> = std::fs::read_dir(src.join("package"))
        .map_err(|cause| cause.to_string())?
        .flatten()
        .map(|entry| entry.path())
        .chain([src.join("deltas.rs")])
        .collect();
    let mut modules = vec!["deltas".to_string()];
    while let Some(file) = files.pop() {
        let text = std::fs::read_to_string(&file).map_err(|cause| cause.to_string())?;
        let text = code_before_tests(&text);
        for (at, _) in text.match_indices("crate::") {
            let rest = &text[at + "crate::".len()..];
            let names: Vec<&str> = match rest.strip_prefix('{') {
                Some(list) => list
                    .split('}')
                    .next()
                    .unwrap_or_default()
                    .split(',')
                    .map(|name| name.split("::").next().unwrap_or_default().trim())
                    .collect(),
                None => rest
                    .split(|c: char| !c.is_alphanumeric() && c != '_')
                    .next()
                    .into_iter()
                    .collect(),
            };
            for name in names {
                let path = src.join(format!("{name}.rs"));
                if name != "package" && path.is_file() && !modules.iter().any(|m| m == name) {
                    modules.push(name.to_string());
                    files.push(path);
                }
            }
        }
    }
    modules.sort();
    Ok(modules)
}

fn code_before_tests(text: &str) -> &str {
    text.find("#[cfg(test)]\nmod tests")
        .map_or(text, |at| &text[..at])
}

fn is_packaging(file: &str, modules: &[String]) -> bool {
    if let Some((action, _)) = file
        .strip_prefix(".github/actions/")
        .and_then(|path| path.split_once('/'))
        && matches!(
            action,
            "engines"
                | "headless-tests"
                | "install-asc"
                | "install-tools"
                | "scheduled-report"
                | "vendor-gpui"
                | "windows-linker"
        )
    {
        return false;
    }
    PACKAGING_FILES.contains(&file)
        || PACKAGING_DIRS.iter().any(|dir| file.starts_with(dir))
        || file
            .strip_prefix("tooling/xtask/src/")
            .and_then(|name| name.strip_suffix(".rs"))
            .is_some_and(|name| modules.iter().any(|module| module == name))
}

const MACOS_FILES: [&str; 2] = ["rust-toolchain.toml", ".cargo/config.toml"];

const MACOS_EXTENSIONS: [&str; 5] = ["swift", "m", "mm", "plist", "entitlements"];

const MACOS_CODE: [&str; 2] = ["target_os = \"macos\"", "target_vendor = \"apple\""];

fn names_macos(file: &str) -> bool {
    let lower = file.to_lowercase();
    is_workflow(file)
        || file.starts_with("vendor/")
        || MACOS_FILES.contains(&file)
        || lower
            .rsplit_once('.')
            .is_some_and(|(_, extension)| MACOS_EXTENSIONS.contains(&extension))
        || lower
            .split(|c: char| !c.is_ascii_alphanumeric())
            .any(|word| word == "macos" || word == "mac")
}

fn may_hold_macos_code(file: &str) -> bool {
    file.ends_with(".rs") || file.ends_with(".toml")
}

fn is_macos_code(text: &str) -> bool {
    MACOS_CODE.iter().any(|mark| text.contains(mark))
}

pub fn scope(args: &[String]) -> Result {
    let base = args
        .first()
        .ok_or("scope needs the commit to compare with.")?;
    print!("{}", scope_report(&root(), base)?);
    Ok(())
}

fn scope_report(repo: &Path, base: &str) -> Result<String> {
    let files = changed_files(repo, base, false)?;
    let modules = packaging_modules(repo)?;
    let code = files.iter().any(|file| !is_document(file));
    let build = files
        .iter()
        .any(|file| scope_of(file, package_in(repo, file)) != Scope::Nothing);
    let at = |commit: &str, file: &str| {
        crate::util::git(repo, &["show", &format!("{commit}:{file}")], &[0]).ok()
    };
    let packaging = files.iter().any(|file| {
        if PARTLY_PACKAGING.contains(&file.as_str()) {
            changes_packaging(file, at(base, file).as_deref(), at("HEAD", file).as_deref())
        } else {
            is_packaging(file, &modules)
        }
    });
    let macos = files.iter().any(|file| {
        !is_document(file) && names_macos(file)
            || (may_hold_macos_code(file)
                && [base, "HEAD"]
                    .iter()
                    .filter_map(|commit| at(commit, file))
                    .any(|text| is_macos_code(&text)))
    });
    let rust_caches = files.iter().any(|file| {
        empties_rust_caches(file, at(base, file).as_deref(), at("HEAD", file).as_deref())
    });
    Ok(format!(
        "code={code}\nbuild={build}\npackaging={packaging}\nrust-caches={rust_caches}\nmacos={macos}\n"
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_install_action_has_them() {
        let action =
            std::fs::read_to_string(root().join(".github/actions/install-gpui-libs/action.yml"))
                .expect("the install action");
        for (_, package) in GPUI_LIBRARIES {
            assert!(
                action.contains(package),
                "install-gpui-libs installs {package}"
            );
        }
    }

    #[test]
    fn a_change_runs_each_step_that_reads_it() {
        let steps = |files: &[&str], selection: Selection| {
            let files: Vec<String> = files.iter().map(|file| file.to_string()).collect();
            steps_for(&files, &selection)
                .into_iter()
                .map(|(name, _)| name)
                .collect::<Vec<_>>()
        };
        let both = ["notices", "workspace hack"];
        assert_eq!(
            steps(&["crates/kchess-core/Cargo.toml"], Selection::Nothing),
            both
        );
        assert_eq!(steps(&["Cargo.lock"], Selection::Nothing), both);
        assert_eq!(
            steps(&["THIRD_PARTY_NOTICES.md"], Selection::Nothing),
            ["notices"]
        );
        assert_eq!(
            steps(&[".github/dependabot.yml"], Selection::Nothing),
            ["workspace hack"]
        );
        assert_eq!(
            steps(&[".config/hakari.toml"], Selection::Nothing),
            ["workspace hack"]
        );
        assert_eq!(
            steps(&["fuzz/fuzz_targets/pgn.rs"], Selection::Nothing),
            ["fuzz targets"]
        );
        assert_eq!(
            steps(
                &["crates/kchess-domain/src/tree.rs"],
                Selection::Packages(vec!["kchess-domain".into(), "kchess-core".into()])
            ),
            ["fuzz targets"]
        );
        assert_eq!(
            steps(
                &["crates/kchess-readers/src/chesscom.rs"],
                Selection::Packages(vec!["kchess-readers".into(), "kchess-core".into()])
            ),
            ["fuzz targets"]
        );
        assert_eq!(steps(&[], Selection::Everything), ["fuzz targets"]);
        assert!(
            steps(
                &["crates/kchess-core/src/core.rs", "docs/releasing.md"],
                Selection::Packages(vec!["kchess-core".into()])
            )
            .is_empty()
        );
    }

    #[test]
    fn scope_tells_documents_and_packaging_apart() {
        for file in [
            "docs/releasing.md",
            "site/index.html",
            "AGENTS.md",
            "README.md",
        ] {
            assert!(is_document(file), "{file}");
            assert_eq!(scope_of(file, package_of(file)), Scope::Nothing, "{file}");
        }
        for file in [
            "THIRD_PARTY_NOTICES.md",
            "apps/gpui/WHATS_NEW.md",
            "apps/gpui/whats-new/missed-puzzles-return.added.md",
            "deny.toml",
        ] {
            assert!(!is_document(file), "{file}");
        }
        let item = "apps/gpui/whats-new/missed-puzzles-return.added.md";
        assert_eq!(
            scope_of(item, package_of(item)),
            Scope::Packages(vec!["kchess-gpui".into()])
        );
        let modules = packaging_modules(&root()).unwrap();
        for module in ["deltas", "fairy", "pinned", "util", "voice"] {
            assert!(modules.iter().any(|m| m == module), "{module}: {modules:?}");
        }
        for file in [
            "tooling/xtask/src/package/mac.rs",
            "tooling/xtask/src/util.rs",
            "crates/kchess-delta/src/lib.rs",
            "crates/kchess-voice/src/main.rs",
            "crates/kchess-upstream/src/stockfish.rs",
            ".cargo/config.toml",
            ".github/actions/install-nsis/action.yml",
            ".github/actions/restore-release-binaries/action.yml",
            ".github/actions/rust-cache/action.yml",
            ".github/actions/snap/action.yml",
            ".github/workflows/release.yml",
        ] {
            assert!(is_packaging(file, &modules), "{file}");
        }
        for file in [
            "crates/kchess-ui-explorer/src/lib.rs",
            "tooling/xtask/src/bench.rs",
            "docs/releasing.md",
            ".github/workflows/fuzz.yml",
            ".github/actions/engines/action.yml",
            ".github/actions/headless-tests/action.yml",
            ".github/actions/install-asc/action.yml",
            ".github/actions/install-tools/action.yml",
            ".github/actions/scheduled-report/action.yml",
            ".github/actions/vendor-gpui/action.yml",
            ".github/actions/windows-linker/action.yml",
        ] {
            assert!(!is_packaging(file, &modules), "{file}");
        }
    }

    #[test]
    fn scope_tells_what_main_s_rust_caches_are_restored_by() {
        let job =
            "    env:\n      CARGO_PROFILE_RELEASE_OPT_LEVEL: '1'\n      NEXTEST_PROFILE: ci\n";
        for (file, old, new) in [
            ("vendor/gpui-component/README.md", Some("a"), Some("b")),
            ("vendor/gpui/src/window.rs", None, Some("")),
            (
                ".github/actions/rust-cache/action.yml",
                Some("a"),
                Some("b"),
            ),
            (
                ".github/actions/vendor-gpui/action.yml",
                Some("a"),
                Some("b"),
            ),
            (
                "rust-toolchain.toml",
                Some("channel = \"1.100.0\"\n"),
                Some("channel = \"1.100.1\"\n"),
            ),
            (
                ".github/workflows/ci.yml",
                Some(job),
                Some("    env:\n      CARGO_PROFILE_RELEASE_OPT_LEVEL: '2'\n"),
            ),
            (
                ".github/actions/windows-linker/action.yml",
                Some("run: true\n"),
                Some(
                    "run: echo \"CARGO_TARGET_X86_64_PC_WINDOWS_MSVC_LINKER=rust-lld.exe\" >> \"$GITHUB_ENV\"\n",
                ),
            ),
            (".github/workflows/windows-upgrade.yml", None, Some(job)),
        ] {
            assert!(empties_rust_caches(file, old, new), "{file}");
        }
        for (file, old, new) in [
            ("Cargo.lock", Some("a"), Some("b")),
            ("Cargo.toml", Some("a"), Some("b")),
            ("crates/kchess-core/Cargo.toml", Some("a"), Some("b")),
            (".cargo/config.toml", Some("a"), Some("b")),
            ("fuzz/Cargo.lock", Some("a"), Some("b")),
            ("crates/kchess-core/src/core.rs", Some("a"), Some("b")),
            ("docs/adr/0152-rust-caches.md", Some("a"), Some("b")),
            (".github/actions/xtask/action.yml", Some("a"), Some("b")),
            (
                "rust-toolchain.toml",
                Some("channel = \"1.100.1\"\ncomponents = [\"rustfmt\"]\n"),
                Some("channel = \"1.100.1\"\ncomponents = [\"rustfmt\", \"clippy\"]\n"),
            ),
            (
                ".github/workflows/ci.yml",
                Some(job),
                Some(
                    "    # CARGO_PROFILE_RELEASE_LTO: off\n    timeout-minutes: 5\n    env:\n      NEXTEST_PROFILE: all\n      CACHED: ${{ steps.cache.outputs.cache-hit == 'true' }}\n      CARGO_PROFILE_RELEASE_OPT_LEVEL: '1'\n",
                ),
            ),
        ] {
            assert!(!empties_rust_caches(file, old, new), "{file}");
        }
    }

    #[test]
    fn scope_names_what_only_macos_builds() {
        for file in [
            "crates/kchess-background/src/tray/macos.rs",
            "tooling/xtask/src/package/mac.rs",
            "tooling/macos-dev-runner.sh",
            "apps/gpui/build/Info.plist",
            "apps/gpui/build/KChess.entitlements",
            "crates/kchess-voice/helper/Speech.swift",
            "vendor/gpui/src/platform.rs",
            "rust-toolchain.toml",
            ".github/workflows/ci.yml",
            ".github/actions/headless-tests/action.yml",
        ] {
            assert!(names_macos(file), "{file}");
        }
        for file in [
            "crates/kchess-core/tests/wire/chesscomAccounts.json",
            "crates/kchess-background/src/tray/windows.rs",
            "crates/kchess-domain/src/machine.rs",
            "apps/gpui/src/main.rs",
            "Cargo.lock",
            "docs/releasing.md",
        ] {
            assert!(!names_macos(file), "{file}");
        }
        assert!(is_macos_code("#[cfg(target_os = \"macos\")]\nfn dock() {}"));
        assert!(is_macos_code(
            "[target.'cfg(target_os = \"macos\")'.dependencies]"
        ));
        assert!(!is_macos_code(
            "#[cfg(target_os = \"windows\")]\nfn tray() {}"
        ));
        assert!(may_hold_macos_code("crates/kchess-host/src/lib.rs"));
        assert!(may_hold_macos_code("apps/gpui/Cargo.toml"));
        assert!(!may_hold_macos_code("apps/gpui/assets/board.svg"));
    }

    #[test]
    fn scope_reports_a_change_to_macos_code() {
        let repo = tempfile::tempdir().unwrap();
        let git = |args: &[&str]| crate::util::git(repo.path(), args, &[0]).unwrap();
        let write = |file: &str, text: &str| {
            let path = repo.path().join(file);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, text).unwrap();
        };
        let commit = |message: &str| {
            git(&["add", "-A"]);
            git(&["commit", "-q", "-m", message]);
            git(&["rev-parse", "HEAD"]).trim().to_string()
        };
        git(&["init", "-q", "-b", "main"]);
        git(&["config", "user.email", "ci@example.com"]);
        git(&["config", "user.name", "CI"]);
        write("tooling/xtask/src/package/mod.rs", "");
        write("tooling/xtask/src/deltas.rs", "");
        write(
            "crates/host/src/lib.rs",
            "#[cfg(target_os = \"macos\")]\nfn dock() {}\n",
        );
        write("crates/domain/src/lib.rs", "fn rules() {}\n");
        let start = commit("Start");
        write("crates/domain/src/lib.rs", "fn rules() -> u8 { 1 }\n");
        let rules = commit("Rules");
        assert!(
            scope_report(repo.path(), &start)
                .unwrap()
                .ends_with("macos=false\n")
        );
        assert!(
            scope_report(repo.path(), &start)
                .unwrap()
                .contains("\nrust-caches=false\n")
        );
        write("Cargo.lock", "version = 4\n");
        let lockfile = commit("A lockfile");
        assert!(
            scope_report(repo.path(), &rules)
                .unwrap()
                .contains("\nrust-caches=false\n")
        );
        write("vendor/gpui/NOTES.md", "");
        commit("A vendored file");
        assert!(
            scope_report(repo.path(), &lockfile)
                .unwrap()
                .contains("\nrust-caches=true\n")
        );
        git(&["reset", "-q", "--hard", &lockfile]);
        write("docs/adr/0005-tray-macos.md", "# The macOS menu bar item\n");
        let record = commit("A record");
        assert!(
            scope_report(repo.path(), &rules)
                .unwrap()
                .ends_with("macos=false\n")
        );
        write("crates/host/src/lib.rs", "fn dock() {}\n");
        commit("The dock on every system");
        assert!(
            scope_report(repo.path(), &record)
                .unwrap()
                .ends_with("macos=true\n")
        );
        assert!(
            scope_report(repo.path(), &rules)
                .unwrap()
                .ends_with("macos=true\n")
        );
    }

    #[test]
    fn scope_reports_whether_a_change_reaches_the_build() {
        let repo = tempfile::tempdir().unwrap();
        let git = |args: &[&str]| crate::util::git(repo.path(), args, &[0]).unwrap();
        let write = |file: &str, text: &str| {
            let path = repo.path().join(file);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, text).unwrap();
        };
        let commit = |message: &str| {
            git(&["add", "-A"]);
            git(&["commit", "-q", "-m", message]);
            git(&["rev-parse", "HEAD"]).trim().to_string()
        };
        let build = |base: &str| {
            let report = scope_report(repo.path(), base).unwrap();
            report
                .lines()
                .find_map(|line| line.strip_prefix("build="))
                .map(str::to_string)
                .unwrap_or_else(|| panic!("no build= in {report}"))
        };
        git(&["init", "-q", "-b", "main"]);
        git(&["config", "user.email", "ci@example.com"]);
        git(&["config", "user.name", "CI"]);
        write("tooling/xtask/src/package/mod.rs", "");
        write("tooling/xtask/src/deltas.rs", "");
        write("Cargo.toml", "[workspace]\n");
        write(
            "crates/domain/Cargo.toml",
            "[package]\nname = \"kchess-domain\"\n",
        );
        write("crates/domain/src/lib.rs", "fn rules() {}\n");
        let mut base = commit("Start");
        for (file, reaches) in [
            (".mergify.yml", false),
            (".gitignore", false),
            (".claude/skills/a/SKILL.md", false),
            (".github/dependabot.yml", false),
            ("deny.toml", false),
            ("docs/releasing.md", false),
            ("crates/domain/src/lib.rs", true),
            ("crates/domain/tests/games.pgn", true),
            (".github/workflows/ci.yml", true),
            (".github/actions/xtask/action.yml", true),
            ("clippy.toml", true),
            (".cargo/config.toml", true),
            ("Cargo.lock", true),
        ] {
            write(file, "changed\n");
            let next = commit(file);
            assert_eq!(build(&base), reaches.to_string(), "{file}");
            base = next;
        }
        write(".mergify.yml", "again\n");
        commit("Mergify again");
        assert_eq!(build(&base), "false");
        write("crates/domain/src/lib.rs", "fn rules() -> u8 { 1 }\n");
        commit("Rules beside it");
        assert_eq!(build(&base), "true");
        let base = git(&["rev-parse", "HEAD"]).trim().to_string();
        std::fs::create_dir_all(repo.path().join("docs")).unwrap();
        git(&["mv", "crates/domain/tests/games.pgn", "docs/games.pgn"]);
        commit("A fixture leaves its crate");
        assert_eq!(build(&base), "true");
    }

    fn workspace_like_packages() -> Packages {
        let strings = |list: &[&str]| list.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        let uses = |name: &str, list: &[&str]| (name.to_string(), strings(list));
        Packages {
            members: strings(&[
                "kchess-cli",
                "kchess-core",
                "kchess-domain",
                "kchess-gpui",
                "kchess-readers",
                "kchess-testkit",
                "xtask",
            ]),
            uses: vec![
                uses("kchess-gpui", &["gpui", "kchess-core", "serde"]),
                uses("gpui", &["gpui_platform_apple", "serde"]),
                uses("gpui_platform_apple", &[]),
                uses("kchess-cli", &["kchess-core"]),
                uses("kchess-core", &["kchess-domain", "serde"]),
                uses("kchess-domain", &["kchess-testkit", "serde"]),
                uses("kchess-readers", &["kchess-testkit"]),
                uses("kchess-testkit", &["serde"]),
                uses("serde", &[]),
                uses("xtask", &["serde"]),
            ],
        }
    }

    #[test]
    fn each_change_tests_what_reads_it() {
        let all = |member: &[&str]| member.iter().map(|s| s.to_string()).collect();
        let cases: [(&[&str], Selection); 21] = [
            (&[".cargo/config.toml"], Selection::Everything),
            (&[".cargo/config"], Selection::Everything),
            (&["rust-toolchain.toml"], Selection::Everything),
            (&[".config/nextest.toml"], Selection::Everything),
            (&["tooling/macos-dev-runner.sh"], Selection::Everything),
            (&["Cargo.toml"], Selection::Everything),
            (&["Cargo.lock", "docs/releasing.md"], Selection::Everything),
            (&["docs/releasing.md", "AGENTS.md"], Selection::Nothing),
            (&["fuzz/fuzz_targets/pgn.rs"], Selection::Nothing),
            (&["clippy.toml"], Selection::Lints),
            (&["rustfmt.toml"], Selection::Lints),
            (
                &["vendor/gpui/src/window.rs"],
                Selection::Packages(all(&["kchess-gpui"])),
            ),
            (
                &["vendor/gpui_platform_apple/KCHESS-PATCH.md"],
                Selection::Packages(all(&["kchess-gpui"])),
            ),
            (
                &[".github/workflows/ci.yml"],
                Selection::Packages(all(&["xtask"])),
            ),
            (
                &[".github/actions/snap/action.yml"],
                Selection::Packages(all(&["xtask"])),
            ),
            (
                &["apps/gpui/update-key.pub"],
                Selection::Packages(all(&["kchess-gpui"])),
            ),
            (
                &["crates/kchess-testkit/fixtures/rules-corpus.jsonl.gz"],
                Selection::Packages(all(&[
                    "kchess-cli",
                    "kchess-core",
                    "kchess-domain",
                    "kchess-gpui",
                    "kchess-readers",
                    "kchess-testkit",
                ])),
            ),
            (
                &["crates/kchess-domain/src/lib.rs"],
                Selection::Packages(all(&[
                    "kchess-cli",
                    "kchess-core",
                    "kchess-domain",
                    "kchess-gpui",
                    "xtask",
                ])),
            ),
            (
                &["apps/cli/src/main.rs", "clippy.toml"],
                Selection::Packages(all(&["kchess-cli", "xtask"])),
            ),
            (
                &["apps/gpui/update-key.pub", "apps/gpui/build.rs"],
                Selection::Packages(all(&["kchess-gpui", "xtask"])),
            ),
            (
                &["tooling/xtask/src/check.rs"],
                Selection::Packages(all(&["xtask"])),
            ),
        ];
        for (files, expected) in cases {
            let scopes: Vec<Scope> = files
                .iter()
                .map(|file| scope_of(file, package_of(file)))
                .collect();
            assert_eq!(
                select(&scopes, &workspace_like_packages()),
                expected,
                "{files:?}"
            );
        }
    }

    #[test]
    fn every_crate_root_denies_unwrap_outside_tests() {
        let text = output(
            "cargo",
            &["metadata", "--no-deps", "--format-version", "1", "--locked"],
        )
        .unwrap();
        let metadata: serde_json::Value = serde_json::from_str(&text).unwrap();
        let roots = unwrap_free_roots(&metadata);
        for expected in [
            "crates/kchess-core/src/lib.rs",
            "crates/kchess-ui-board/src/lib.rs",
            "crates/kchess-service/src/bin/kchess-service.rs",
            "apps/cli/src/main.rs",
            "apps/gpui/src/main.rs",
            "crates/kchess-voice/src/main.rs",
        ] {
            assert!(
                roots.iter().any(|path| path == expected),
                "{expected}: {roots:?}"
            );
        }
        for allowed in [
            "tooling/xtask/src/main.rs",
            "crates/kchess-core-engine/tests/support/fake_uci.rs",
            "crates/kchess-core-testkit/src/lib.rs",
        ] {
            assert!(!roots.iter().any(|path| path == allowed), "{allowed}");
        }
        let missing: Vec<&String> = roots
            .iter()
            .filter(|path| {
                !std::fs::read_to_string(root().join(path))
                    .unwrap()
                    .lines()
                    .any(|line| line == DENY_UNWRAP)
            })
            .collect();
        assert!(
            missing.is_empty(),
            "{missing:?} lack one of {DENY_UNWRAP:?}"
        );
    }

    #[test]
    fn every_ui_crate_has_a_floor_of_its_own() {
        let mut floored: Vec<_> = UI
            .crate_floors
            .iter()
            .map(|(package, _)| *package)
            .collect();
        let mut ui: Vec<_> = members::ui().collect();
        floored.sort_unstable();
        ui.sort_unstable();
        assert_eq!(floored, ui);
        assert!(WORKSPACE.crate_floors.is_empty());
    }
}
