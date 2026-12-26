use std::collections::HashSet;
use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};

use crate::util::say;

const MH_MAGIC_64: u32 = 0xfeed_facf;
const LC_SYMTAB: u32 = 0x2;
const N_OSO: u8 = 0x66;
const NLIST_64: usize = 16;
const LAST_SWEEP_MARKER: &str = ".kchess-swept";
const LONGEST_OBJECT_PATH: usize = 4096;

pub fn build_folder(dry_run: bool) -> crate::util::Result {
    let target = target_folder(std::env::var_os("CARGO_TARGET_DIR"));
    let root = crate::util::root();
    let mut messages = sweep_all(&target, &root, dry_run, cfg!(target_os = "macos"));
    messages.extend(crate::worktrees::sweep(&root, dry_run));
    for message in messages {
        say(&message);
    }
    let space = crate::worktrees::enough_space(crate::worktrees::free_space(&root));
    if dry_run {
        if let Err(why) = space {
            say(&format!("A build would be refused: {why}"));
        }
        Ok(())
    } else {
        space
    }
}

fn sweep_all(target: &Path, workspace: &Path, dry_run: bool, objects: bool) -> Vec<String> {
    let folders = profile_folders(target);
    let targets = crate::superseded::workspace_targets(workspace);
    let (units, unit_bytes) = folders
        .iter()
        .map(|profile| superseded(profile, targets.as_ref(), dry_run))
        .fold((0, 0), |(units, bytes), (more, size)| {
            (units + more, bytes + size)
        });
    let (files, bytes) = if objects {
        folders
            .iter()
            .map(|profile| sweep(profile, dry_run))
            .fold((0, 0), |(files, bytes), (more, size)| {
                (files + more, bytes + size)
            })
    } else {
        (0, 0)
    };
    [
        units_summary(units, unit_bytes, dry_run),
        summary(files, bytes, dry_run),
    ]
    .into_iter()
    .flatten()
    .collect()
}

fn summary(files: usize, bytes: u64, dry_run: bool) -> Option<String> {
    let plural = if files == 1 { "" } else { "s" };
    let verb = if dry_run { "Would delete" } else { "Deleted" };
    (files > 0).then(|| {
        format!(
            "{verb} {files} object file{plural} no program uses ({} MB).",
            bytes / 1_000_000
        )
    })
}

fn units_summary(units: usize, bytes: u64, dry_run: bool) -> Option<String> {
    let plural = if units == 1 { "" } else { "s" };
    let verb = if dry_run { "Would delete" } else { "Deleted" };
    (units > 0).then(|| {
        format!(
            "{verb} {units} build{plural} no current build uses ({:.1} GB).",
            bytes as f64 / 1e9
        )
    })
}

fn superseded(
    profile: &Path,
    targets: Option<&crate::superseded::Targets>,
    dry_run: bool,
) -> (usize, u64) {
    let Some(_lock) = build_lock(profile) else {
        return (0, 0);
    };
    let plan = crate::superseded::plan(profile, targets);
    if dry_run {
        (plan.units, plan.bytes)
    } else {
        (plan.units, crate::superseded::delete(&plan))
    }
}

fn target_folder(cargo_target_dir: Option<std::ffi::OsString>) -> PathBuf {
    cargo_target_dir
        .map(PathBuf::from)
        .unwrap_or_else(|| crate::util::root().join("target"))
}

pub(crate) fn profile_folders(target: &Path) -> Vec<PathBuf> {
    let is_profile = |folder: &Path| {
        folder.join("deps").is_dir() || LOCKS.iter().any(|name| folder.join(name).is_file())
    };
    let mut folders = Vec::new();
    for first in crate::util::subfolders(target) {
        if is_profile(&first) {
            folders.push(first.clone());
        }
        folders.extend(
            crate::util::subfolders(&first)
                .into_iter()
                .filter(|second| is_profile(second)),
        );
    }
    folders.sort();
    folders
}

fn object_folders(profile: &Path) -> Vec<PathBuf> {
    let mut folders: Vec<PathBuf> = crate::util::subfolders(&profile.join("build"))
        .iter()
        .flat_map(|package| crate::util::subfolders(package))
        .filter(|unit| unit.join("fingerprint").is_dir() && !unit.join("run").is_dir())
        .map(|unit| unit.join("out"))
        .filter(|out| out.is_dir())
        .collect();
    if profile.join("deps").is_dir() {
        folders.push(profile.join("deps"));
    }
    folders.sort();
    folders
}

fn sweep(profile: &Path, dry_run: bool) -> (usize, u64) {
    let Some(_lock) = build_lock(profile) else {
        return (0, 0);
    };
    let marker = profile.join(LAST_SWEEP_MARKER);
    let since = crate::util::modified(&marker);
    let built_before_last_sweep = |path: &Path| {
        since.is_some_and(|since| crate::util::modified(path).is_some_and(|built| built <= since))
    };
    let mut deleted = (0, 0);
    for folder in object_folders(profile) {
        let stale = stale(&crate::util::file_names(&folder), |image| {
            let path = folder.join(image);
            if built_before_last_sweep(&path) {
                Image::Kept
            } else {
                debug_map_of(&path)
            }
        });
        for name in stale {
            let path = folder.join(&name);
            let size = std::fs::metadata(&path).map_or(0, |file| file.len());
            if dry_run || std::fs::remove_file(&path).is_ok() {
                deleted = (deleted.0 + 1, deleted.1 + size);
            }
        }
    }
    if !dry_run {
        let _ = std::fs::write(&marker, b"");
    }
    deleted
}

