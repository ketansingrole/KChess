use std::io::{IsTerminal, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

use kchess_delta::REPOSITORY;

pub type Result<T = ()> = std::result::Result<T, String>;

pub fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .canonicalize()
        .unwrap_or_else(|_| Path::new(env!("CARGO_MANIFEST_DIR")).join("../.."))
}

pub fn repository() -> String {
    repository_from(std::env::var("GH_REPO").ok())
}

fn repository_from(gh_repo: Option<String>) -> String {
    gh_repo
        .filter(|repo| !repo.is_empty())
        .unwrap_or_else(|| REPOSITORY.to_string())
}

pub fn say(message: &str) {
    eprintln!("[xtask] {message}");
}

pub fn modified(path: &Path) -> Option<std::time::SystemTime> {
    std::fs::metadata(path)
        .and_then(|file| file.modified())
        .ok()
}

pub fn subfolders(folder: &Path) -> Vec<PathBuf> {
    std::fs::read_dir(folder)
        .map(|entries| {
            entries
                .flatten()
                .map(|entry| entry.path())
                .filter(|path| path.is_dir())
                .collect()
        })
        .unwrap_or_default()
}

pub fn file_names(folder: &Path) -> Vec<String> {
    let mut names: Vec<String> = std::fs::read_dir(folder)
        .map(|entries| {
            entries
                .flatten()
                .filter_map(|entry| entry.file_name().into_string().ok())
                .collect()
        })
        .unwrap_or_default();
    names.sort();
    names
}

pub fn run(program: &str, args: &[&str]) -> Result {
    run_with(Command::new(program).args(args))
}

pub fn run_with(command: &mut Command) -> Result {
    run_shown(command, &[])
}

pub fn run_quiet_for(command: &mut Command, quiet: Duration) -> Result {
    run_watched(command, &[], quiet_limit().max(quiet))
}

#[cfg(any(target_os = "macos", all(test, unix)))]
pub fn run_redacted(program: &str, args: &[&str], secrets: &[&str]) -> Result {
    run_shown(Command::new(program).args(args), secrets)
}

const QUIET: Duration = Duration::from_secs(20 * 60);

pub const RELEASE_BUILD_QUIET: Duration = Duration::from_secs(60 * 60);

fn quiet_limit() -> Duration {
    std::env::var("KCHESS_QUIET_MINUTES")
        .ok()
        .and_then(|minutes| minutes.parse::<u64>().ok())
        .map_or(QUIET, |minutes| Duration::from_secs(minutes * 60))
}

fn run_shown(command: &mut Command, secrets: &[&str]) -> Result {
    run_watched(command, secrets, quiet_limit())
}

fn run_watched(command: &mut Command, secrets: &[&str], quiet: Duration) -> Result {
    let mut shown = format!("{command:?}");
    for secret in secrets.iter().filter(|secret| !secret.is_empty()) {
        shown = shown.replace(secret, "<redacted>");
    }
    if std::io::stderr().is_terminal() && std::env::var_os("CARGO_TERM_COLOR").is_none() {
        command.env("CARGO_TERM_COLOR", "always");
    }
    let mut child = command
        .current_dir(root())
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|cause| format!("Could not run {shown}: {cause}"))?;
    let started = Instant::now();
    let last = Arc::new(AtomicU64::new(0));
    if let Some(out) = child.stdout.take() {
        pass_through(out, std::io::stdout(), started, Arc::clone(&last));
    }
    if let Some(err) = child.stderr.take() {
        pass_through(err, std::io::stderr(), started, Arc::clone(&last));
    }
    loop {
        if let Some(status) = child
            .try_wait()
            .map_err(|cause| format!("Could not wait for {shown}: {cause}"))?
        {
            return if status.success() {
                Ok(())
            } else {
                Err(format!("{shown} failed ({status})."))
            };
        }
        let silent = started
            .elapsed()
            .saturating_sub(Duration::from_millis(last.load(Ordering::Relaxed)));
        if silent >= quiet {
            child.kill().ok();
            child.wait().ok();
            return Err(format!(
                "{shown} printed nothing for {} s and was stopped as hung.",
                silent.as_secs()
            ));
        }
        std::thread::sleep(Duration::from_millis(100).min(quiet));
    }
}

