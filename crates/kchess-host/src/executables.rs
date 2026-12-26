use std::path::Path;
use std::sync::{PoisonError, RwLock};

static OPEN_FOR_WRITING: RwLock<()> = RwLock::new(());

pub fn copy_executable(from: &Path, to: &Path) -> std::io::Result<u64> {
    let _writing = OPEN_FOR_WRITING
        .write()
        .unwrap_or_else(PoisonError::into_inner);
    std::fs::copy(from, to)
}

pub fn spawn_child<T>(spawn: impl FnOnce() -> T) -> T {
    let _no_executable_open_for_writing = OPEN_FOR_WRITING
        .read()
        .unwrap_or_else(PoisonError::into_inner);
    spawn()
}

#[cfg(all(test, target_os = "linux"))]
mod tests {
    use super::*;

    #[test]
    #[allow(
        clippy::disallowed_methods,
        reason = "the test waits for the programs it runs, each on its own thread"
    )]
    fn an_executable_copied_while_others_start_runs_at_once() {
        let folder = tempfile::tempdir().expect("a folder");
        std::thread::scope(|scope| {
            for thread in 0..8 {
                let folder = folder.path();
                scope.spawn(move || {
                    for copy in 0..40 {
                        let path = folder.join(format!("true-{thread}-{copy}"));
                        copy_executable(Path::new("/bin/true"), &path).expect("copied");
                        let mut child = spawn_child(|| std::process::Command::new(&path).spawn())
                            .unwrap_or_else(|cause| panic!("{path:?} did not start: {cause}"));
                        assert!(child.wait().expect("ended").success());
                    }
                });
            }
        });
    }
}
