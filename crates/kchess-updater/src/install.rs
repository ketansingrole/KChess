use super::*;

pub fn installed() -> Option<Install> {
    let appimage = kchess_host::env::var_os("APPIMAGE").map(PathBuf::from);
    detect(
        std::env::consts::OS,
        &std::env::current_exe().ok()?,
        appimage,
    )
}

pub(crate) const BRIDGE_FOLDER: &str = "kchess-electron-bridge.app";

pub fn leave_bridge_folder() -> bool {
    if cfg!(debug_assertions) {
        return false;
    }
    leave_bridge(&Tools::system(), installed())
}

pub(crate) fn leave_bridge(tools: &Tools, install: Option<Install>) -> bool {
    let Some(Install {
        package: Package::MacZip,
        path,
    }) = install
    else {
        return false;
    };
    match rename_bridge_folder(&path) {
        Ok(Some(moved)) => {
            log(&format!("moved {} to {}", path.display(), moved.display()));
            reopen_after_exit(tools, &moved);
            true
        }
        Ok(None) => false,
        Err(cause) => {
            log(&format!("{} stays where it is ({cause})", path.display()));
            false
        }
    }
}

pub(crate) fn rename_bridge_folder(bundle: &Path) -> std::io::Result<Option<PathBuf>> {
    if bundle.file_name() != Some(BRIDGE_FOLDER.as_ref()) {
        return Ok(None);
    }
    let target = bundle.with_file_name(kchess_delta::installed::MAC_BUNDLE);
    if target.exists() {
        return Ok(None);
    }
    std::fs::rename(bundle, &target)?;
    Ok(Some(target))
}

pub(crate) fn detect(os: &str, exe: &Path, appimage: Option<PathBuf>) -> Option<Install> {
    let built = exe.components().any(|part| part.as_os_str() == "target");
    match os {
        "macos" => exe
            .ancestors()
            .nth(3)
            .filter(|bundle| bundle.extension().is_some_and(|ext| ext == "app"))
            .map(|bundle| Install {
                package: Package::MacZip,
                path: bundle.to_path_buf(),
            }),
        "windows" => {
            let folder = exe.parent()?;
            let uninstaller = std::fs::read_dir(folder)
                .ok()?
                .filter_map(Result::ok)
                .any(|entry| {
                    let name = entry.file_name().to_string_lossy().to_string();
                    name.starts_with("Uninstall ") && name.ends_with(".exe")
                });
            (!built && uninstaller).then(|| Install {
                package: Package::WindowsInstaller,
                path: folder.to_path_buf(),
            })
        }
        "linux" => match appimage.filter(|path| path.is_file()) {
            Some(path) => Some(Install {
                package: Package::AppImage,
                path,
            }),
            None => (!built && exe.starts_with("/opt")).then(|| Install {
                package: Package::Deb,
                path: exe.to_path_buf(),
            }),
        },
        _ => None,
    }
}

pub fn apply(
    staged: &Path,
    install: &Install,
    lock: &InstallLock,
    reopen: bool,
) -> Result<(), CoreError> {
    apply_with(&Tools::system(), staged, install, lock, reopen)
}

#[allow(
    clippy::disallowed_methods,
    reason = "off the UI thread (`on_runtime`), or at quit once the windows are closed; allowed, not expected, since some platforms' builds have no such call"
)]
pub(crate) fn apply_with(
    tools: &Tools,
    staged: &Path,
    install: &Install,
    lock: &InstallLock,
    reopen: bool,
) -> Result<(), CoreError> {
    match install.package {
        Package::MacZip => {
            replace(staged, &install.path)?;
            if reopen {
                reopen_after_exit(tools, &install.path);
            }
        }
        Package::WindowsInstaller => {
            let mut installer = installer_command(staged, reopen);
            installer.stdin(lock.inherited()?);
            installer.spawn().map_err(|cause| {
                CoreError::caused_by(said::UPDATE_INSTALLER_DID_NOT_START, cause)
            })?;
        }
        Package::AppImage => {
            swap_file(staged, &install.path)?;
            if reopen {
                reopen_after_exit(tools, &install.path);
            }
        }
        Package::Deb => {
            let status = Command::new(&tools.elevate)
                .args(["dpkg", "-i"])
                .arg(staged)
                .status()
                .map_err(|cause| {
                    CoreError::caused_by(said::UPDATE_COULD_NOT_ASK_PERMISSION, cause)
                })?;
            if !status.success() {
                return Err(CoreError::new(said::UPDATE_NOT_INSTALLED)
                    .with_detail(format!("dpkg ended with {status}")));
            }
            if reopen {
                reopen_after_exit(tools, &install.path);
            }
        }
    }
    Ok(())
}

