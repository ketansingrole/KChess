use std::fs::File;
use std::io;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::OnceLock;

pub fn workspace_binary(package: &str, name: &str) -> io::Result<Built> {
    let profile = profile_dir()?;
    let mut command = build_command(Path::new(env!("CARGO")), &profile, package, name);
    built(&profile, name, &run_key(), || {
        #[expect(
            clippy::disallowed_methods,
            reason = "the test waits for the build it needs"
        )]
        let status = command.status()?;
        if status.success() {
            Ok(())
        } else {
            Err(io::Error::other(format!("{name} did not build: {status}")))
        }
    })
}

pub fn own_copy(package: &str, name: &str, folder: &Path) -> io::Result<PathBuf> {
    let copy = folder.join(format!("{name}{}", std::env::consts::EXE_SUFFIX));
    workspace_binary(package, name)?.copy_to(&copy)?;
    Ok(copy)
}

pub struct Built {
    path: PathBuf,
    _lock: File,
}

impl Built {
    pub fn path(&self) -> &Path {
        &self.path
    }

    pub fn copy_to(&self, dest: &Path) -> io::Result<()> {
        let same = std::fs::read(&self.path)
            .ok()
            .zip(std::fs::read(dest).ok())
            .is_some_and(|(binary, copy)| binary == copy);
        if same {
            return Ok(());
        }
        let mut partial = dest.as_os_str().to_owned();
        partial.push(format!(".{}.partial", std::process::id()));
        let partial = PathBuf::from(partial);
        std::fs::copy(&self.path, &partial)?;
        std::fs::rename(&partial, dest)
    }
}

fn built(
    profile: &Path,
    name: &str,
    run: &str,
    build: impl FnOnce() -> io::Result<()>,
) -> io::Result<Built> {
    let lock = File::options()
        .create(true)
        .truncate(false)
        .write(true)
        .open(profile.join(".kchess-test-builds.lock"))?;
    lock.lock()?;
    let path = profile.join(format!("{name}{}", std::env::consts::EXE_SUFFIX));
    let stamp = profile.join(format!("{name}.test-run"));
    let current = std::fs::read_to_string(&stamp).is_ok_and(|built| built == run);
    if !current || !path.exists() {
        build()?;
        std::fs::write(&stamp, run)?;
    }
    Ok(Built { path, _lock: lock })
}

fn run_key() -> String {
    static KEY: OnceLock<String> = OnceLock::new();
    KEY.get_or_init(|| {
        kchess_host::env::var("NEXTEST_RUN_ID").unwrap_or_else(|| {
            let started = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap_or_default()
                .as_nanos();
            format!("process {} at {started}", std::process::id())
        })
    })
    .clone()
}

pub const LOCKS: [&str; 3] = [".cargo-lock", ".cargo-build-lock", ".cargo-artifact-lock"];

fn profile_dir() -> io::Result<PathBuf> {
    let exe = std::env::current_exe()?;
    let locked = |folder: &Path| LOCKS.iter().any(|lock| folder.join(lock).is_file());
    profile_of(&exe, locked)
        .ok_or_else(|| io::Error::other(format!("{} is in no Cargo profile", exe.display())))
}

fn profile_of(exe: &Path, is_profile: impl Fn(&Path) -> bool) -> Option<PathBuf> {
    exe.ancestors()
        .skip(1)
        .find(|folder| is_profile(folder))
        .filter(|profile| profile.parent().is_some())
        .map(Path::to_path_buf)
}

fn build_command(cargo: &Path, profile: &Path, package: &str, name: &str) -> Command {
    let mut build = Command::new(cargo);
    build.args(["build", "-q", "--locked", "-p", package, "--bin", name]);
    for (key, _) in std::env::vars_os() {
        if key.to_str().is_some_and(is_package_variable) {
            build.env_remove(key);
        }
    }
    build
        .arg("--target-dir")
        .arg(profile.parent().unwrap_or(profile));
    if profile.file_name().is_some_and(|name| name == "release") {
        build.arg("--release");
    }
    build
}

pub fn is_package_variable(key: &str) -> bool {
    key.starts_with("CARGO_PKG_")
        || key.starts_with("CARGO_BIN_EXE_")
        || matches!(
            key,
            "CARGO_MANIFEST_DIR"
                | "CARGO_MANIFEST_PATH"
                | "CARGO_CRATE_NAME"
                | "CARGO_PRIMARY_PACKAGE"
                | "CARGO_TARGET_TMPDIR"
                | "CARGO_BIN_NAME"
                | "OUT_DIR"
        )
}
