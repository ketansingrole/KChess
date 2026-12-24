use std::path::Path;
use std::process::Stdio;
use std::time::Duration;

use kchess_contracts::voice::Speech;
use tokio::process::Command;

const SLOWEST_FIRST_USE_MEASURED: Duration = Duration::from_secs(23);
const LONGEST: Duration = SLOWEST_FIRST_USE_MEASURED.saturating_mul(2);
const WAV_HEADER_BYTES: usize = 44;

#[derive(Debug, PartialEq, Eq)]
pub(super) enum Ran {
    Well,
    Badly,
    Missing,
    Stopped,
}

pub(super) async fn run(command: &mut Command) -> Ran {
    run_for(command, LONGEST).await
}

async fn run_for(command: &mut Command, longest: Duration) -> Ran {
    let quiet = command
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .kill_on_drop(true);
    let mut child = match crate::process::spawn(quiet) {
        Ok(child) => child,
        Err(cause) if cause.kind() == std::io::ErrorKind::NotFound => return Ran::Missing,
        Err(_) => return Ran::Badly,
    };
    match tokio::time::timeout(longest, child.wait()).await {
        Ok(Ok(status)) if status.success() => Ran::Well,
        Ok(_) => Ran::Badly,
        Err(_) => Ran::Stopped,
    }
}

pub(super) async fn record(command: impl FnOnce(&Path) -> Command) -> Result<Speech, Ran> {
    let folder = tempfile::tempdir().map_err(|_| Ran::Badly)?;
    let recording = folder.path().join("speech.wav");
    match run(&mut command(&recording)).await {
        Ran::Well => {}
        ran => return Err(ran),
    }
    match tokio::fs::read(&recording).await {
        Ok(wav) if wav.len() > WAV_HEADER_BYTES => Ok(super::recorded(&wav)),
        _ => Err(Ran::Badly),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn a_program_that_hangs_is_stopped() {
        let mut hanging = Command::new("sleep");
        let ran = run_for(hanging.arg("30"), Duration::from_millis(50));
        let ended = tokio::time::timeout(Duration::from_secs(20), ran).await;
        assert_eq!(ended, Ok(Ran::Stopped));
    }

    #[tokio::test(start_paused = true)]
    async fn a_voice_still_loading_on_its_first_use_is_waited_for() {
        let begun = tokio::time::Instant::now();
        let ran = run(Command::new("sleep").arg("30")).await;
        assert_eq!(ran, Ran::Stopped);
        assert!(begun.elapsed() > SLOWEST_FIRST_USE_MEASURED);
    }

    #[tokio::test]
    async fn a_missing_program_is_told_from_one_that_fails() {
        let ran = async |name: &str| run(&mut Command::new(name)).await;
        assert_eq!(ran("kchess-no-such-voice").await, Ran::Missing);
        assert_eq!(ran("false").await, Ran::Badly);
        assert_eq!(ran("true").await, Ran::Well);
    }

    fn writes(bytes: &'static str) -> impl FnOnce(&Path) -> Command {
        move |path| {
            let mut shell = Command::new("sh");
            shell
                .args(["-c", &format!("printf '%{bytes}s' x > \"$0\"")])
                .arg(path);
            shell
        }
    }

    #[tokio::test]
    async fn a_recording_without_sound_is_a_failure() {
        assert_eq!(record(writes("44")).await, Err(Ran::Badly));
        assert!(matches!(
            record(writes("45")).await,
            Ok(Speech::Recorded { .. })
        ));
    }
}
