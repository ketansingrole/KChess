pub mod binaries;
#[cfg(unix)]
mod elf;
#[cfg(unix)]
pub(crate) mod linux;
#[cfg(any(target_os = "macos", all(test, unix)))]
mod mac;
#[cfg(any(target_os = "macos", all(test, unix)))]
mod mas;
pub mod windows;

use std::path::{Path, PathBuf};
use std::process::Command;

use kchess_delta::{Asset, installed};

use crate::util::{RELEASE_BUILD_QUIET, Result, root, run_quiet_for, say};

pub const MACOS_MINIMUM: &str = "12.0";
pub const AUTHOR: &str = "Ketan Singrole";
pub const COPYRIGHT: &str = "Copyright © 2026 Ketan Singrole. Licensed under the GPL-3.0-or-later.";
#[cfg(unix)]
pub const SYNOPSIS: &str = "Desktop chess: Stockfish, Lichess, puzzles and training";
#[cfg(unix)]
pub const DESCRIPTION: &str =
    "A desktop chess app: play Stockfish, play on Lichess, follow friends, review games.";

pub const NAME: &str = "KChess";
pub const GUID: &str = "6bb66f38-a1a5-5ec8-b24f-c899466885ca";

pub struct Identity {
    pub name: &'static str,
    #[cfg(any(target_os = "macos", all(test, unix)))]
    pub app_id: &'static str,
    #[cfg(any(target_os = "macos", all(test, unix)))]
    pub mac_exe: &'static str,
    pub windows_exe: &'static str,
    #[cfg(unix)]
    pub linux_exe: &'static str,
    #[cfg(unix)]
    pub package: &'static str,
    pub guid: &'static str,
    pub version: String,
}

impl Identity {
    pub fn new(version: String) -> Identity {
        Identity {
            name: NAME,
            #[cfg(any(target_os = "macos", all(test, unix)))]
            app_id: "com.kchess.app",
            #[cfg(any(target_os = "macos", all(test, unix)))]
            mac_exe: "kchess",
            windows_exe: "KChess",
            #[cfg(unix)]
            linux_exe: "kchess",
            #[cfg(unix)]
            package: "kchess",
            guid: GUID,
            version,
        }
    }

    pub fn asset(&self, asset: Asset) -> String {
        asset.released(&self.version)
    }
}

const LICENSES: &str = "THIRD_PARTY_LICENSES.txt";

pub struct Built {
    pub app: PathBuf,
    pub service: PathBuf,
    pub cli: PathBuf,
    pub stockfish: PathBuf,
    pub fairy: PathBuf,
    pub voice: PathBuf,
    pub licenses: PathBuf,
}

impl Built {
    pub fn programs(&self, app: &str, cli: bool) -> Vec<(&Path, String)> {
        let mut programs = vec![
            (self.app.as_path(), installed::program(app)),
            (
                self.stockfish.as_path(),
                installed::program(installed::STOCKFISH),
            ),
            (
                self.fairy.as_path(),
                installed::program(installed::FAIRY_STOCKFISH),
            ),
            (
                self.service.as_path(),
                installed::program(installed::SERVICE),
            ),
        ];
        if cli {
            programs.push((self.cli.as_path(), installed::program(installed::CLI)));
        }
        programs
    }
}

pub fn stage_folder(built: &Built, folder: &Path, app: &str) -> Result {
    for (from, name) in built.programs(app, true) {
        copy_program(from, &folder.join(name))?;
    }
    copy_voice(built, folder)?;
    copy_licenses(built, folder)
}

pub fn copy_licenses(built: &Built, dir: &Path) -> Result {
    std::fs::copy(&built.licenses, dir.join(LICENSES))
        .map(|_| ())
        .map_err(|cause| cause.to_string())
}

pub fn copy_program(from: &Path, to: &Path) -> Result {
    if let Some(parent) = to.parent() {
        std::fs::create_dir_all(parent).map_err(|cause| cause.to_string())?;
    }
    std::fs::copy(from, to).map_err(|cause| format!("Cannot copy {}: {cause}", from.display()))?;
    executable(to)
}

pub fn executable(path: &Path) -> Result {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o755))
            .map_err(|cause| cause.to_string())?;
    }
    let _ = path;
    Ok(())
}

pub fn copy_voice(built: &Built, dir: &Path) -> Result<Vec<PathBuf>> {
    let target = dir.join(installed::VOICE);
    std::fs::create_dir_all(&target).map_err(|cause| cause.to_string())?;
    let mut code = Vec::new();
    for entry in std::fs::read_dir(&built.voice)
        .map_err(|cause| cause.to_string())?
        .flatten()
    {
        let to = target.join(entry.file_name());
        std::fs::copy(entry.path(), &to).map_err(|cause| cause.to_string())?;
        if !entry.file_name().to_string_lossy().ends_with(".txt") {
            executable(&to)?;
            code.push(to);
        }
    }
    Ok(code)
}

const DEV_BUILD_MARKER: &str = "kchess-dev-build-badge";

fn verify_no_dev_build(path: &Path) -> Result {
    let bytes = std::fs::read(path).map_err(|cause| cause.to_string())?;
    if bytes
        .windows(DEV_BUILD_MARKER.len())
        .any(|window| window == DEV_BUILD_MARKER.as_bytes())
    {
        return Err(format!(
            "{} contains the development build badge ({DEV_BUILD_MARKER}).",
            path.display()
        ));
    }
    Ok(())
}

