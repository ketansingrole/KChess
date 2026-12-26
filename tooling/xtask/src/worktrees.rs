use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use crate::util::Result;

const MERGED_IDLE: Duration = Duration::from_secs(2 * 3600);
const IDLE: Duration = Duration::from_secs(3 * 24 * 3600);
const LOW: u64 = 50_000_000_000;
const TOO_LOW: u64 = 15_000_000_000;
const FREE_SPACE_VAR: &str = "KCHESS_FREE_SPACE";

#[derive(Debug, PartialEq)]
struct Worktree {
    path: PathBuf,
    head: String,
}

#[derive(Debug)]
struct Folder {
    target: PathBuf,
    built: Option<SystemTime>,
    merged: bool,
}

pub fn sweep(root: &Path, dry_run: bool) -> Vec<String> {
    sweep_at(root, SystemTime::now(), dry_run, free_space)
}

fn sweep_at(
    root: &Path,
    now: SystemTime,
    dry_run: bool,
    free: impl Fn(&Path) -> Option<u64>,
) -> Vec<String> {
    let worktrees = match crate::util::git(root, &["worktree", "list", "--porcelain"], &[0]) {
        Ok(text) => checked_out_worktrees(&text),
        Err(cause) => return vec![format!("Could not list the other worktrees: {cause}")],
    };
    let own = std::fs::canonicalize(root).unwrap_or_else(|_| root.to_path_buf());
    let mut folders: Vec<Folder> = worktrees
        .iter()
        .filter(|worktree| std::fs::canonicalize(&worktree.path).ok().as_ref() != Some(&own))
        .filter_map(|worktree| folder(root, worktree))
        .collect();
    let mut messages = Vec::new();
    let verb = if dry_run { "Would delete" } else { "Deleted" };
    folders.retain(|folder| match why(folder, now) {
        Some(why) => {
            if dry_run || delete(&folder.target) {
                messages.push(format!("{verb} {}: {why}.", folder.target.display()));
            }
            false
        }
        None => true,
    });
    for folder in least_recent_first(folders) {
        if free(root).is_none_or(|bytes| bytes >= LOW) {
            break;
        }
        if dry_run || delete(&folder.target) {
            messages.push(format!(
                "{verb} {}: the disk has less than {} GB free.",
                folder.target.display(),
                LOW / 1_000_000_000
            ));
        }
        if dry_run {
            break;
        }
    }
    messages
}

pub fn enough_space(free: Option<u64>) -> Result {
    match free {
        Some(bytes) if bytes < TOO_LOW => Err(format!(
            "Only {:.1} GB is free on this disk, and a build needs about {} GB. Free some space \
             (remove worktrees you are done with: `git worktree remove <path>`) and try again.",
            bytes as f64 / 1e9,
            TOO_LOW / 1_000_000_000
        )),
        _ => Ok(()),
    }
}

fn checked_out_worktrees(porcelain: &str) -> Vec<Worktree> {
    porcelain
        .split("\n\n")
        .filter_map(|block| {
            let mut path = None;
            let mut head = None;
            for line in block.lines() {
                if let Some(rest) = line.strip_prefix("worktree ") {
                    path = Some(PathBuf::from(rest));
                } else if let Some(rest) = line.strip_prefix("HEAD ") {
                    head = Some(rest.to_string());
                } else if line == "bare" || line.starts_with("prunable") {
                    return None;
                }
            }
            Some(Worktree {
                path: path?,
                head: head?,
            })
        })
        .collect()
}

fn folder(root: &Path, worktree: &Worktree) -> Option<Folder> {
    let target = worktree.path.join("target");
    let is_folder = std::fs::symlink_metadata(&target).is_ok_and(|meta| meta.is_dir());
    if !is_folder {
        return None;
    }
    Some(Folder {
        built: last_built(&target),
        merged: crate::util::git(
            root,
            &["merge-base", "--is-ancestor", &worktree.head, "origin/main"],
            &[0],
        )
        .is_ok(),
        target,
    })
}

fn last_built(target: &Path) -> Option<SystemTime> {
    folders_a_build_writes(target)
        .iter()
        .filter_map(|folder| crate::util::modified(folder))
        .max()
}

fn folders_a_build_writes(target: &Path) -> Vec<PathBuf> {
    let mut folders = vec![target.to_path_buf()];
    for profile in crate::sweep::profile_folders(target) {
        for parent in ["build", "incremental"] {
            let parent = profile.join(parent);
            folders.extend(crate::util::subfolders(&parent));
            folders.push(parent);
        }
        folders.push(profile.join(".fingerprint"));
        folders.push(profile.join("deps"));
        folders.push(profile);
    }
    folders
}

fn why(folder: &Folder, now: SystemTime) -> Option<String> {
    let idle = now.duration_since(folder.built?).unwrap_or_default();
    if folder.merged && idle >= MERGED_IDLE {
        Some(format!("its work is on main, not built for {}", ago(idle)))
    } else if idle >= IDLE {
        Some(format!("not built for {}", ago(idle)))
    } else {
        None
    }
}

