use std::path::{Path, PathBuf};
use std::process::{Child, Command, ExitStatus, Stdio};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use notify::Watcher as _;

use crate::util::{Result, modified, root, say};

const PROFILE: &str = ".data/gpui-profile";

fn pid_file() -> PathBuf {
    root().join(".data/gpui.pid")
}

fn log_file() -> PathBuf {
    root().join(".data/gpui.log")
}

fn page_file() -> PathBuf {
    root().join(".data/gpui-page")
}

fn is_real_profile(profile: &Path, var: impl Fn(&str) -> Option<std::ffi::OsString>) -> bool {
    let real = kchess_delta::installed::own_profile(var);
    let canonical = |path: &Path| path.canonicalize().unwrap_or_else(|_| path.to_path_buf());
    canonical(profile) == canonical(&real)
}

pub fn engine() -> Result<PathBuf> {
    if let Some(path) = std::env::var_os("KCHESS_ENGINE_PATH") {
        return Ok(PathBuf::from(path));
    }
    crate::engines::stockfish(&root().join(".data/stockfish"), false)
}

fn build() -> Result<PathBuf> {
    let out = Command::new("cargo")
        .args([
            "build",
            "-q",
            "--locked",
            "-p",
            "kchess-gpui",
            "--bin",
            "KChess",
            "-p",
            "kchess-service",
            "--bin",
            "kchess-service",
            "-p",
            "kchess-voice",
            "--bin",
            "kchess-voice",
            "--message-format=json-render-diagnostics",
        ])
        .current_dir(root())
        .stderr(Stdio::inherit())
        .output()
        .map_err(|cause| format!("Could not run cargo build: {cause}"))?;
    if !out.status.success() {
        return Err("The app did not build.".into());
    }
    if let Err(cause) = crate::voice::stage_if_outdated("debug") {
        say(&format!("Voice input stays off: {cause}"));
    }
    if let Err(cause) = crate::fairy::build() {
        say(&format!("Variant analysis stays off: {cause}"));
    }
    executable(&String::from_utf8_lossy(&out.stdout))
        .ok_or_else(|| "cargo build reported no KChess executable.".into())
}

fn executable(messages: &str) -> Option<PathBuf> {
    messages
        .lines()
        .filter_map(|line| serde_json::from_str::<serde_json::Value>(line).ok())
        .filter(|message| message["target"]["name"] == "KChess")
        .find_map(|message| message["executable"].as_str().map(PathBuf::from))
}

fn running() -> Option<u32> {
    let pid: u32 = std::fs::read_to_string(pid_file())
        .ok()?
        .trim()
        .parse()
        .ok()?;
    alive(pid, "KChess").then_some(pid)
}

fn alive(pid: u32, name: &str) -> bool {
    if cfg!(windows) {
        Command::new("tasklist")
            .args(["/FI", &format!("PID eq {pid}"), "/NH"])
            .output()
            .is_ok_and(|out| String::from_utf8_lossy(&out.stdout).contains(name))
    } else {
        Command::new("ps")
            .args(["-p", &pid.to_string(), "-o", "comm="])
            .output()
            .is_ok_and(|out| String::from_utf8_lossy(&out.stdout).trim().ends_with(name))
    }
}

fn terminate(pid: u32) -> Result {
    let status = if cfg!(windows) {
        Command::new("taskkill")
            .args(["/PID", &pid.to_string()])
            .status()
    } else {
        Command::new("kill").arg(pid.to_string()).status()
    };
    status
        .ok()
        .filter(|status| status.success())
        .map(|_| ())
        .ok_or_else(|| format!("Could not stop pid {pid}."))
}

fn millis(time: SystemTime) -> u64 {
    time.duration_since(UNIX_EPOCH)
        .map_or(0, |since| since.as_millis() as u64)
}

fn outdated_service(info: &str, built: SystemTime) -> Option<u32> {
    let info: serde_json::Value = serde_json::from_str(info).ok()?;
    let started = info["startedAt"].as_u64()?;
    (started < millis(built)).then_some(info["pid"].as_u64()? as u32)
}