fn pass_through(
    mut from: impl Read + Send + 'static,
    mut to: impl Write + Send + 'static,
    started: Instant,
    last: Arc<AtomicU64>,
) {
    std::thread::spawn(move || {
        let mut buffer = [0u8; 8192];
        while let Ok(read) = from.read(&mut buffer) {
            if read == 0 {
                break;
            }
            last.store(started.elapsed().as_millis() as u64, Ordering::Relaxed);
            if to
                .write_all(&buffer[..read])
                .and_then(|()| to.flush())
                .is_err()
            {
                break;
            }
        }
    });
}

pub fn output(program: &str, args: &[&str]) -> Result<String> {
    let out = Command::new(program)
        .args(args)
        .current_dir(root())
        .output()
        .map_err(|cause| format!("Could not run {program}: {cause}"))?;
    if !out.status.success() {
        return Err(format!(
            "{program} {} failed: {}",
            args.join(" "),
            String::from_utf8_lossy(&out.stderr).trim()
        ));
    }
    Ok(String::from_utf8_lossy(&out.stdout).into_owned())
}

pub fn cargo_metadata(no_deps: bool) -> Result<serde_json::Value> {
    let mut args = vec!["metadata", "--format-version", "1", "--locked"];
    if no_deps {
        args.push("--no-deps");
    }
    let text = output("cargo", &args)?;
    serde_json::from_str(&text).map_err(|cause| format!("cargo metadata: {cause}"))
}

pub fn escape_markup(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

pub fn unix_now() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |elapsed| elapsed.as_secs()) as i64
}

pub fn civil_date(seconds: i64) -> (i64, u32, u32) {
    civil_from_days(seconds.div_euclid(86_400))
}

fn civil_from_days(days: i64) -> (i64, u32, u32) {
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + i64::from(month <= 2);
    (year, month as u32, day as u32)
}

pub fn unix_seconds(iso: &str) -> Option<i64> {
    let (date, time) = iso.strip_suffix('Z')?.split_once('T')?;
    let time = time.split_once('.').map_or(time, |(whole, _)| whole);
    let fields = |text: &str, separator: char| -> Option<Vec<i64>> {
        text.split(separator)
            .map(|field| {
                let digits = !field.is_empty() && field.bytes().all(|byte| byte.is_ascii_digit());
                digits.then(|| field.parse().ok()).flatten()
            })
            .collect()
    };
    let [year, month, day] = fields(date, '-')?[..] else {
        return None;
    };
    let [hour, minute, second] = fields(time, ':')?[..] else {
        return None;
    };
    if !(1..=12).contains(&month)
        || !(1..=31).contains(&day)
        || hour > 23
        || minute > 59
        || second > 60
    {
        return None;
    }
    Some(days_from_civil(year, month, day) * 86_400 + hour * 3600 + minute * 60 + second)
}

