use std::io::Write as _;
use std::path::Path;

pub fn replace_file(
    path: &Path,
    write: impl FnOnce(&mut dyn std::io::Write) -> std::io::Result<()>,
) -> std::io::Result<()> {
    let folder = path
        .parent()
        .filter(|folder| !folder.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    let mut staged = tempfile::Builder::new()
        .prefix(".kchess-")
        .tempfile_in(folder)?;
    {
        let mut out = std::io::BufWriter::new(staged.as_file_mut());
        write(&mut out)?;
        out.flush()?;
    }
    staged.as_file().sync_all()?;
    staged.persist(path).map_err(|failed| failed.error)?;
    Ok(())
}

pub fn free_bytes(path: &Path) -> Option<u64> {
    let existing = path.ancestors().find(|at| at.exists())?;
    os::free_bytes(existing)
}

#[cfg(unix)]
mod os {
    use std::path::Path;

    pub(crate) fn free_bytes(path: &Path) -> Option<u64> {
        let stats = rustix::fs::statvfs(path).ok()?;
        stats.f_bavail.checked_mul(stats.f_frsize)
    }
}

#[cfg(windows)]
#[allow(unsafe_code)]
mod os {
    use std::os::windows::ffi::OsStrExt as _;
    use std::path::Path;
    use windows_sys::Win32::Storage::FileSystem::GetDiskFreeSpaceExW;

    pub(crate) fn free_bytes(path: &Path) -> Option<u64> {
        let wide: Vec<u16> = path.as_os_str().encode_wide().chain([0]).collect();
        let mut available = 0u64;
        // SAFETY: `wide` is a NUL-terminated UTF-16 path that outlives the call, `available` is
        // a writable u64, and the two totals the call may skip are null.
        let read = unsafe {
            GetDiskFreeSpaceExW(
                wide.as_ptr(),
                &mut available,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
            )
        };
        (read != 0).then_some(available)
    }
}

#[cfg(not(any(unix, windows)))]
mod os {
    pub(crate) fn free_bytes(_: &std::path::Path) -> Option<u64> {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::replace_file;

    fn names(folder: &std::path::Path) -> Vec<String> {
        let mut names: Vec<String> = std::fs::read_dir(folder)
            .unwrap()
            .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        names.sort();
        names
    }

    #[test]
    fn a_write_that_fails_partway_keeps_the_file_it_was_replacing() {
        let folder = tempfile::tempdir().unwrap();
        let backup = folder.path().join("settings.json");
        std::fs::write(&backup, "the old backup").unwrap();
        let failed = replace_file(&backup, |out| {
            out.write_all(b"the new")?;
            Err(std::io::Error::new(
                std::io::ErrorKind::StorageFull,
                "the disk is full",
            ))
        })
        .unwrap_err();
        assert_eq!(failed.kind(), std::io::ErrorKind::StorageFull);
        assert_eq!(std::fs::read_to_string(&backup).unwrap(), "the old backup");
        assert_eq!(names(folder.path()), ["settings.json"]);
    }

    #[test]
    fn a_write_that_finishes_replaces_the_file() {
        let folder = tempfile::tempdir().unwrap();
        let backup = folder.path().join("settings.json");
        std::fs::write(&backup, "the old backup").unwrap();
        replace_file(&backup, |out| out.write_all(b"the new backup")).unwrap();
        assert_eq!(std::fs::read_to_string(&backup).unwrap(), "the new backup");
        assert_eq!(names(folder.path()), ["settings.json"]);
    }
}