fn stop_outdated_service(profile: &Path, binary: &Path) -> Result {
    let service = binary.with_file_name(kchess_delta::installed::program(
        kchess_delta::installed::SERVICE,
    ));
    let (Ok(info), Ok(built)) = (
        std::fs::read_to_string(profile.join("core.json")),
        std::fs::metadata(&service).and_then(|file| file.modified()),
    ) else {
        return Ok(());
    };
    let built = modified(&crate::voice::staged()).map_or(built, |staged| staged.max(built));
    let Some(pid) = outdated_service(&info, built) else {
        return Ok(());
    };
    if !alive(pid, "kchess-service") {
        return Ok(());
    }
    terminate(pid)?;
    free_within(profile, SERVICE_STOPS_WITHIN)
        .map_err(|cause| format!("The core service (pid {pid}) did not stop: {cause}"))
}

const SERVICE_STOPS_WITHIN: Duration = Duration::from_secs(5);

fn free_within(profile: &Path, within: Duration) -> Result {
    let (freed, waited) = std::sync::mpsc::channel();
    let profile = profile.to_path_buf();
    std::thread::spawn(move || {
        freed
            .send(kchess_host::config::wait_until_profile_free(&profile))
            .ok()
    });
    match waited.recv_timeout(within) {
        Ok(Ok(())) => Ok(()),
        Ok(Err(cause)) => Err(format!("its profile's lock could not be read: {cause}")),
        Err(RecvTimeoutError::Timeout) => Err(format!(
            "it still held its profile after {} s",
            within.as_secs_f32()
        )),
        Err(RecvTimeoutError::Disconnected) => Err("waiting for its profile failed".into()),
    }
}

fn check_startable(profile: &Path) -> Result<PathBuf> {
    startable(profile, running(), |name| std::env::var_os(name))
}

fn startable(
    profile: &Path,
    running: Option<u32>,
    var: impl Fn(&str) -> Option<std::ffi::OsString>,
) -> Result<PathBuf> {
    if let Some(pid) = running {
        return Err(format!(
            "KChess already runs (pid {pid}); `cargo xtask app --stop` first."
        ));
    }
    if profile.as_os_str().is_empty() {
        return Err("--profile needs the profile folder.".into());
    }
    if is_real_profile(profile, &var) {
        return Err(format!(
            "{} is a real profile; development runs use a scratch one.",
            profile.display()
        ));
    }
    std::fs::create_dir_all(profile).map_err(|cause| cause.to_string())?;
    let checked = profile.canonicalize().map_err(|cause| cause.to_string())?;
    if is_real_profile(&checked, &var) {
        return Err(format!(
            "{} is a real profile; development runs use a scratch one.",
            profile.display()
        ));
    }
    Ok(checked)
}

fn launch(
    binary: &Path,
    profile: &Path,
    engine: &Path,
    args: &[String],
    keep_page: bool,
) -> Result<Child> {
    stop_outdated_service(profile, binary)?;
    let log = std::fs::File::create(log_file()).map_err(|cause| cause.to_string())?;
    let mut command = if cfg!(target_os = "macos") {
        let mut command = Command::new(root().join("tooling/macos-dev-runner.sh"));
        command.arg(binary);
        command
    } else {
        Command::new(binary)
    };
    if keep_page {
        command.env("KCHESS_PAGE_FILE", page_file());
    }
    let child = command
        .args(args)
        .env("KCHESS_USER_DATA_DIR", profile)
        .env("KCHESS_ENGINE_PATH", engine)
        .current_dir(root())
        .stdin(Stdio::null())
        .stdout(log.try_clone().map_err(|cause| cause.to_string())?)
        .stderr(log)
        .spawn()
        .map_err(|cause| format!("Could not start {}: {cause}", binary.display()))?;
    std::fs::write(pid_file(), child.id().to_string()).map_err(|cause| cause.to_string())?;
    Ok(child)
}

fn start(profile: &Path, args: &[String]) -> Result {
    let profile = &check_startable(profile)?;
    let engine = engine()?;
    let binary = build()?;
    let child = launch(&binary, profile, &engine, args, false)?;
    say(&format!(
        "KChess started: pid {}, profile {}, output in .data/gpui.log. Stop it with `cargo xtask app --stop`.",
        child.id(),
        profile.display()
    ));
    println!("{}", child.id());
    Ok(())
}

fn is_output(name: &str) -> bool {
    name.starts_with('.') || name == "target" || name == "dist"
}

fn is_source(root: &Path, path: &Path) -> bool {
    let Ok(inside) = path.strip_prefix(root) else {
        return false;
    };
    let mut parts = inside
        .components()
        .map(|part| part.as_os_str().to_string_lossy().into_owned());
    match parts.next().as_deref() {
        Some("apps" | "crates") => parts.all(|part| !is_output(&part)),
        Some("Cargo.toml" | "Cargo.lock") => parts.next().is_none(),
        _ => false,
    }
}