fn days_from_civil(year: i64, month: i64, day: i64) -> i64 {
    let year = year - i64::from(month <= 2);
    let era = year.div_euclid(400);
    let yoe = year - era * 400;
    let doy = (153 * (if month > 2 { month - 3 } else { month + 9 }) + 2) / 5 + day - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

pub fn iso_timestamp(seconds: i64) -> String {
    let (year, month, day) = civil_date(seconds);
    let rest = seconds.rem_euclid(86_400);
    format!(
        "{year:04}-{month:02}-{day:02}T{:02}:{:02}:{:02}.000Z",
        rest / 3600,
        rest % 3600 / 60,
        rest % 60
    )
}

pub fn available(program: &str, args: &[&str]) -> bool {
    succeeds(Command::new(program).args(args))
}

pub fn succeeds(command: &mut Command) -> bool {
    command
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .status()
        .is_ok_and(|status| status.success())
}

const GIT_LOCATION: [&str; 6] = [
    "GIT_DIR",
    "GIT_WORK_TREE",
    "GIT_INDEX_FILE",
    "GIT_COMMON_DIR",
    "GIT_OBJECT_DIRECTORY",
    "GIT_ALTERNATE_OBJECT_DIRECTORIES",
];

fn without_git_location(command: &mut Command) -> &mut Command {
    for variable in GIT_LOCATION {
        command.env_remove(variable);
    }
    command
}

pub fn git_in(repo: &Path) -> Command {
    let mut command = Command::new("git");
    command.current_dir(repo);
    without_git_location(&mut command);
    command
}

pub fn git(repo: &Path, args: &[&str], accepted: &[i32]) -> Result<String> {
    git_answer(&mut git_in(repo), args, accepted)
}

pub fn git_answer(command: &mut Command, args: &[&str], accepted: &[i32]) -> Result<String> {
    let out = command
        .args(args)
        .output()
        .map_err(|cause| format!("Could not run git: {cause}"))?;
    match out.status.code() {
        Some(code) if accepted.contains(&code) => {
            Ok(String::from_utf8_lossy(&out.stdout).into_owned())
        }
        _ => Err(format!(
            "git {} failed: {}",
            args.join(" "),
            String::from_utf8_lossy(&out.stderr).trim()
        )),
    }
}

pub fn merge_base(repo: &Path) -> Result<String> {
    git(repo, &["merge-base", "HEAD", "origin/main"], &[0])
        .map(|text| text.trim().to_string())
        .map_err(|cause| {
            format!(
                "Cannot tell what changed since main ({cause}). Fetch it with \
                 `git fetch origin main` and try again."
            )
        })
}

pub fn version() -> Result<String> {
    let text = std::fs::read_to_string(root().join("Cargo.toml"))
        .map_err(|cause| format!("Cannot read Cargo.toml: {cause}"))?;
    workspace_version(&text).ok_or_else(|| "Cargo.toml has no workspace version.".into())
}

pub fn workspace_version(manifest: &str) -> Option<String> {
    let mut in_package = false;
    for line in manifest.lines() {
        let line = line.trim();
        if line.starts_with('[') {
            in_package = line == "[workspace.package]";
            continue;
        }
        if in_package
            && let Some(value) = line.strip_prefix("version")
            && let Some(value) = value.trim_start().strip_prefix('=')
        {
            return Some(value.trim().trim_matches('"').to_string());
        }
    }
    None
}

pub fn download(url: &str, path: &Path) -> Result {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(|cause| cause.to_string())?;
    }
    run_with(
        Command::new("curl")
            .args([
                "-fsSL",
                "--retry",
                "3",
                "--retry-all-errors",
                "--connect-timeout",
                "30",
                "--speed-limit",
                "1024",
                "--speed-time",
                "60",
                "-o",
            ])
            .arg(path)
            .arg(url),
    )
}

pub fn pinned(
    what: &str,
    url: &str,
    sha256: &str,
    path: &Path,
    fetch: impl FnOnce(&str, &Path) -> Result,
) -> Result {
    if path.exists() && crate::sums::file(path)? == sha256 {
        return Ok(());
    }
    say(&format!("Downloading {what}…"));
    fetch(url, path)?;
    let found = crate::sums::file(path)?;
    if found == sha256 {
        return Ok(());
    }
    let _ = std::fs::remove_file(path);
    Err(format!(
        "{what} from {url} has SHA-256 {found}, not the pinned {sha256}, so it was removed. \
         If upstream changed the file, re-check it and update the pin."
    ))
}

