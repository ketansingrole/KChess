use std::path::Path;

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