fn compile(os: &str) -> Command {
    let mut cargo = Command::new("cargo");
    cargo.args(["build", "--release", "--locked"]);
    for package in crate::members::shipped() {
        cargo.args(["-p", package]);
    }
    cargo.args(["--features", "kchess-core/packaged"]);
    if os == "linux" {
        cargo.args(["--config", LINUX_STRIP]);
    }
    cargo
}

const LINUX_STRIP: &str = "profile.release.strip=\"debuginfo\"";

const STOCKFISH_DIR: &str = "package/stockfish";

fn build(skip: bool) -> Result<Built> {
    let target = root().join("target/release");
    if !skip {
        say("Building the app, core service, command line and voice helper (release)…");
        run_quiet_for(&mut compile(std::env::consts::OS), RELEASE_BUILD_QUIET)?;
    }
    let voice = crate::voice::stage("release")?;
    let fairy = crate::fairy::build()?;
    let stockfish = crate::engines::stockfish(&root().join("target").join(STOCKFISH_DIR), true)?;
    let licenses = root().join("target/package").join(LICENSES);
    std::fs::create_dir_all(root().join("target/package")).map_err(|cause| cause.to_string())?;
    crate::licenses::write(&licenses)?;
    let built = Built {
        app: target.join(installed::program("KChess")),
        service: target.join(installed::program(installed::SERVICE)),
        cli: target.join(installed::program(installed::CLI)),
        stockfish,
        fairy,
        voice,
        licenses,
    };
    verify_no_dev_build(&built.app)?;
    Ok(built)
}

fn released(snap: bool) -> &'static [Asset] {
    if snap {
        &[Asset::Snap]
    } else if cfg!(target_os = "macos") {
        &[Asset::MacZip, Asset::MacDmg]
    } else if cfg!(windows) {
        &[Asset::WindowsInstaller]
    } else {
        &[Asset::AppImage, Asset::Deb]
    }
}

fn check_released(out: &Path, identity: &Identity, kinds: &[Asset]) -> Result {
    for kind in kinds {
        let path = out.join(identity.asset(*kind));
        if std::fs::metadata(&path).map_or(true, |file| file.len() == 0) {
            return Err(format!("Packaging made no {}.", path.display()));
        }
    }
    Ok(())
}

fn clear_out(out: &Path, snap: bool, store: bool) {
    if !snap && !store {
        let _ = std::fs::remove_dir_all(out);
    }
}

#[derive(Debug, Default, PartialEq)]
struct Options {
    build_only: bool,
    skip: bool,
    snap: bool,
    store: bool,
}

fn options(args: &[String]) -> Options {
    let flag = |name: &str| args.iter().any(|arg| arg == name);
    Options {
        build_only: flag("--build-only"),
        skip: flag("--skip-build"),
        snap: flag("--snap"),
        store: flag("--mas"),
    }
}

pub fn run(args: &[String]) -> Result {
    let Options {
        build_only,
        skip,
        snap,
        store,
    } = options(args);
    if build_only {
        say("Building the app, core service, command line and voice helper (release)…");
        return run_quiet_for(&mut compile(std::env::consts::OS), RELEASE_BUILD_QUIET);
    }
    let version = std::env::var("KCHESS_PACKAGE_VERSION")
        .ok()
        .filter(|version| !version.is_empty())
        .map_or_else(crate::util::version, Ok)?;
    let identity = Identity::new(version);
    let built = build(skip)?;
    let out = root().join("apps/gpui/dist");
    let stage = root().join("target/package/stage");
    clear_out(&out, snap, store);
    let _ = std::fs::remove_dir_all(&stage);
    std::fs::create_dir_all(&out).map_err(|cause| cause.to_string())?;
    std::fs::create_dir_all(&stage).map_err(|cause| cause.to_string())?;
    #[cfg(target_os = "macos")]
    if store {
        let _ = std::fs::remove_dir_all(out.join("mas"));
        for pkg in mas::package(&identity, &built, &stage, &out)? {
            say(&format!("Done: {}", pkg.display()));
        }
        return Ok(());
    }
    #[cfg(not(target_os = "macos"))]
    if store {
        return Err("The Mac App Store package is built on macOS.".into());
    }
    #[cfg(target_os = "macos")]
    let packages = mac::package(&identity, &built, &stage, &out)?;
    #[cfg(windows)]
    let packages = windows::package(&identity, &built, &stage, &out)?;
    #[cfg(all(unix, not(target_os = "macos")))]
    let packages = if snap {
        linux::package_snap(&identity, &built, &stage, &out)?
    } else {
        linux::package(&identity, &built, &stage, &out)?
    };
    #[cfg(not(all(unix, not(target_os = "macos"))))]
    if snap {
        return Err("The Snap is built on Linux.".into());
    }
    for package in &packages {
        say(&format!("Packaged {}", package.display()));
    }
    check_released(&out, &identity, released(snap))?;
    let sums = crate::sums::write(&out)?;
    say(&format!("Done: {}", out.display()));
    eprint!("{sums}");
    Ok(())
}