pub(crate) fn installer_command(staged: &Path, reopen: bool) -> Command {
    let mut installer = Command::new(staged);
    installer.args(["--updated", "/S"]);
    if reopen {
        installer.arg("--force-run");
    }
    installer
}

pub(crate) fn aside(installed: &Path) -> PathBuf {
    installed.with_file_name(format!(
        ".{}-old",
        installed
            .file_name()
            .map(|name| name.to_string_lossy().to_string())
            .unwrap_or_default()
    ))
}

pub(crate) fn incoming(installed: &Path) -> PathBuf {
    installed.with_file_name(format!(
        ".{}.new",
        installed
            .file_name()
            .map(|name| name.to_string_lossy().to_string())
            .unwrap_or_default()
    ))
}

pub(crate) fn not_installed(cause: std::io::Error) -> CoreError {
    CoreError::caused_by(said::UPDATE_NOT_INSTALLED, cause)
}

pub(crate) fn replace(staged: &Path, installed: &Path) -> Result<(), CoreError> {
    replace_by(staged, installed, exchange)
}

pub(crate) fn replace_by(
    staged: &Path,
    installed: &Path,
    exchange: impl FnOnce(&Path, &Path) -> std::io::Result<()>,
) -> Result<(), CoreError> {
    let incoming = incoming(installed);
    let fail = not_installed;
    std::fs::remove_dir_all(&incoming)
        .ok_if_missing()
        .warn_on_err();
    if std::fs::rename(staged, &incoming).is_err() {
        copy_tree(staged, &incoming).map_err(|cause| {
            std::fs::remove_dir_all(&incoming)
                .ok_if_missing()
                .warn_on_err();
            fail(cause)
        })?;
    }
    let exchanged = exchange(&incoming, installed);
    std::fs::remove_dir_all(&incoming)
        .ok_if_missing()
        .warn_on_err();
    exchanged.map_err(|cause| CoreError::caused_by(said::UPDATE_COULD_NOT_REPLACE_KCHESS, cause))
}

#[cfg(target_os = "macos")]
pub(crate) fn exchange(a: &Path, b: &Path) -> std::io::Result<()> {
    use rustix::fs::{CWD, RenameFlags, renameat_with};
    renameat_with(CWD, a, CWD, b, RenameFlags::EXCHANGE).map_err(std::io::Error::from)
}

#[cfg(not(target_os = "macos"))]
pub(crate) fn exchange(_: &Path, _: &Path) -> std::io::Result<()> {
    Err(std::io::ErrorKind::Unsupported.into())
}

pub(crate) fn swap_file(staged: &Path, installed: &Path) -> Result<(), CoreError> {
    let incoming = incoming(installed);
    let fail = not_installed;
    std::fs::copy(staged, &incoming).map_err(fail)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        std::fs::set_permissions(&incoming, std::fs::Permissions::from_mode(0o755))
            .map_err(fail)?;
    }
    std::fs::rename(&incoming, installed).map_err(|cause| {
        std::fs::remove_file(&incoming)
            .ok_if_missing()
            .warn_on_err();
        fail(cause)
    })
}

