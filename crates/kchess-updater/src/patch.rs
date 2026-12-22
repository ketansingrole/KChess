use kchess_contracts::CoreError;
use kchess_contracts::said;
use std::io::Write as _;
use std::path::{Path, PathBuf};

use kchess_delta::{APPIMAGE, Delta, Entry};

use super::Package;
use crate::log::{IoResultExt as _, ResultExt as _};

pub(crate) fn asset_name(package: &str, current: &str) -> Option<String> {
    kchess_delta::name(package, current)
}

pub(crate) struct Patch<'a> {
    pub delta: &'a Path,
    pub package: Package,
    pub install: &'a Path,
    pub root: &'a Path,
    pub current: &'a str,
    pub version: &'a str,
    pub deb: &'a str,
}

pub(crate) fn rebuild(patch: &Patch, work: &Path) -> Result<PathBuf, CoreError> {
    let Patch {
        delta,
        package,
        install,
        root,
        current,
        version,
        deb,
    } = *patch;
    let text =
        |cause: kchess_delta::Error| CoreError::caused_by(said::UPDATE_PATCH_UNUSABLE, cause);
    let mut delta = Delta::open(delta).map_err(text)?;
    if delta.header.from != current || delta.header.to != version {
        return Err(
            CoreError::new(said::UPDATE_PATCH_UNUSABLE).with_detail(format!(
                "it is from {} to {}, not {current} to {version}",
                delta.header.from, delta.header.to
            )),
        );
    }
    let out = work.join("patched");
    std::fs::remove_dir_all(&out).ok_if_missing().warn_on_err();
    match package {
        Package::MacZip => {
            let bundle = out.join(kchess_delta::installed::MAC_BUNDLE);
            delta
                .rebuild(|path| install.join(path), &bundle)
                .map_err(text)?;
            Ok(bundle)
        }
        Package::AppImage => {
            delta
                .rebuild(|_| install.to_path_buf(), &out)
                .map_err(text)?;
            Ok(out.join(APPIMAGE))
        }
        Package::WindowsInstaller => {
            kchess_delta::stage_windows(&mut delta, install, &out).map_err(text)
        }
        Package::Deb => {
            let files = out.join("root");
            delta
                .rebuild(|path| root.join(path), &files)
                .map_err(text)?;
            let control = delta
                .header
                .extras
                .iter()
                .find(|extra| extra.name.starts_with("control.tar"))
                .map(|extra| extra.name.clone())
                .ok_or_else(|| {
                    CoreError::new(said::UPDATE_PATCH_UNUSABLE)
                        .with_detail("it has no package control")
                })?;
            let control_data = delta.extra(&control).map_err(text)?;
            let package = out.join(deb);
            write_deb(
                &delta.header.entries,
                &files,
                &control,
                &control_data,
                &package,
            )?;
            Ok(package)
        }
    }
}

fn write_deb(
    entries: &[Entry],
    files: &Path,
    control: &str,
    control_data: &[u8],
    out: &Path,
) -> Result<(), CoreError> {
    let fail = |cause: std::io::Error| CoreError::caused_by(said::UPDATE_PATCH_UNUSABLE, cause);
    let data_path = out.with_extension("data.tar");
    let mut tar = tar::Builder::new(std::io::BufWriter::new(
        std::fs::File::create(&data_path).map_err(fail)?,
    ));
    let header = |path: &str, size: u64, mode: u32, kind: tar::EntryType| {
        let mut header = tar::Header::new_gnu();
        header.set_path(path)?;
        header.set_size(size);
        header.set_mode(mode);
        header.set_uid(0);
        header.set_gid(0);
        header.set_mtime(0);
        header.set_entry_type(kind);
        header.set_cksum();
        Ok::<_, std::io::Error>(header)
    };
    let mut folders = std::collections::BTreeSet::new();
    for entry in entries {
        let mut parent = Path::new(entry.path()).parent();
        while let Some(folder) = parent.filter(|folder| !folder.as_os_str().is_empty()) {
            folders.insert(folder.to_string_lossy().replace('\\', "/"));
            parent = folder.parent();
        }
        if let Entry::Dir { path } = entry {
            folders.insert(path.clone());
        }
    }
    for folder in &folders {
        let header =
            header(&format!("./{folder}/"), 0, 0o755, tar::EntryType::Directory).map_err(fail)?;
        tar.append(&header, std::io::empty()).map_err(fail)?;
    }
    for entry in entries {
        match entry {
            Entry::File {
                path,
                executable,
                size,
                ..
            } => {
                let mode = if *executable { 0o755 } else { 0o644 };
                let header = header(&format!("./{path}"), *size, mode, tar::EntryType::Regular)
                    .map_err(fail)?;
                let file = std::fs::File::open(files.join(path)).map_err(fail)?;
                tar.append(&header, file).map_err(fail)?;
            }
            Entry::Link { path, target } => {
                let mut header = header(&format!("./{path}"), 0, 0o777, tar::EntryType::Symlink)
                    .map_err(fail)?;
                header.set_link_name(target).map_err(fail)?;
                header.set_cksum();
                tar.append(&header, std::io::empty()).map_err(fail)?;
            }
            Entry::Dir { .. } => {}
        }
    }
    tar.into_inner()
        .and_then(|mut file| file.flush())
        .map_err(fail)?;
    let data_size = std::fs::metadata(&data_path).map_err(fail)?.len();
    let mut deb = std::io::BufWriter::new(std::fs::File::create(out).map_err(fail)?);
    deb.write_all(b"!<arch>\n").map_err(fail)?;
    let mut member = |name: &str, size: u64, data: &mut dyn std::io::Read| {
        writeln!(
            deb,
            "{name:<16}{:<12}{:<6}{:<6}{:<8}{size:<10}`",
            0, 0, 0, "100644"
        )?;
        std::io::copy(data, &mut deb)?;
        if size % 2 == 1 {
            deb.write_all(b"\n")?;
        }
        Ok::<_, std::io::Error>(())
    };
    member("debian-binary", 4, &mut b"2.0\n".as_slice()).map_err(fail)?;
    member(control, control_data.len() as u64, &mut &*control_data).map_err(fail)?;
    let mut data = std::fs::File::open(&data_path).map_err(fail)?;
    member("data.tar", data_size, &mut data).map_err(fail)?;
    deb.flush().map_err(fail)?;
    drop(data);
    std::fs::remove_file(&data_path)
        .ok_if_missing()
        .warn_on_err();
    Ok(())
}
