use std::path::{Path, PathBuf};
use std::process::Command;

use crate::util::{Result, download, pinned, root, run_with, say};

use crate::pinned::FAIRY_STOCKFISH;

const COMMIT: &str = FAIRY_STOCKFISH.version;

fn arch() -> Result<&'static str> {
    match (std::env::consts::OS, std::env::consts::ARCH) {
        ("macos", "aarch64") => Ok("apple-silicon"),
        (_, "x86_64") => Ok("x86-64-modern"),
        (os, arch) => Err(format!("No Fairy-Stockfish build for {os}-{arch}.")),
    }
}

const OWN_CPP_LIBRARY: &str = "-static-libstdc++";
const MACOS_FLAG: &str = "-mmacosx-version-min=";

fn target_macos(makefile: &str, minimum: &str) -> Result<String> {
    let mut parts = makefile.split(MACOS_FLAG);
    let mut out = parts.next().unwrap_or_default().to_string();
    let mut found = false;
    for part in parts {
        found = true;
        let version = part.find(|c: char| c.is_whitespace()).unwrap_or(part.len());
        out.push_str(MACOS_FLAG);
        out.push_str(minimum);
        out.push_str(&part[version..]);
    }
    if found {
        Ok(out)
    } else {
        Err(format!("Fairy-Stockfish's Makefile has no {MACOS_FLAG}."))
    }
}

fn stamp_of(commit: &str) -> String {
    let minimum = crate::package::MACOS_MINIMUM;
    format!("{commit} macOS {minimum} Linux {OWN_CPP_LIBRARY}")
}

pub fn build() -> Result<PathBuf> {
    build_with(&Source {
        dir: root().join("target/fairy-stockfish"),
        commit: COMMIT,
        sha256: FAIRY_STOCKFISH.sha256,
        fetch: download,
    })
}

struct Source<F> {
    dir: PathBuf,
    commit: &'static str,
    sha256: &'static str,
    fetch: F,
}

fn build_with(source: &Source<impl Fn(&str, &Path) -> Result>) -> Result<PathBuf> {
    let Source {
        dir,
        commit,
        sha256,
        fetch,
    } = source;
    let stamp = dir.join("bin/COMMIT");
    let target = dir.join("bin").join(kchess_delta::installed::program(
        kchess_delta::installed::FAIRY_STOCKFISH,
    ));
    if target.exists()
        && std::fs::read_to_string(&stamp).is_ok_and(|built| built.trim() == stamp_of(commit))
    {
        return Ok(target);
    }
    let cache = dir.join(format!("{commit}.tar.gz"));
    let url = crate::pinned::Pin {
        version: commit,
        ..FAIRY_STOCKFISH
    }
    .url();
    let what = format!("Fairy-Stockfish {}", &commit[..12]);
    pinned(&what, &url, sha256, &cache, fetch)?;
    let work = dir.join("work");
    let _ = std::fs::remove_dir_all(&work);
    std::fs::create_dir_all(&work).map_err(|cause| cause.to_string())?;
    run_with(
        Command::new("tar")
            .arg("-xzf")
            .arg(&cache)
            .arg("-C")
            .arg(&work),
    )?;
    let src = work.join(format!("Fairy-Stockfish-{commit}/src"));
    let makefile = src.join("Makefile");
    let text = std::fs::read_to_string(&makefile).map_err(|cause| cause.to_string())?;
    std::fs::write(
        &makefile,
        target_macos(&text, crate::package::MACOS_MINIMUM)?,
    )
    .map_err(|cause| cause.to_string())?;
    say(&format!("Building Fairy-Stockfish ({})…", arch()?));
    let jobs = std::thread::available_parallelism().map_or(2, usize::from);
    let arguments = format!("-j{jobs} build ARCH={} -C", arch()?);
    if cfg!(windows) {
        let src = src.to_string_lossy();
        let src = src.strip_prefix(r"\\?\").unwrap_or(&src).replace('\\', "/");
        run_with(
            Command::new(git_bash())
                .arg("-c")
                .arg(format!("mingw32-make {arguments} '{src}' COMP=mingw")),
        )?;
    } else {
        let mut make = Command::new("make");
        make.args(arguments.split(' ')).arg(&src);
        if cfg!(target_os = "linux") {
            make.env("LDFLAGS", OWN_CPP_LIBRARY);
        }
        run_with(&mut make)?;
    }
    let built = src.join(kchess_delta::installed::program("stockfish"));
    if let Some(parent) = target.parent() {
        std::fs::create_dir_all(parent).map_err(|cause| cause.to_string())?;
    }
    std::fs::copy(&built, &target)
        .map_err(|cause| format!("Make did not produce {}: {cause}", built.display()))?;
    std::fs::copy(
        work.join(format!("Fairy-Stockfish-{commit}/Copying.txt")),
        target.with_file_name("Copying.txt"),
    )
    .map_err(|cause| format!("Fairy-Stockfish's license is missing: {cause}"))?;
    std::fs::write(&stamp, stamp_of(commit)).map_err(|cause| cause.to_string())?;
    let _ = std::fs::remove_dir_all(&work);
    say(&format!("Built Fairy-Stockfish in {}.", target.display()));
    Ok(target)
}

fn git_bash() -> PathBuf {
    let exec_path = Command::new("git")
        .arg("--exec-path")
        .output()
        .ok()
        .and_then(|output| String::from_utf8(output.stdout).ok());
    exec_path
        .as_deref()
        .map(str::trim)
        .and_then(|path| {
            PathBuf::from(path)
                .ancestors()
                .nth(3)
                .map(|git| git.join("bin/bash.exe"))
        })
        .filter(|bash| bash.is_file())
        .unwrap_or_else(|| PathBuf::from("bash"))
}
