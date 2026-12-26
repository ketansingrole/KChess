use std::fs::{self, File, OpenOptions};
use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};

use kchess_contracts::Level;

const MAX_FILE_BYTES: u64 = 512 * 1024;

struct FileLog {
    dir: PathBuf,
    size: u64,
}

static LOG: OnceLock<Mutex<FileLog>> = OnceLock::new();

impl FileLog {
    fn path(&self, index: u32) -> PathBuf {
        path(&self.dir, index)
    }

    fn append(&mut self, line: &str) -> std::io::Result<()> {
        let bytes = &line.as_bytes()[..line.len().min(MAX_FILE_BYTES as usize)];
        if self.size + bytes.len() as u64 > MAX_FILE_BYTES {
            if fs::metadata(self.path(0)).is_ok_and(|meta| meta.len() > 0) {
                let _ = fs::remove_file(self.path(2));
                let _ = fs::rename(self.path(1), self.path(2));
                fs::rename(self.path(0), self.path(1))?;
            }
            self.size = 0;
        }
        open(&self.path(0))?.write_all(bytes)?;
        self.size += bytes.len() as u64;
        Ok(())
    }
}

fn path(dir: &Path, index: u32) -> PathBuf {
    if index == 0 {
        dir.join("kchess.log")
    } else {
        dir.join(format!("kchess.{index}.log"))
    }
}

fn open(path: &Path) -> std::io::Result<File> {
    let mut options = OpenOptions::new();
    options.create(true).append(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    options.open(path)
}

pub fn init(data_dir: &Path) {
    let dir = data_dir.join("logs");
    if let Err(cause) = fs::create_dir_all(&dir) {
        eprintln!("WARN [diagnostics] Diagnostics unavailable: {cause}");
        return;
    }
    #[cfg(unix)]
    let _ = fs::set_permissions(&dir, std::os::unix::fs::PermissionsExt::from_mode(0o700));
    let size = fs::metadata(path(&dir, 0)).map_or(0, |meta| meta.len());
    let _ = LOG.set(Mutex::new(FileLog { dir, size }));
}

pub fn write(level: Level, scope: &str, message: &str) {
    if level == Level::Debug && kchess_host::env::var("KCHESS_DEBUG").as_deref() != Some("1") {
        return;
    }
    let _ = writeln!(std::io::stderr(), "{} [{scope}] {message}", level.name());
    if let Some(log) = LOG.get()
        && let Ok(mut log) = log.lock()
    {
        let time = kchess_ui::dates::rfc3339_millis(jiff::Timestamp::now());
        let line = redact(&format!(
            "{time} {} [{scope}] {message}\n",
            level.name().to_uppercase()
        ));
        let _ = log.append(&line);
    }
}

pub fn session_id() -> &'static str {
    static ID: OnceLock<String> = OnceLock::new();
    ID.get_or_init(|| {
        let mut bytes = [0u8; 16];
        if getrandom::fill(&mut bytes).is_err() {
            let now = jiff::Timestamp::now().as_nanosecond() as i64;
            bytes[..8].copy_from_slice(&now.to_le_bytes());
        }
        bytes.iter().map(|byte| format!("{byte:02x}")).collect()
    })
}

pub fn read() -> Vec<String> {
    let Some(log) = LOG.get() else {
        return Vec::new();
    };
    let Ok(log) = log.lock() else {
        return Vec::new();
    };
    [2, 1, 0]
        .into_iter()
        .filter_map(|index| fs::read_to_string(log.path(index)).ok())
        .map(|text| redact(&text))
        .collect()
}

use kchess_host::redact;

pub fn diagnostics(version: &str, problem: Option<&str>) -> String {
    let mut report = serde_json::json!({
        "generatedAt": kchess_ui::dates::rfc3339_millis(jiff::Timestamp::now()),
        "sessionId": session_id(),
        "version": version,
        "client": "gpui",
        "platform": std::env::consts::OS,
        "arch": std::env::consts::ARCH,
        "versions": { "app": "gpui" },
        "logs": read(),
    });
    if let Some(problem) = problem.map(str::trim).filter(|problem| !problem.is_empty()) {
        report["problem"] = serde_json::Value::String(redact(problem));
    }
    serde_json::to_string_pretty(&report).unwrap_or_default()
}

pub fn diagnostics_file_name() -> String {
    format!("kchess-diagnostics-{}.json", kchess_ui::dates::today_iso())
}

pub trait ResultExt<T> {
    #[track_caller]
    fn log_err(self) -> Option<T>;
    #[track_caller]
    fn warn_on_err(self) -> Option<T>;
}

impl<T, E: std::fmt::Display> ResultExt<T> for Result<T, E> {
    #[track_caller]
    fn log_err(self) -> Option<T> {
        let at = std::panic::Location::caller();
        self.map_err(|error| dropped(Level::Error, &error, at)).ok()
    }

    #[track_caller]
    fn warn_on_err(self) -> Option<T> {
        let at = std::panic::Location::caller();
        self.map_err(|error| dropped(Level::Warn, &error, at)).ok()
    }
}

fn dropped(level: Level, error: &dyn std::fmt::Display, at: &std::panic::Location<'_>) {
    write(
        level,
        "app",
        &format!("{error:#} (at {}:{})", at.file(), at.line()),
    );
}
