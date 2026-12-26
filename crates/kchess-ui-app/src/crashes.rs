use std::fs::{self, File};
use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, Once};
use std::time::SystemTime;

use kchess_contracts::Level;

use crate::log::ResultExt as _;
use kchess_host::disk::IoResultExt as _;

static MARKER: Mutex<Option<Marker>> = Mutex::new(None);
const PREFIX: &str = "running-";

pub fn report_panics() {
    static INSTALL: Once = Once::new();
    INSTALL.call_once(|| {
        let previous = std::panic::take_hook();
        std::panic::set_hook(Box::new(move |info| {
            crate::log::write(Level::Error, "panic", &describe(info));
            previous(info);
        }));
    });
}

fn describe(info: &std::panic::PanicHookInfo<'_>) -> String {
    let backtrace = std::backtrace::Backtrace::force_capture();
    format!("{}\n{backtrace}", kchess_host::panic_message(info))
}

pub fn watch(data_dir: &Path, version: &str) {
    let dir = data_dir.join("logs");
    for line in report_leftovers(&dir, system_crash_report_dir().as_deref()) {
        crate::log::write(Level::Warn, "diagnostics", &line);
    }
    if let Some(marker) = Marker::create(&dir, crate::log::session_id(), version).warn_on_err()
        && let Ok(mut current) = MARKER.lock()
    {
        *current = Some(marker);
    }
}

pub(crate) fn closed() {
    let marker = MARKER.lock().ok().and_then(|mut current| current.take());
    if let Some(marker) = marker {
        marker.remove().warn_on_err();
    }
}

struct Marker {
    file: File,
    path: PathBuf,
}

impl Marker {
    fn create(dir: &Path, session: &str, version: &str) -> std::io::Result<Marker> {
        let path = dir.join(format!("{PREFIX}{session}"));
        let mut file = File::create(&path)?;
        file.try_lock().map_err(std::io::Error::other)?;
        writeln!(file, "{version}")?;
        Ok(Marker { file, path })
    }

    fn remove(self) -> std::io::Result<()> {
        drop(self.file);
        fs::remove_file(&self.path).ok_if_missing()
    }
}

fn report_leftovers(dir: &Path, reports: Option<&Path>) -> Vec<String> {
    let Ok(entries) = fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut lines = Vec::new();
    for path in entries.flatten().map(|entry| entry.path()) {
        let marked = path
            .file_name()
            .and_then(|name| name.to_str())
            .is_some_and(|name| name.starts_with(PREFIX));
        if !marked {
            continue;
        }
        let Ok(mut file) = fs::OpenOptions::new().read(true).write(true).open(&path) else {
            continue;
        };
        let held_by_a_running_app = file.try_lock().is_err();
        if held_by_a_running_app {
            continue;
        }
        let mut version = String::new();
        std::io::Read::read_to_string(&mut file, &mut version).warn_on_err();
        let started = file.metadata().and_then(|meta| meta.modified()).ok();
        drop(file);
        fs::remove_file(&path).ok_if_missing().warn_on_err();
        let version = version.trim();
        let version = if version.is_empty() { "?" } else { version };
        // gpui-lints: allow(literal_text) the log's words, which only developers read
        let mut line = format!("KChess {version} did not quit cleanly the last time it ran");
        if let Some(report) = reports
            .zip(started)
            .and_then(|(dir, at)| newest_report(dir, at))
        {
            // gpui-lints: allow(literal_text) the log's words, which only developers read
            line.push_str(&format!("; the system's crash report is {report}"));
        }
        lines.push(line);
    }
    lines
}

fn system_crash_report_dir() -> Option<PathBuf> {
    if !cfg!(target_os = "macos") {
        return None;
    }
    let home = kchess_host::env::var_os("HOME")?;
    Some(Path::new(&home).join("Library/Logs/DiagnosticReports"))
}

fn newest_report(dir: &Path, since: SystemTime) -> Option<String> {
    fs::read_dir(dir)
        .ok()?
        .flatten()
        .filter_map(|entry| {
            let name = entry.file_name().into_string().ok()?;
            let ours = name.starts_with("KChess") && name.ends_with(".ips");
            let written = entry.metadata().and_then(|meta| meta.modified()).ok()?;
            (ours && written >= since).then_some((written, name))
        })
        .max()
        .map(|(_, name)| name)
}
