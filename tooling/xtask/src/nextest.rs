use std::path::{Path, PathBuf};
use std::process::Command;

use crate::pinned::{NEXTEST_LINUX_X64, NEXTEST_MACOS, Pin};
use crate::util::{Result, available, download, pinned, root, run_with, say};

pub fn program() -> Option<PathBuf> {
    if available("cargo", &["nextest", "--version"]) {
        return Some(PathBuf::from("cargo"));
    }
    let pin = pin(std::env::consts::OS, std::env::consts::ARCH)?;
    match unpacked(&pin, &root().join("target/nextest"), download) {
        Ok(program) => Some(program),
        Err(cause) => {
            say(&format!("cargo-nextest could not be downloaded: {cause}"));
            None
        }
    }
}

pub fn runner<'a>(nextest: Option<&'a Path>, args: &[String]) -> &'a Path {
    nextest
        .filter(|_| args.first().is_some_and(|first| first == "nextest"))
        .unwrap_or(Path::new("cargo"))
}

fn pin(os: &str, arch: &str) -> Option<Pin> {
    match (os, arch) {
        ("linux", "x86_64") => Some(NEXTEST_LINUX_X64),
        ("macos", _) => Some(NEXTEST_MACOS),
        _ => None,
    }
}

fn unpacked(
    pin: &Pin,
    folder: &Path,
    fetch: impl FnOnce(&str, &Path) -> Result,
) -> Result<PathBuf> {
    let folder = folder.join(pin.version);
    let program = folder.join("cargo-nextest");
    if program.is_file() {
        return Ok(program);
    }
    std::fs::create_dir_all(&folder).map_err(|cause| cause.to_string())?;
    let archive = folder.join(pin.file);
    pinned(pin.name, &pin.url(), pin.sha256, &archive, fetch)?;
    let part = tempfile::tempdir_in(&folder).map_err(|cause| cause.to_string())?;
    run_with(
        Command::new("tar")
            .arg("-xzf")
            .arg(&archive)
            .arg("-C")
            .arg(part.path()),
    )?;
    std::fs::rename(part.path().join("cargo-nextest"), &program)
        .map_err(|cause| format!("{}: {cause}", program.display()))?;
    Ok(program)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_missing_nextest_is_downloaded_once_and_only_when_it_is_the_pinned_one() {
        let work = tempfile::tempdir().unwrap();
        let made = work.path().join("made");
        std::fs::create_dir_all(&made).unwrap();
        std::fs::write(made.join("cargo-nextest"), "program").unwrap();
        let archive = work.path().join("nextest.tar.gz");
        run_with(
            Command::new("tar")
                .arg("-czf")
                .arg(&archive)
                .arg("-C")
                .arg(&made)
                .arg("cargo-nextest"),
        )
        .unwrap();
        let sha256: &'static str = crate::sums::file(&archive).unwrap().leak();
        let pin = Pin {
            sha256,
            ..NEXTEST_LINUX_X64
        };
        let folder = work.path().join("target");
        let copy = |_: &str, to: &Path| {
            std::fs::copy(&archive, to)
                .map(|_| ())
                .map_err(|cause| cause.to_string())
        };

        assert!(unpacked(&NEXTEST_LINUX_X64, &folder, copy).is_err());
        let program = unpacked(&pin, &folder, copy).unwrap();
        assert_eq!(std::fs::read_to_string(&program).unwrap(), "program");
        let again = unpacked(&pin, &folder, |_, _| Err("downloaded again".into()));
        assert_eq!(again.unwrap(), program);
    }

    #[test]
    fn only_nextests_own_commands_run_the_downloaded_program() {
        let downloaded = Path::new("target/nextest/cargo-nextest");
        let args = |first: &str| vec![first.to_string(), "run".to_string()];
        assert_eq!(runner(Some(downloaded), &args("nextest")), downloaded);
        assert_eq!(runner(Some(downloaded), &args("test")), Path::new("cargo"));
        assert_eq!(runner(None, &args("test")), Path::new("cargo"));
    }
}