fn changes_content(kind: notify::EventKind) -> bool {
    use notify::event::{EventKind, MetadataKind, ModifyKind};
    !matches!(
        kind,
        EventKind::Access(_) | EventKind::Modify(ModifyKind::Metadata(MetadataKind::AccessTime))
    )
}

enum Heard {
    Saved,
    Ended {
        pid: u32,
        status: std::result::Result<ExitStatus, String>,
    },
    Lost(String),
}

const SETTLED: Duration = Duration::from_millis(300);

fn watch_sources(root: &Path, heard: Sender<Heard>) -> Result<notify::RecommendedWatcher> {
    let root = root.canonicalize().map_err(|cause| cause.to_string())?;
    let inside = root.clone();
    let mut watcher = notify::recommended_watcher(move |event: notify::Result<notify::Event>| {
        let news = match event {
            Ok(event)
                if changes_content(event.kind)
                    && event.paths.iter().any(|path| is_source(&inside, path)) =>
            {
                Heard::Saved
            }
            Ok(_) => return,
            Err(cause) => Heard::Lost(cause.to_string()),
        };
        heard.send(news).ok();
    })
    .map_err(|cause| cause.to_string())?;
    let watched = [
        ("apps", notify::RecursiveMode::Recursive),
        ("crates", notify::RecursiveMode::Recursive),
        ("", notify::RecursiveMode::NonRecursive),
    ];
    for (folder, mode) in watched {
        let folder = root.join(folder);
        watcher
            .watch(&folder, mode)
            .map_err(|cause| format!("Cannot watch {}: {cause}", folder.display()))?;
    }
    Ok(watcher)
}

fn launch_watched(
    binary: &Path,
    profile: &Path,
    engine: &Path,
    args: &[String],
    heard: &Sender<Heard>,
) -> Result<u32> {
    let mut child = launch(binary, profile, engine, args, true)?;
    let pid = child.id();
    let heard = heard.clone();
    std::thread::spawn(move || {
        let status = child.wait().map_err(|cause| cause.to_string());
        heard.send(Heard::Ended { pid, status }).ok();
    });
    Ok(pid)
}

#[derive(Default)]
struct SetAside(Vec<(PathBuf, PathBuf)>);

impl SetAside {
    fn new(binary: &Path) -> Self {
        let Some(folder) = binary.parent() else {
            return Self::default();
        };
        let exe = std::env::consts::EXE_SUFFIX;
        let mut moved = Vec::new();
        for name in ["KChess", "kchess-service", "kchess-voice"] {
            let path = folder.join(format!("{name}{exe}"));
            let aside = folder.join(format!("{name}{exe}.watch-old"));
            remove_quietly(&aside);
            if path.exists() {
                match std::fs::rename(&path, &aside) {
                    Ok(()) => moved.push((path, aside)),
                    Err(cause) => say(&format!("Could not move {} aside: {cause}", path.display())),
                }
            }
        }
        Self(moved)
    }

    fn put_back(&mut self) {
        self.0.retain(|(path, aside)| {
            if path.exists() {
                return true;
            }
            match std::fs::rename(aside, path) {
                Ok(()) => false,
                Err(cause) => {
                    say(&format!("Could not put {} back: {cause}", path.display()));
                    true
                }
            }
        });
    }

    fn remove(self) {
        for (_, aside) in self.0 {
            remove_quietly(&aside);
        }
    }
}

fn remove_quietly(path: &Path) {
    match std::fs::remove_file(path) {
        Ok(()) => {}
        Err(cause) if cause.kind() == std::io::ErrorKind::NotFound => {}
        Err(cause) => say(&format!("Could not remove {}: {cause}", path.display())),
    }
}

struct Watch<'a> {
    profile: &'a Path,
    engine: PathBuf,
    args: &'a [String],
    binary: PathBuf,
    app: Option<u32>,
    tell: Sender<Heard>,
    heard: Receiver<Heard>,
    saved: bool,
}