pub(crate) fn copy_tree(from: &Path, to: &Path) -> std::io::Result<()> {
    std::fs::create_dir_all(to)?;
    for entry in std::fs::read_dir(from)? {
        let entry = entry?;
        let target = to.join(entry.file_name());
        if entry.file_type()?.is_dir() {
            copy_tree(&entry.path(), &target)?;
        } else {
            std::fs::copy(entry.path(), &target)?;
        }
    }
    Ok(())
}

pub(crate) fn reopen_after_exit(tools: &Tools, target: &Path) {
    let result = reopen_command(target, tools.after)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn();
    if let Err(cause) = result {
        log(&format!("relaunch failed: {cause}"));
    }
}

pub(crate) fn reopen_command(target: &Path, after: u32) -> Command {
    let open = if cfg!(target_os = "macos") {
        "open -n \"$0\""
    } else {
        "exec \"$0\""
    };
    let mut shell = Command::new("sh");
    shell
        .arg("-c")
        .arg(format!(
            "while kill -0 \"$1\" 2>/dev/null; do sleep 0.2; done; {open}"
        ))
        .arg(target)
        .arg(after.to_string());
    shell
}

pub struct InstallLock {
    pub(crate) held: std::fs::File,
}

pub(crate) const INSTALLING: &str = ".install-";

impl InstallLock {
    pub(crate) fn path(root: &Path, installed: &Path) -> PathBuf {
        let installed = std::fs::canonicalize(installed).unwrap_or_else(|_| installed.into());
        let digest = Sha256::digest(installed.as_os_str().as_encoded_bytes());
        let name: String = digest[..8]
            .iter()
            .map(|byte| format!("{byte:02x}"))
            .collect();
        root.join(format!("{INSTALLING}{name}.lock"))
    }

    pub fn take(root: &Path, installed: &Path) -> Result<Self, CoreError> {
        let file = std::fs::File::options()
            .create(true)
            .truncate(false)
            .write(true)
            .open(Self::path(root, installed))
            .map_err(not_installed)?;
        match file.try_lock() {
            Ok(()) => Ok(Self { held: file }),
            Err(std::fs::TryLockError::WouldBlock) => {
                Err(CoreError::new(said::UPDATE_BEING_INSTALLED))
            }
            Err(std::fs::TryLockError::Error(cause)) => Err(not_installed(cause)),
        }
    }

    pub(crate) fn inherited(&self) -> Result<Stdio, CoreError> {
        self.held
            .try_clone()
            .map(Stdio::from)
            .map_err(not_installed)
    }
}

pub(crate) fn clear_stopped(root: &Path) {
    let Ok(entries) = std::fs::read_dir(root) else {
        return;
    };
    for entry in entries.filter_map(Result::ok) {
        let path = entry.path();
        let name = entry.file_name().to_string_lossy().to_string();
        if name == ".lock" || name == KEPT || name.starts_with(INSTALLING) {
            continue;
        }
        if let Some(folder) = name.strip_suffix(".lock") {
            let Ok(lock) = std::fs::File::options().write(true).open(&path) else {
                continue;
            };
            if lock.try_lock().is_ok() {
                std::fs::remove_dir_all(root.join(folder))
                    .ok_if_missing()
                    .warn_on_err();
                drop(lock);
                std::fs::remove_file(&path).ok_if_missing().warn_on_err();
            }
        } else if !root.join(format!("{name}.lock")).exists() {
            std::fs::remove_dir_all(&path).ok_if_missing().warn_on_err();
        }
    }
}

pub fn tidy(install: Option<&Install>, root: Option<&Path>) {
    let _installing = match (install, root) {
        (Some(install), Some(root)) => match InstallLock::take(root, &install.path) {
            Ok(lock) => Some(lock),
            Err(_) => return,
        },
        _ => None,
    };
    match install {
        Some(Install {
            package: Package::MacZip,
            path,
        }) => {
            std::fs::remove_dir_all(aside(path))
                .ok_if_missing()
                .warn_on_err();
            std::fs::remove_dir_all(incoming(path))
                .ok_if_missing()
                .warn_on_err();
        }
        Some(Install {
            package: Package::AppImage,
            path,
        }) => {
            std::fs::remove_file(incoming(path))
                .ok_if_missing()
                .warn_on_err();
        }
        Some(Install {
            package: Package::Deb,
            path,
        }) => {
            if let Some(root) = root {
                let held = InstallLock::path(root, path);
                let unfinished_helper_files = ["deb", "outcome.log", "outcome.new"];
                for left in unfinished_helper_files {
                    std::fs::remove_file(held.with_extension(left))
                        .ok_if_missing()
                        .warn_on_err();
                }
            }
        }
        _ => {}
    }
}

