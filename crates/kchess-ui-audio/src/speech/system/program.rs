use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

use super::{Failure, Made};

const LONGEST: Duration = Duration::from_secs(10);
const CHECK_EVERY: Duration = Duration::from_millis(10);

#[derive(Debug, PartialEq, Eq)]
pub(super) enum Ran {
    Well,
    Badly,
    Missing,
}

pub(super) fn run(command: &mut Command) -> Ran {
    run_for(command, LONGEST)
}

fn run_for(command: &mut Command, longest: Duration) -> Ran {
    let quiet = command
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    let mut child = match quiet.spawn() {
        Ok(child) => child,
        Err(cause) if cause.kind() == std::io::ErrorKind::NotFound => return Ran::Missing,
        Err(_) => return Ran::Badly,
    };
    let started = Instant::now();
    while started.elapsed() < longest {
        match child.try_wait() {
            Ok(Some(status)) if status.success() => return Ran::Well,
            Ok(Some(_)) | Err(_) => return Ran::Badly,
            Ok(None) => std::thread::sleep(CHECK_EVERY),
        }
    }
    let _ = child.kill();
    reap(&mut child);
    Ran::Badly
}

#[expect(
    clippy::disallowed_methods,
    reason = "the program was killed, and speech is made on the background executor"
)]
fn reap(child: &mut std::process::Child) {
    let _ = child.wait();
}

struct Recording(PathBuf);

impl Recording {
    fn new() -> Self {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let number = NEXT.fetch_add(1, Ordering::Relaxed);
        let name = format!("kchess-speech-{}-{number}.wav", std::process::id());
        Recording(std::env::temp_dir().join(name))
    }
}

impl Drop for Recording {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

pub(super) fn record(command: impl FnOnce(&Path) -> Command) -> Result<Made, Ran> {
    let recording = Recording::new();
    match run(&mut command(&recording.0)) {
        Ran::Well => {}
        ran => return Err(ran),
    }
    match crate::voice::capture::read_wav(&recording.0) {
        Ok((samples, rate)) if !samples.is_empty() => Ok(Made::Audio { samples, rate }),
        _ => Err(Ran::Badly),
    }
}

impl From<Ran> for Failure {
    fn from(ran: Ran) -> Self {
        match ran {
            Ran::Missing => Failure::NoVoice,
            Ran::Well | Ran::Badly => Failure::Failed,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_program_that_hangs_is_stopped() {
        let began = Instant::now();
        let ran = run_for(Command::new("sleep").arg("30"), Duration::from_millis(50));
        assert_eq!(ran, Ran::Badly);
        assert!(began.elapsed() < Duration::from_secs(20));
    }

    #[test]
    fn a_missing_program_is_told_from_one_that_fails() {
        assert_eq!(run(&mut Command::new("kchess-no-such-voice")), Ran::Missing);
        assert_eq!(run(&mut Command::new("false")), Ran::Badly);
        assert_eq!(run(&mut Command::new("true")), Ran::Well);
    }

    #[test]
    fn a_recording_is_read_and_removed() {
        let mut kept = PathBuf::new();
        let made = record(|path| {
            kept = path.to_path_buf();
            let mut copy = Command::new("sh");
            copy.args(["-c", "printf 'not a recording' > \"$0\""])
                .arg(path);
            copy
        });
        assert_eq!(made, Err(Ran::Badly));
        assert!(!kept.exists());
    }
}