impl Watch<'_> {
    fn next(&self) -> Result<Option<Heard>> {
        let closed = || "The watch stopped hearing its sources.".to_string();
        if !self.saved {
            return self.heard.recv().map(Some).map_err(|_| closed());
        }
        match self.heard.recv_timeout(SETTLED) {
            Ok(heard) => Ok(Some(heard)),
            Err(RecvTimeoutError::Timeout) => Ok(None),
            Err(RecvTimeoutError::Disconnected) => Err(closed()),
        }
    }

    fn ended(&mut self, pid: u32, status: std::result::Result<ExitStatus, String>) -> bool {
        if self.app != Some(pid) {
            return false;
        }
        self.app = None;
        if status.as_ref().is_ok_and(ExitStatus::success) || !pid_file().exists() {
            let _ = std::fs::remove_file(pid_file());
            say("KChess quit; no longer watching.");
            return true;
        }
        let status = status.map_or_else(|cause| cause, |status| status.to_string());
        say(&format!(
            "KChess stopped ({status}); see .data/gpui.log. Save to rebuild."
        ));
        false
    }

    fn stop_app(&mut self) -> Result {
        let Some(pid) = self.app.take() else {
            return Ok(());
        };
        terminate(pid)?;
        loop {
            match self.heard.recv() {
                Ok(Heard::Ended { pid: ended, .. }) if ended == pid => return Ok(()),
                Ok(Heard::Ended { .. }) => {}
                Ok(Heard::Saved) => self.saved = true,
                Ok(Heard::Lost(cause)) => return Err(cause),
                Err(_) => return Err("The watch stopped hearing the app.".into()),
            }
        }
    }

    fn rebuild(&mut self) -> Result {
        let before = modified(&self.binary);
        let mut aside = if cfg!(windows) {
            SetAside::new(&self.binary)
        } else {
            SetAside::default()
        };
        let began = std::time::Instant::now();
        say("Rebuilding…");
        let built = build();
        aside.put_back();
        match built {
            Ok(built) => self.binary = built,
            Err(cause) => {
                say(&format!("{cause} Save to try again."));
                return Ok(());
            }
        }
        if self.app.is_some() && modified(&self.binary) == before {
            say("Nothing in the app changed.");
            return Ok(());
        }
        self.stop_app()?;
        aside.remove();
        self.app = Some(launch_watched(
            &self.binary,
            self.profile,
            &self.engine,
            self.args,
            &self.tell,
        )?);
        say(&format!(
            "Restarted in {:.1}s.",
            began.elapsed().as_secs_f32()
        ));
        Ok(())
    }
}

fn watch(profile: &Path, args: &[String]) -> Result {
    let profile = &check_startable(profile)?;
    let engine = engine()?;
    let (tell, heard) = std::sync::mpsc::channel();
    let _watcher = watch_sources(&root(), tell.clone())?;
    let binary = build()?;
    let app = Some(launch_watched(&binary, profile, &engine, args, &tell)?);
    let mut watch = Watch {
        profile,
        engine,
        args,
        binary,
        app,
        tell,
        heard,
        saved: false,
    };
    say("Watching apps/ and crates/. Stop with Ctrl-C or `cargo xtask app --stop`.");
    loop {
        match watch.next()? {
            None => {
                watch.saved = false;
                watch.rebuild()?;
            }
            Some(Heard::Saved) => watch.saved = true,
            Some(Heard::Ended { pid, status }) => {
                if watch.ended(pid, status) {
                    return Ok(());
                }
            }
            Some(Heard::Lost(cause)) => {
                return Err(format!("Watching the sources failed: {cause}"));
            }
        }
    }
}

fn stop() -> Result {
    let Some(pid) = running() else {
        say("KChess is not running from `cargo xtask app`.");
        let _ = std::fs::remove_file(pid_file());
        return Ok(());
    };
    let _ = std::fs::remove_file(pid_file());
    terminate(pid)?;
    say(&format!("Stopped KChess (pid {pid})."));
    Ok(())
}

fn scratch_profile(arg: &str) -> Result<PathBuf> {
    if arg.is_empty() {
        return Err("--profile needs the profile folder.".into());
    }
    std::path::absolute(arg).map_err(|cause| cause.to_string())
}