pub fn apply_on_quit(staged: &Path, install: &Install, reopen: bool) -> Result<(), CoreError> {
    apply_on_quit_in(
        &Tools::system(),
        &downloads_root()?,
        staged,
        install,
        reopen,
    )
}

pub(crate) fn apply_on_quit_in(
    tools: &Tools,
    root: &Path,
    staged: &Path,
    install: &Install,
    reopen: bool,
) -> Result<(), CoreError> {
    let lock = InstallLock::take(root, &install.path)?;
    if install.package != Package::Deb {
        apply_with(tools, staged, install, &lock, reopen)?;
    } else {
        deb_helper(root, staged, install, &lock, tools.after, &tools.elevate)?;
    }
    hold_until_exit(lock);
    Ok(())
}

fn hold_until_exit(lock: InstallLock) {
    std::mem::forget(lock);
}

pub(crate) fn deb_helper(
    root: &Path,
    staged: &Path,
    install: &Install,
    lock: &InstallLock,
    after: u32,
    elevate: &std::ffi::OsStr,
) -> Result<std::process::Child, CoreError> {
    let held = InstallLock::path(root, &install.path);
    let package = held.with_extension("deb");
    std::fs::rename(staged, &package).map_err(not_installed)?;
    let helper = Command::new("sh")
        .arg("-c")
        .arg(DEB_HELPER)
        .arg("kchess-update")
        .arg(&package)
        .arg(after.to_string())
        .arg(held.with_extension(OUTCOME))
        .arg(elevate)
        .stdin(lock.inherited()?)
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn();
    helper.map_err(|cause| {
        std::fs::remove_file(&package).ok_if_missing().warn_on_err();
        not_installed(cause)
    })
}

pub(crate) const OUTCOME: &str = "outcome";

pub(crate) const DEB_HELPER: &str = r#"exec 9<&0 0</dev/null
while kill -0 "$2" 2>/dev/null; do sleep 0.2; done
"$4" dpkg -i "$1" 9<&- >/dev/null 2>"$3.log"
echo $? > "$3.new"
tail -c 2000 "$3.log" >> "$3.new"
mv -f "$3.new" "$3"
rm -f "$1" "$3.log""#;

pub(crate) const PKEXEC_PROMPT_DISMISSED: &str = "126";

pub fn last_install_error(install: Option<&Install>, root: Option<&Path>) -> Option<Said> {
    let (Some(install), Some(root)) = (install, root) else {
        return None;
    };
    let held = InstallLock::path(root, &install.path);
    let earlier_helper_failure = held.with_extension("failed");
    if std::fs::remove_file(earlier_helper_failure).is_ok() {
        log("the last update was not installed");
        return Some(said::LAST_UPDATE_NOT_INSTALLED);
    }
    let outcome = held.with_extension(OUTCOME);
    let recorded = std::fs::read_to_string(&outcome).ok()?;
    std::fs::remove_file(&outcome).ok_if_missing().warn_on_err();
    let (status, said) = recorded.split_once('\n').unwrap_or((&recorded, ""));
    match status.trim() {
        "0" => {
            log("the update was installed");
            None
        }
        PKEXEC_PROMPT_DISMISSED => {
            log("the update was not installed: permission was not given");
            None
        }
        status => {
            log(&format!(
                "the update was not installed (status {status}): {}",
                said.trim()
            ));
            Some(said::LAST_UPDATE_NOT_INSTALLED)
        }
    }
}
