use std::io::Read;
use std::path::PathBuf;
use std::time::SystemTime;

use crate::util::{Result, download, pinned, root, run, say};

use crate::pinned::{self, VOSK_LINUX_X64, VOSK_MACOS, VOSK_WINDOWS_X64};

struct Pin {
    archive: pinned::Pin,
    files: &'static [(&'static str, &'static str)],
}

fn pin() -> Result<Pin> {
    use kchess_voice::LIBRARY;
    Ok(match (std::env::consts::OS, std::env::consts::ARCH) {
        ("macos", _) => Pin {
            archive: VOSK_MACOS,
            files: &[("vosk-osx-0.3.42/libvosk.dylib", LIBRARY)],
        },
        ("linux", "x86_64") => Pin {
            archive: VOSK_LINUX_X64,
            files: &[("vosk-linux-x86_64-0.3.45/libvosk.so", LIBRARY)],
        },
        ("windows", "x86_64") => Pin {
            archive: VOSK_WINDOWS_X64,
            files: &[
                ("vosk-win64-0.3.45/libvosk.dll", LIBRARY),
                ("vosk-win64-0.3.45/libstdc++-6.dll", "libstdc++-6.dll"),
                ("vosk-win64-0.3.45/libgcc_s_seh-1.dll", "libgcc_s_seh-1.dll"),
                (
                    "vosk-win64-0.3.45/libwinpthread-1.dll",
                    "libwinpthread-1.dll",
                ),
            ],
        },
        (os, arch) => return Err(format!("No voice runtime for {os}-{arch}.")),
    })
}

pub fn staged() -> PathBuf {
    root()
        .join("target")
        .join(kchess_delta::installed::BUILT_VOICE)
}

pub fn stage_if_outdated(profile: &str) -> Result<()> {
    use crate::util::modified;
    let executable = kchess_delta::installed::program(kchess_delta::installed::VOICE_HELPER);
    let built = modified(&root().join("target").join(profile).join(&executable));
    if outdated(modified(&staged().join(&executable)), built) {
        stage(profile)?;
    }
    Ok(())
}

fn outdated(staged: Option<SystemTime>, built: Option<SystemTime>) -> bool {
    staged.is_none_or(|current| Some(current) < built)
}

pub fn stage(profile: &str) -> Result<PathBuf> {
    let pin = pin()?;
    let target = staged();
    let cache = root().join("target/vosk").join(pin.archive.file);
    let url = pin.archive.url();
    pinned(
        &format!("libvosk ({url})"),
        &url,
        pin.archive.sha256,
        &cache,
        download,
    )?;
    let mut archive =
        zip::ZipArchive::new(std::fs::File::open(&cache).map_err(|cause| cause.to_string())?)
            .map_err(|cause| cause.to_string())?;
    let _ = std::fs::remove_dir_all(&target);
    std::fs::create_dir_all(&target).map_err(|cause| cause.to_string())?;
    let executable = kchess_delta::installed::program(kchess_delta::installed::VOICE_HELPER);
    let helper = root().join("target").join(profile).join(&executable);
    if !helper.exists() {
        return Err(format!(
            "Cargo did not produce {}: build kchess-voice first.",
            helper.display()
        ));
    }
    std::fs::copy(&helper, target.join(&executable)).map_err(|cause| cause.to_string())?;
    for (member, staged_name) in pin.files {
        let mut bytes = Vec::new();
        archive
            .by_name(member)
            .map_err(|_| format!("The archive lacks {member}."))?
            .read_to_end(&mut bytes)
            .map_err(|cause| cause.to_string())?;
        let path = target.join(staged_name);
        std::fs::write(&path, bytes).map_err(|cause| cause.to_string())?;
        if cfg!(target_os = "macos") {
            let path = path.to_string_lossy().to_string();
            run("lipo", &[&path, "-thin", "arm64", "-output", &path])?;
        }
    }
    for entry in std::fs::read_dir(root().join("crates/kchess-voice/licenses"))
        .map_err(|cause| cause.to_string())?
        .flatten()
    {
        std::fs::copy(entry.path(), target.join(entry.file_name()))
            .map_err(|cause| cause.to_string())?;
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        for name in
            std::iter::once(executable.as_str()).chain(pin.files.iter().map(|(_, name)| *name))
        {
            std::fs::set_permissions(target.join(name), std::fs::Permissions::from_mode(0o755))
                .map_err(|cause| cause.to_string())?;
        }
    }
    say(&format!(
        "Staged the voice runtime in target/voice-runtime ({profile})."
    ));
    Ok(target)
}