pub fn run(args: &[String]) -> Result {
    let (ours, theirs) = match args.iter().position(|arg| arg == "--") {
        Some(at) => (&args[..at], &args[at + 1..]),
        None => (args, &[][..]),
    };
    if ours.iter().any(|arg| arg == "--stop") {
        return stop();
    }
    let profile = match ours.iter().position(|arg| arg == "--profile") {
        Some(at) => scratch_profile(
            ours.get(at + 1)
                .ok_or("--profile needs the profile folder.")?,
        )?,
        None => root().join(PROFILE),
    };
    if ours.iter().any(|arg| arg == "--watch") {
        return watch(&profile, theirs);
    }
    start(&profile, theirs)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn held_profile() -> (tempfile::TempDir, std::fs::File) {
        let profile = tempfile::tempdir().unwrap();
        let lock =
            std::fs::File::create(profile.path().join(kchess_host::config::PROFILE_LOCK)).unwrap();
        lock.lock().unwrap();
        (profile, lock)
    }

    #[test]
    fn a_stopped_service_frees_its_profile_as_its_lock_goes() {
        let (profile, lock) = held_profile();
        let released = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(200));
            let released = std::time::Instant::now();
            lock.unlock().unwrap();
            released
        });
        free_within(profile.path(), Duration::from_secs(30)).unwrap();
        let freed = std::time::Instant::now();
        let released = released.join().unwrap();
        assert!(freed >= released);
        assert!(freed - released < Duration::from_secs(1));
    }

    #[test]
    fn a_service_that_keeps_its_profile_is_reported() {
        let (profile, _lock) = held_profile();
        let cause = free_within(profile.path(), Duration::from_millis(100)).unwrap_err();
        assert!(cause.contains("still held its profile"), "{cause}");
    }

    #[test]
    fn a_profile_no_service_opened_is_free() {
        let profile = tempfile::tempdir().unwrap();
        free_within(profile.path(), Duration::from_secs(30)).unwrap();
    }

    #[test]
    fn a_build_reads_the_sources_and_not_their_outputs() {
        let root = Path::new("/repo");
        let read = |path: &str| is_source(root, &root.join(path));
        assert!(read("crates/kchess-ui/src/lib.rs"));
        assert!(read("apps/gpui/build.rs"));
        assert!(read("Cargo.toml"));
        assert!(read("Cargo.lock"));
        assert!(!read("crates/kchess-ui/target/debug/x"));
        assert!(!read("apps/gpui/dist/KChess.app"));
        assert!(!read("crates/kchess-ui/.DS_Store"));
        assert!(!read("target/debug/KChess"));
        assert!(!read("docs/README.md"));
        assert!(!read("tooling/Cargo.toml"));
        assert!(!is_source(root, Path::new("/elsewhere/crates/x.rs")));
    }

    #[test]
    fn a_saved_source_is_heard() {
        let repository = tempfile::tempdir().unwrap();
        for folder in ["apps", "crates/kchess-x/src"] {
            std::fs::create_dir_all(repository.path().join(folder)).unwrap();
        }
        let (tell, heard) = std::sync::mpsc::channel();
        let _watcher = watch_sources(repository.path(), tell).unwrap();
        std::fs::write(repository.path().join("crates/kchess-x/src/lib.rs"), "").unwrap();
        let saved = heard.recv_timeout(Duration::from_secs(30)).unwrap();
        assert!(matches!(saved, Heard::Saved));
    }

    #[test]
    fn refuses_a_real_profile() {
        let env = |name: &str| {
            [
                ("HOME", "/home/me"),
                ("XDG_CONFIG_HOME", "/xdg"),
                ("APPDATA", "/appdata"),
            ]
            .into_iter()
            .find(|(key, _)| *key == name)
            .map(|(_, value)| std::ffi::OsString::from(value))
        };
        let real = if cfg!(target_os = "macos") {
            "/home/me/Library/Application Support/KChess"
        } else if cfg!(windows) {
            "/appdata/KChess"
        } else {
            "/xdg/KChess"
        };
        assert!(is_real_profile(Path::new(real), env));
        assert!(!is_real_profile(Path::new("/repo/.data/gpui-profile"), env));
    }

    #[test]
    fn an_empty_profile_is_refused() {
        let env = |_: &str| None;
        let refused = startable(Path::new(""), None, env).unwrap_err();

        assert!(refused.contains("--profile"), "{refused}");
        assert!(scratch_profile("").is_err());
        let relative = scratch_profile("scratch").unwrap();
        assert!(relative.is_absolute());
        assert_eq!(relative, std::env::current_dir().unwrap().join("scratch"));
    }

    #[cfg(unix)]
    #[test]
    fn a_linked_profile_starts_on_the_folder_checked() {
        let scratch = tempfile::tempdir().unwrap();
        let env = |_: &str| None;
        let target = scratch.path().join("target");
        std::fs::create_dir_all(&target).unwrap();
        let link = scratch.path().join("link");
        std::os::unix::fs::symlink(&target, &link).unwrap();
        let checked = startable(&link, None, env).unwrap();
        assert_eq!(checked, target.canonicalize().unwrap());
    }
}