pub fn sources_under(repo: &Path, dir: &str, into: &mut Vec<(String, String)>) -> Result {
    let full = repo.join(dir);
    let entries =
        std::fs::read_dir(&full).map_err(|cause| format!("{}: {cause}", full.display()))?;
    let mut names: Vec<String> = entries
        .filter_map(|entry| entry.ok())
        .map(|entry| entry.file_name().to_string_lossy().into_owned())
        .collect();
    names.sort();
    for name in names {
        let path = format!("{dir}/{name}");
        let full = repo.join(&path);
        if full.is_dir() {
            if name != "target" {
                sources_under(repo, &path, into)?;
            }
        } else if name.ends_with(".rs") {
            let text = std::fs::read_to_string(&full)
                .map_err(|cause| format!("{}: {cause}", full.display()))?;
            into.push((path, text));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn source_scans_ignore_nested_cargo_build_outputs() {
        let repo = tempfile::tempdir().unwrap();
        let app = repo.path().join("apps/example");
        std::fs::create_dir_all(app.join("target/debug")).unwrap();
        std::fs::write(app.join("target/debug/bindgen.rs"), "generated").unwrap();
        std::fs::write(app.join("build.rs"), "source").unwrap();
        let mut files = Vec::new();
        sources_under(repo.path(), "apps", &mut files).unwrap();
        assert_eq!(files, [("apps/example/build.rs".into(), "source".into())]);
    }

    const HELLO_SHA256: &str = "2cf24dba5fb0a30e26e83b2ac5b9e29e1b161e5c1fa7425e73043362938b9824";

    fn writes(bytes: &'static [u8]) -> impl FnOnce(&str, &Path) -> Result {
        move |_, path| std::fs::write(path, bytes).map_err(|cause| cause.to_string())
    }

    #[test]
    fn git_finds_its_repository_from_its_folder_not_a_hooks_variables() {
        let command = git_in(Path::new("/some/repo"));
        assert_eq!(command.get_current_dir(), Some(Path::new("/some/repo")));
        let removed: Vec<_> = command
            .get_envs()
            .filter(|(_, value)| value.is_none())
            .map(|(name, _)| name.to_string_lossy().into_owned())
            .collect();
        for variable in GIT_LOCATION {
            assert!(
                removed.iter().any(|name| name == variable),
                "{variable} is kept"
            );
        }
    }

    #[test]
    fn a_download_that_does_not_match_its_pin_is_removed_and_refused() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("file");
        std::fs::write(&path, b"tampered").unwrap();
        let error = pinned(
            "the AppImage runtime",
            "https://example.test/runtime",
            HELLO_SHA256,
            &path,
            writes(b"changed upstream"),
        )
        .unwrap_err();
        assert!(!path.exists(), "the mismatching download was kept");
        assert!(
            error
                .starts_with("the AppImage runtime from https://example.test/runtime has SHA-256 ")
        );
        assert!(error.contains(&format!("not the pinned {HELLO_SHA256}")));
    }

    #[test]
    fn changes_are_measured_from_origin_main_or_refused() {
        let dir = tempfile::tempdir().unwrap();
        let git = |args: &[&str]| git(dir.path(), args, &[0]).unwrap();
        git(&["init", "-q"]);
        std::fs::write(dir.path().join("a.rs"), "fn a() {}\n").unwrap();
        git(&["add", "a.rs"]);
        git(&[
            "-c",
            "user.name=t",
            "-c",
            "user.email=t@t",
            "-c",
            "commit.gpgsign=false",
            "commit",
            "-qm",
            "a",
        ]);
        let refused = merge_base(dir.path()).unwrap_err();
        assert!(refused.contains("git fetch origin main"), "{refused}");
        git(&["update-ref", "refs/remotes/origin/main", "HEAD"]);
        assert_eq!(
            merge_base(dir.path()).unwrap(),
            git(&["rev-parse", "HEAD"]).trim()
        );
    }

    #[cfg(unix)]
    #[test]
    fn a_failed_command_does_not_show_its_secret() {
        let failed = run_redacted(
            "sh",
            &["-c", "exit 3", "--password", "abcd-efgh"],
            &["abcd-efgh"],
        )
        .unwrap_err();
        assert!(!failed.contains("abcd-efgh"), "{failed}");
        assert!(failed.contains("<redacted>"), "{failed}");
    }
}
