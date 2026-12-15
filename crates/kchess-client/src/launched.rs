use std::path::{Path, PathBuf};
use std::sync::{Condvar, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

struct Launched {
    profile: PathBuf,
    pid: u32,
    reported: bool,
}

static LAUNCHED: Mutex<Vec<Launched>> = Mutex::new(Vec::new());
static CHANGED: Condvar = Condvar::new();

fn launched() -> MutexGuard<'static, Vec<Launched>> {
    LAUNCHED.lock().unwrap_or_else(PoisonError::into_inner)
}

pub(crate) fn started(profile: &Path, pid: u32) {
    launched().push(Launched {
        profile: profile.to_path_buf(),
        pid,
        reported: false,
    });
}

pub(crate) fn reported(pid: u32) {
    for core in launched().iter_mut().filter(|core| core.pid == pid) {
        core.reported = true;
    }
    CHANGED.notify_all();
}

pub(crate) fn ended(pid: u32) {
    launched().retain(|core| core.pid != pid);
    CHANGED.notify_all();
}

pub fn running(profile: &Path) -> Vec<u32> {
    launched()
        .iter()
        .filter(|core| core.profile == profile)
        .map(|core| core.pid)
        .collect()
}

pub fn stop(profile: &Path, starting_within: Duration, ending_within: Duration) -> Vec<u32> {
    let starting = Instant::now() + starting_within;
    let mut cores = launched();
    while cores
        .iter()
        .any(|core| core.profile == profile && !core.reported)
    {
        let Some(left) = starting.checked_duration_since(Instant::now()) else {
            break;
        };
        cores = CHANGED
            .wait_timeout(cores, left)
            .unwrap_or_else(PoisonError::into_inner)
            .0;
    }
    for core in cores.iter().filter(|core| core.profile == profile) {
        kill(core.pid);
    }
    let ending = Instant::now() + ending_within;
    while cores.iter().any(|core| core.profile == profile) {
        let Some(left) = ending.checked_duration_since(Instant::now()) else {
            break;
        };
        cores = CHANGED
            .wait_timeout(cores, left)
            .unwrap_or_else(PoisonError::into_inner)
            .0;
    }
    drop(cores);
    running(profile)
}

#[cfg(unix)]
fn kill(pid: u32) {
    if let Some(pid) = i32::try_from(pid)
        .ok()
        .and_then(rustix::process::Pid::from_raw)
    {
        let _ = rustix::process::kill_process(pid, rustix::process::Signal::KILL);
    }
}

#[cfg(windows)]
#[allow(unsafe_code)]
fn kill(pid: u32) {
    use windows_sys::Win32::Foundation::CloseHandle;
    use windows_sys::Win32::System::Threading::{OpenProcess, PROCESS_TERMINATE, TerminateProcess};
    // SAFETY: a process handle opened here, used and closed before returning.
    unsafe {
        let process = OpenProcess(PROCESS_TERMINATE, 0, pid);
        if !process.is_null() {
            TerminateProcess(process, 1);
            CloseHandle(process);
        }
    }
}