fn ago(duration: Duration) -> String {
    let hours = duration.as_secs() / 3600;
    if hours < 48 {
        format!("{hours} h")
    } else {
        format!("{} days", hours / 24)
    }
}

fn least_recent_first(folders: Vec<Folder>) -> Vec<Folder> {
    let mut known: Vec<Folder> = folders
        .into_iter()
        .filter(|folder| folder.built.is_some())
        .collect();
    known.sort_by_key(|folder| folder.built);
    known
}

fn delete(target: &Path) -> bool {
    let profiles = crate::sweep::profile_folders(target);
    let mut locks = Vec::new();
    for profile in &profiles {
        match crate::sweep::build_lock(profile) {
            Some(held) => locks.extend(held),
            None => return false,
        }
    }
    let held: Vec<PathBuf> = profiles
        .iter()
        .flat_map(|profile| crate::sweep::LOCKS.map(|name| profile.join(name)))
        .collect();
    remove_all_but(target, &held);
    drop(locks);
    std::fs::remove_dir_all(target).is_ok()
}

fn remove_all_but(folder: &Path, kept: &[PathBuf]) {
    let Ok(entries) = std::fs::read_dir(folder) else {
        return;
    };
    for path in entries.flatten().map(|entry| entry.path()) {
        if kept.contains(&path) {
            continue;
        }
        if std::fs::symlink_metadata(&path).is_ok_and(|meta| meta.file_type().is_symlink()) {
            let _ = std::fs::remove_file(&path);
            continue;
        }
        if kept.iter().any(|file| file.starts_with(&path)) {
            remove_all_but(&path, kept);
        } else if path.is_dir() {
            let _ = std::fs::remove_dir_all(&path);
        } else {
            let _ = std::fs::remove_file(&path);
        }
    }
}

pub fn free_space(path: &Path) -> Option<u64> {
    stated_free_space(std::env::var_os(FREE_SPACE_VAR)).or_else(|| measured_free_space(path))
}

fn stated_free_space(value: Option<std::ffi::OsString>) -> Option<u64> {
    value?.to_str()?.trim().parse().ok()
}

fn measured_free_space(path: &Path) -> Option<u64> {
    let mut command = if cfg!(windows) {
        let mut command = std::process::Command::new("powershell");
        command.args([
            "-NoProfile",
            "-NonInteractive",
            "-Command",
            &format!(
                "[System.IO.DriveInfo]::new('{}').AvailableFreeSpace",
                drive_letter(&path.display().to_string())?
            ),
        ]);
        command
    } else {
        let mut command = std::process::Command::new("df");
        command.arg("-Pk").arg(path);
        command
    };
    let out = command.output().ok().filter(|out| out.status.success())?;
    let text = String::from_utf8_lossy(&out.stdout);
    if cfg!(windows) {
        text.trim().parse().ok()
    } else {
        df_available(&text)
    }
}