pub(crate) use kchess_testkit::build::LOCKS;

pub(crate) fn build_lock(profile: &Path) -> Option<Vec<File>> {
    let mut held = Vec::new();
    for name in LOCKS {
        let path = profile.join(name);
        if !path.exists() {
            continue;
        }
        let file = File::options().read(true).write(true).open(&path).ok()?;
        file.try_lock().ok()?;
        held.push(file);
    }
    Some(held)
}

#[derive(Debug, PartialEq)]
enum Image {
    Missing,
    Kept,
    Names(HashSet<String>),
}

fn stale(names: &[String], image: impl Fn(&str) -> Image) -> Vec<String> {
    let present: HashSet<&str> = names.iter().map(String::as_str).collect();
    let mut images: std::collections::HashMap<&str, Image> = std::collections::HashMap::new();
    let mut stale = Vec::new();
    for name in names {
        let Some((unit, _)) = name
            .strip_suffix(".rcgu.o")
            .and_then(|object| object.split_once('.'))
        else {
            continue;
        };
        let known = images.entry(unit).or_insert_with(|| {
            let dylib = format!("lib{unit}.dylib");
            if present.contains(unit) {
                image(unit)
            } else if present.contains(dylib.as_str()) {
                image(&dylib)
            } else {
                Image::Missing
            }
        });
        let needed = match known {
            Image::Missing => false,
            Image::Kept => true,
            Image::Names(names) => names.contains(name),
        };
        if !needed {
            stale.push(name.clone());
        }
    }
    stale
}

fn debug_map_of(path: &Path) -> Image {
    match File::open(path)
        .ok()
        .and_then(|mut file| debug_map(&mut file))
    {
        Some(names) => Image::Names(names),
        None => Image::Kept,
    }
}

fn debug_map(file: &mut (impl Read + Seek)) -> Option<HashSet<String>> {
    let header = read_at(file, 0, 32)?;
    if u32_at(&header, 0) != MH_MAGIC_64 {
        return None;
    }
    let count = u32_at(&header, 16);
    let commands = read_at(file, 32, u32_at(&header, 20) as usize)?;
    let mut at = 0;
    let mut table = None;
    for _ in 0..count {
        let command = commands.get(at..at + 8)?;
        let size = u32_at(command, 4) as usize;
        if u32_at(command, 0) == LC_SYMTAB {
            let symtab = commands.get(at..at + 24)?;
            table = Some((
                u64::from(u32_at(symtab, 8)),
                u64::from(u32_at(symtab, 12)),
                u64::from(u32_at(symtab, 16)),
            ));
            break;
        }
        if !is_mach_o_command_size(size) {
            return None;
        }
        at += size;
    }
    let (symbols, count, strings) = table?;
    let entries = read_at(
        file,
        symbols,
        usize::try_from(count).ok()?.checked_mul(NLIST_64)?,
    )?;
    let mut names = HashSet::new();
    for entry in entries.as_chunks::<NLIST_64>().0 {
        if entry[4] != N_OSO {
            continue;
        }
        let text = read_at_most(
            file,
            strings + u64::from(u32_at(entry, 0)),
            LONGEST_OBJECT_PATH,
        )?;
        let path = &text[..text.iter().position(|&byte| byte == 0)?];
        let path = String::from_utf8_lossy(path);
        let name = path.rsplit('/').next().unwrap_or(&path);
        if !name.contains('(') {
            names.insert(name.to_string());
        }
    }
    Some(names)
}

fn is_mach_o_command_size(size: usize) -> bool {
    size >= 8 && size.is_multiple_of(8)
}

fn u32_at(bytes: &[u8], at: usize) -> u32 {
    u32::from_le_bytes([bytes[at], bytes[at + 1], bytes[at + 2], bytes[at + 3]])
}

fn read_at(file: &mut (impl Read + Seek), at: u64, len: usize) -> Option<Vec<u8>> {
    let end = file.seek(SeekFrom::End(0)).ok()?;
    if at.checked_add(len as u64)? > end {
        return None;
    }
    let mut bytes = vec![0; len];
    file.seek(SeekFrom::Start(at)).ok()?;
    file.read_exact(&mut bytes).ok()?;
    Some(bytes)
}

fn read_at_most(file: &mut (impl Read + Seek), at: u64, len: usize) -> Option<Vec<u8>> {
    file.seek(SeekFrom::Start(at)).ok()?;
    let mut bytes = Vec::with_capacity(len);
    file.take(len as u64).read_to_end(&mut bytes).ok()?;
    Some(bytes)
}