fn drive_letter(path: &str) -> Option<char> {
    let mut chars = path.strip_prefix(r"\\?\").unwrap_or(path).chars();
    let letter = chars.next().filter(char::is_ascii_alphabetic)?;
    (chars.next() == Some(':')).then_some(letter)
}

fn df_available(text: &str) -> Option<u64> {
    let kilobytes: u64 = text
        .lines()
        .nth(1)?
        .split_whitespace()
        .nth(3)?
        .parse()
        .ok()?;
    kilobytes.checked_mul(1024)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::util::git;
    use std::fs::File;

    const HOUR: Duration = Duration::from_secs(3600);

    fn repo() -> (tempfile::TempDir, PathBuf, PathBuf) {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("root");
        std::fs::create_dir(&root).unwrap();
        let run = |at: &Path, args: &[&str]| git(at, args, &[0]).unwrap().trim().to_string();
        let commit = |at: &Path, message: &str| {
            run(
                at,
                &[
                    "-c",
                    "user.name=t",
                    "-c",
                    "user.email=t@t",
                    "-c",
                    "commit.gpgsign=false",
                    "commit",
                    "-q",
                    "--allow-empty",
                    "-m",
                    message,
                ],
            );
        };
        run(&root, &["init", "-q"]);
        commit(&root, "first");
        run(&root, &["update-ref", "refs/remotes/origin/main", "HEAD"]);
        let other = dir.path().join("other");
        run(
            &root,
            &[
                "worktree",
                "add",
                "-q",
                "-b",
                "work",
                other.to_str().unwrap(),
            ],
        );
        (dir, root, other)
    }

    fn built(checkout: &Path) -> PathBuf {
        let target = checkout.join("target");
        let profile = target.join("debug");
        std::fs::create_dir_all(profile.join("deps")).unwrap();
        std::fs::create_dir_all(profile.join(".fingerprint")).unwrap();
        std::fs::write(profile.join("deps/kchess-0123"), b"program").unwrap();
        std::fs::write(profile.join(".cargo-lock"), b"").unwrap();
        target
    }

    fn built_nested(checkout: &Path) -> PathBuf {
        let target = checkout.join("target");
        let profile = target.join("debug");
        let unit = profile.join("build/kchess-core/0123456789abcdef");
        std::fs::create_dir_all(unit.join("fingerprint")).unwrap();
        std::fs::create_dir_all(unit.join("out")).unwrap();
        std::fs::create_dir_all(profile.join("incremental/kchess_core-1abc")).unwrap();
        std::fs::write(unit.join("out/kchess_core-0123456789abcdef"), b"program").unwrap();
        std::fs::write(profile.join(".cargo-lock"), b"").unwrap();
        std::fs::write(profile.join(".cargo-build-lock"), b"").unwrap();
        target
    }

    fn sweep_after(root: &Path, idle: Duration, free: u64) -> Vec<String> {
        sweep_at(root, SystemTime::now() + idle, false, |_| Some(free))
    }

    #[test]
    fn a_merged_worktree_s_build_folder_goes_and_the_own_one_stays() {
        let (_dir, root, other) = repo();
        let own = built(&root);
        let theirs = built(&other);
        assert!(
            sweep_after(&root, HOUR, LOW).is_empty(),
            "built an hour ago"
        );
        assert!(theirs.is_dir());
        let said = sweep_after(&root, 3 * HOUR, LOW);
        assert!(!theirs.exists(), "{said:?}");
        assert!(
            own.is_dir(),
            "the checkout's own build folder is its own sweep's"
        );
        assert!(other.join(".git").exists(), "only the build folder goes");
        assert_eq!(said.len(), 1);
        assert!(said[0].ends_with("its work is on main, not built for 3 h."));
    }

    #[cfg(unix)]
    #[test]
    fn a_linked_build_folder_is_never_followed() {
        let (dir, root, other) = repo();
        let shared = built(&dir.path().join("shared"));
        std::os::unix::fs::symlink(&shared, other.join("target")).unwrap();
        let said = sweep_after(&root, 30 * 24 * HOUR, 0);
        assert!(said.is_empty(), "{said:?}");
        assert!(shared.join("debug/deps/kchess-0123").is_file());
    }

    #[cfg(unix)]
    #[test]
    fn a_linked_profile_folder_is_never_followed() {
        let (dir, root, other) = repo();
        let shared = built(&dir.path().join("shared"));
        let target = other.join("target");
        std::fs::create_dir(&target).unwrap();
        std::os::unix::fs::symlink(shared.join("debug"), target.join("debug")).unwrap();
        let said = sweep_after(&root, 30 * 24 * HOUR, 0);
        assert_eq!(said.len(), 1, "{said:?}");
        assert!(!target.exists());
        assert!(shared.join("debug/deps/kchess-0123").is_file());
    }

    #[test]
    fn low_space_takes_recent_folders_too_but_never_one_being_built() {
        let (_dir, root, other) = repo();
        git(
            &other,
            &[
                "-c",
                "user.name=t",
                "-c",
                "user.email=t@t",
                "-c",
                "commit.gpgsign=false",
                "commit",
                "-q",
                "--allow-empty",
                "-m",
                "unmerged",
            ],
            &[0],
        )
        .unwrap();
        let theirs = built(&other);
        let lock = File::options()
            .write(true)
            .open(theirs.join("debug/.cargo-lock"))
            .unwrap();
        lock.try_lock().unwrap();
        assert!(sweep_after(&root, Duration::ZERO, LOW - 1).is_empty());
        assert!(theirs.is_dir(), "a build holds its lock");
        drop(lock);
        let said = sweep_after(&root, Duration::ZERO, LOW - 1);
        assert!(!theirs.exists());
        assert!(
            said[0].ends_with("the disk has less than 50 GB free."),
            "{said:?}"
        );
    }

    #[test]
    fn a_build_folder_of_cargo_1_100_being_built_is_never_deleted() {
        let (_dir, root, other) = repo();
        let theirs = built_nested(&other);
        let lock = File::options()
            .write(true)
            .open(theirs.join("debug/.cargo-build-lock"))
            .unwrap();
        lock.try_lock().unwrap();
        assert!(sweep_after(&root, 4 * 24 * HOUR, LOW - 1).is_empty());
        assert!(
            theirs.join("debug/build/kchess-core").is_dir(),
            "a build holds its lock"
        );
        drop(lock);
        assert_eq!(sweep_after(&root, 4 * 24 * HOUR, LOW - 1).len(), 1);
        assert!(!theirs.exists());
    }

    #[test]
    fn a_dry_run_deletes_nothing() {
        let (_dir, root, other) = repo();
        let theirs = built(&other);
        let said = sweep_at(&root, SystemTime::now() + 3 * HOUR, true, |_| Some(LOW));
        assert!(theirs.is_dir());
        assert!(said[0].starts_with("Would delete"), "{said:?}");
    }
}
