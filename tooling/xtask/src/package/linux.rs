#![cfg_attr(target_os = "macos", allow(dead_code))]

use std::path::{Path, PathBuf};
use std::process::Command;

use kchess_delta::{Asset, installed};

use super::{Built, Identity, elf};
use crate::deb::{ar, gzip, tarball, xz};
use crate::pinned::{APPIMAGE_RUNTIME, APPIMAGETOOL};
use crate::util::{Result, download, output, pinned, root, run_with, say};

const SYSTEM_LIBRARIES: &[&str] = &[
    "ld-linux-x86-64.so.2",
    "libc.so.6",
    "libm.so.6",
    "libdl.so.2",
    "libpthread.so.0",
    "librt.so.1",
    "libgcc_s.so.1",
    "libstdc++.so.6",
    "libasound.so.2",
    "libxcb.so.1",
];

const BUNDLED_LIBRARIES: &str = "lib";
const OLDEST_GLIBC: (u32, u32) = (2, 34);

const DEPENDS: &str = "libxkbcommon0, libxkbcommon-x11-0, libwayland-client0, \
libvulkan1, libfontconfig1, libfreetype6, libx11-6, libx11-xcb1, libxcb1, libasound2t64 | libasound2, \
libdbus-1-3";

pub fn desktop_entry(identity: &Identity, exec: &str) -> String {
    format!(
        "[Desktop Entry]\nName={}\nExec={exec} %U\nTerminal=false\nType=Application\nIcon={}\nStartupWMClass={}\nComment={}\nCategories=Game;BoardGame;\n",
        identity.name,
        identity.linux_exe,
        identity.linux_exe,
        super::SYNOPSIS
    )
}

fn stage_folder(identity: &Identity, built: &Built, folder: &Path) -> Result {
    super::stage_folder(built, folder, identity.linux_exe)
}

fn reach_older_systems(folder: &Path) -> Result {
    for (path, needs) in programs(folder)? {
        if path
            .file_name()
            .is_some_and(|name| name == installed::STOCKFISH)
        {
            continue;
        }
        let failed = |cause: String| format!("{}: {cause}", path.display());
        let mut program = std::fs::read(&path).map_err(|cause| failed(cause.to_string()))?;
        elf::use_first_versions(&mut program).map_err(failed)?;
        let needed = elf::needs(&program).map_err(failed)?.glibc;
        if needed != needs.glibc {
            std::fs::write(&path, &program).map_err(|cause| failed(cause.to_string()))?;
        }
        if needed > Some(OLDEST_GLIBC) {
            let (major, minor) = needed.unwrap_or(OLDEST_GLIBC);
            return Err(failed(format!(
                "it needs glibc {major}.{minor}, which RHEL 9 does not have: package on Ubuntu 22.04, or find what asks for it (docs/adr/0956-linux-packages-start-on-glibc-2-34.md)."
            )));
        }
    }
    Ok(())
}

fn appimage(identity: &Identity, built: &Built, stage: &Path, out: &Path) -> Result<PathBuf> {
    let tools = AppImageTools {
        cache: root().join("target/package"),
        appimagetool: (APPIMAGETOOL.url(), APPIMAGETOOL.sha256),
        runtime: (APPIMAGE_RUNTIME.url(), APPIMAGE_RUNTIME.sha256),
        fetch: download,
    };
    appimage_with(identity, built, stage, out, &tools)
}

struct AppImageTools<F> {
    cache: PathBuf,
    appimagetool: (String, &'static str),
    runtime: (String, &'static str),
    fetch: F,
}

fn appimage_with(
    identity: &Identity,
    built: &Built,
    stage: &Path,
    out: &Path,
    tools: &AppImageTools<impl Fn(&str, &Path) -> Result>,
) -> Result<PathBuf> {
    let tool = tools.cache.join("appimagetool-x86_64.AppImage");
    let (url, sha256) = &tools.appimagetool;
    pinned(APPIMAGETOOL.name, url, sha256, &tool, &tools.fetch)?;
    super::executable(&tool)?;
    let runtime = tools.cache.join("appimage-runtime-x86_64");
    let (url, sha256) = &tools.runtime;
    pinned(APPIMAGE_RUNTIME.name, url, sha256, &runtime, &tools.fetch)?;
    let dir = stage.join("AppDir");
    stage_folder(identity, built, &dir)?;
    reach_older_systems(&dir)?;
    bundle_libraries(&dir)?;
    let icon = format!("{}.png", identity.linux_exe);
    std::fs::copy(root().join("apps/gpui/build/icon.png"), dir.join(&icon))
        .map_err(|cause| cause.to_string())?;
    std::os::unix::fs::symlink(&icon, dir.join(".DirIcon")).map_err(|cause| cause.to_string())?;
    std::fs::write(
        dir.join(format!("{}.desktop", identity.linux_exe)),
        desktop_entry(identity, identity.linux_exe),
    )
    .map_err(|cause| cause.to_string())?;
    let app_run = dir.join("AppRun");
    std::fs::write(
        &app_run,
        format!(
            "#!/bin/sh\nHERE=\"$(dirname \"$(readlink -f \"$0\")\")\"\nexec \"$HERE/{}\" \"$@\"\n",
            identity.linux_exe
        ),
    )
    .map_err(|cause| cause.to_string())?;
    super::executable(&app_run)?;
    let image = out.join(identity.asset(Asset::AppImage));
    say("Making the AppImage…");
    run_with(&mut appimagetool(&tool, &runtime, &dir, &image))?;
    Ok(image)
}

fn appimagetool(tool: &Path, runtime: &Path, dir: &Path, image: &Path) -> Command {
    let mut command = Command::new(tool);
    command
        .arg("--no-appstream")
        .arg("--runtime-file")
        .arg(runtime)
        .arg(dir)
        .arg(image)
        .env("ARCH", "x86_64")
        .env("APPIMAGE_EXTRACT_AND_RUN", "1");
    command
}

fn programs(dir: &Path) -> Result<Vec<(PathBuf, elf::Needs)>> {
    let mut programs = Vec::new();
    for path in walk(dir) {
        let bytes = std::fs::read(&path).map_err(|cause| cause.to_string())?;
        if bytes.starts_with(b"\x7fELF") {
            let needs =
                elf::needs(&bytes).map_err(|cause| format!("{}: {cause}", path.display()))?;
            programs.push((path, needs));
        }
    }
    Ok(programs)
}

fn glibc_needed(dir: &Path) -> Result<(u32, u32)> {
    programs(dir)?
        .into_iter()
        .filter_map(|(_, needs)| needs.glibc)
        .max()
        .ok_or_else(|| format!("No program in {} names a glibc version.", dir.display()))
}

fn bundle_libraries(dir: &Path) -> Result {
    let programs = programs(dir)?;
    let system = output("ldconfig", &["-p"])?;
    let wanted = libraries_to_bundle(
        programs
            .iter()
            .flat_map(|(_, needs)| needs.libraries.iter().cloned()),
        |path| {
            let bytes = std::fs::read(path).map_err(|cause| cause.to_string())?;
            elf::needs(&bytes).map(|needs| needs.libraries)
        },
        |name| locate(&system, name),
    )?;
    let lib = dir.join(BUNDLED_LIBRARIES);
    std::fs::create_dir_all(&lib).map_err(|cause| cause.to_string())?;
    for (name, from) in &wanted {
        std::fs::copy(from, lib.join(name))
            .map_err(|cause| format!("Cannot copy {}: {cause}", from.display()))?;
    }
    for (program, _) in &programs {
        let resolved = output("ldd", &[&program.to_string_lossy()])?;
        resolved_inside(&resolved, dir, &wanted)
            .map_err(|cause| format!("{}: {cause}", program.display()))?;
    }
    Ok(())
}

fn libraries_to_bundle(
    needed: impl IntoIterator<Item = String>,
    needs_of: impl Fn(&Path) -> Result<Vec<String>>,
    locate: impl Fn(&str) -> Option<PathBuf>,
) -> Result<Vec<(String, PathBuf)>> {
    let mut queue: Vec<String> = needed.into_iter().collect();
    let mut bundled: Vec<(String, PathBuf)> = Vec::new();
    while let Some(name) = queue.pop() {
        if SYSTEM_LIBRARIES.contains(&name.as_str())
            || bundled.iter().any(|(have, _)| *have == name)
        {
            continue;
        }
        let path = locate(&name).ok_or_else(|| {
            format!("The AppImage needs {name}, which this system does not have: install its development package.")
        })?;
        queue.extend(needs_of(&path)?);
        bundled.push((name, path));
    }
    bundled.sort();
    Ok(bundled)
}

fn locate(ldconfig: &str, name: &str) -> Option<PathBuf> {
    ldconfig.lines().find_map(|line| {
        let (library, path) = line.trim().split_once(" => ")?;
        let (library, kind) = library.split_once(' ')?;
        (library == name && kind.contains("x86-64")).then(|| PathBuf::from(path.trim()))
    })
}

fn resolved_inside(ldd: &str, dir: &Path, bundled: &[(String, PathBuf)]) -> Result {
    for line in ldd.lines() {
        let Some((name, path)) = line.trim().split_once(" => ") else {
            continue;
        };
        let path = path.split(" (").next().unwrap_or_default();
        if path == "not found" {
            return Err(format!("{name} is not found."));
        }
        if bundled.iter().any(|(have, _)| have == name) && !Path::new(path).starts_with(dir) {
            return Err(format!(
                "{name} loads from {path}, not from the AppImage's {BUNDLED_LIBRARIES}/: the program needs the RPATH apps/gpui/build.rs gives KChess."
            ));
        }
    }
    Ok(())
}

pub fn control(identity: &Identity, installed_kb: u64, glibc: (u32, u32)) -> String {
    let (major, minor) = glibc;
    format!(
        "Package: {}\nVersion: {}\nArchitecture: amd64\nMaintainer: {}\nInstalled-Size: {installed_kb}\nDepends: libc6 (>= {major}.{minor}), {DEPENDS}\nSection: games\nPriority: optional\nHomepage: {}\nDescription: {}\n {}\nReplaces: kchess-electron\nConflicts: kchess-electron\n",
        identity.package,
        identity.version,
        super::AUTHOR,
        kchess_delta::WEBSITE,
        super::SYNOPSIS,
        super::DESCRIPTION
    )
}

fn deb(identity: &Identity, built: &Built, stage: &Path, out: &Path) -> Result<PathBuf> {
    let folder = stage.join("deb").join(identity.name);
    stage_folder(identity, built, &folder)?;
    reach_older_systems(&folder)?;
    let opt = format!("opt/{}", identity.name);
    let mut entries = Vec::new();
    let mut dirs = vec!["opt".to_string(), opt.clone(), format!("{opt}/voice")];
    let mut size = 0u64;
    for path in walk(&folder) {
        let relative = path
            .strip_prefix(&folder)
            .map_err(|cause| cause.to_string())?;
        let data = std::fs::read(&path).map_err(|cause| cause.to_string())?;
        size += data.len() as u64;
        let name = relative.to_string_lossy().replace('\\', "/");
        let mode = if name.ends_with(".txt") { 0o644 } else { 0o755 };
        entries.push((format!("{opt}/{name}"), data, mode));
    }
    let exec = format!("/opt/{}/{}", identity.name, identity.linux_exe);
    for dir in [
        "usr",
        "usr/share",
        "usr/share/applications",
        "usr/share/icons",
        "usr/share/icons/hicolor",
        "usr/share/icons/hicolor/512x512",
        "usr/share/icons/hicolor/512x512/apps",
    ] {
        dirs.push(dir.to_string());
    }
    entries.push((
        format!("usr/share/applications/{}.desktop", identity.linux_exe),
        desktop_entry(identity, &format!("\"{exec}\"")).into_bytes(),
        0o644,
    ));
    entries.push((
        format!(
            "usr/share/icons/hicolor/512x512/apps/{}.png",
            identity.linux_exe
        ),
        std::fs::read(root().join("apps/gpui/build/icon.png"))
            .map_err(|cause| cause.to_string())?,
        0o644,
    ));
    let cli = format!("/opt/{}/{}", identity.name, kchess_delta::installed::CLI);
    let cli_link = kchess_delta::installed::CLI;
    let postinst = format!(
        "#!/bin/sh\nset -e\nif type update-alternatives >/dev/null 2>&1; then\n  update-alternatives --install '/usr/bin/{exe}' '{exe}' '{exec}' 100 || ln -sf '{exec}' '/usr/bin/{exe}'\n  update-alternatives --install '/usr/bin/{cli_link}' '{cli_link}' '{cli}' 100 || ln -sf '{cli}' '/usr/bin/{cli_link}'\nelse\n  ln -sf '{exec}' '/usr/bin/{exe}'\n  ln -sf '{cli}' '/usr/bin/{cli_link}'\nfi\nif type update-desktop-database >/dev/null 2>&1; then update-desktop-database -q /usr/share/applications || true; fi\n",
        exe = identity.linux_exe
    );
    let postrm = format!(
        "#!/bin/sh\nset -e\nif [ \"$1\" = remove ] || [ \"$1\" = purge ]; then\n  if type update-alternatives >/dev/null 2>&1; then\n    update-alternatives --remove '{exe}' '{exec}' || true\n    update-alternatives --remove '{cli_link}' '{cli}' || true\n  fi\n  rm -f '/usr/bin/{exe}' '/usr/bin/{cli_link}'\nfi\n",
        exe = identity.linux_exe
    );
    let data = xz(&tarball(&entries, &dirs)?)?;
    let control = gzip(&tarball(
        &[
            (
                "control".into(),
                control(identity, size / 1024, glibc_needed(&folder)?).into_bytes(),
                0o644,
            ),
            ("postinst".into(), postinst.into_bytes(), 0o755),
            ("postrm".into(), postrm.into_bytes(), 0o755),
        ],
        &[],
    )?)?;
    let package = out.join(identity.asset(Asset::Deb));
    say("Making the .deb…");
    std::fs::write(
        &package,
        ar(&[
            ("debian-binary", b"2.0\n"),
            ("control.tar.gz", &control),
            ("data.tar.xz", &data),
        ]),
    )
    .map_err(|cause| cause.to_string())?;
    Ok(package)
}

fn walk(dir: &Path) -> Vec<PathBuf> {
    let mut files = Vec::new();
    for entry in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let path = entry.path();
        if path.is_dir() {
            files.extend(walk(&path))
        } else {
            files.push(path)
        }
    }
    files.sort();
    files
}

pub fn package(
    identity: &Identity,
    built: &Built,
    stage: &Path,
    out: &Path,
) -> Result<Vec<PathBuf>> {
    if std::env::consts::ARCH != "x86_64" {
        return Err("Linux packages are x64 only.".into());
    }
    let image = appimage(identity, built, stage, out)?;
    let deb = deb(identity, built, stage, out)?;
    Ok(vec![image, deb])
}

pub fn snapcraft_yaml(version: &str) -> String {
    format!(
        r#"name: kchess
title: KChess
version: '{version}'
summary: Play, study and improve at chess with Stockfish and Lichess
description: |
  {}
base: core24
grade: stable
confinement: strict
license: GPL-3.0-or-later
website: {website}
source-code: {source}
issues: {issues}
contact: {issues}
platforms:
  amd64:

apps:
  kchess:
    command: app/kchess
    extensions: [gnome]
    desktop: app/kchess.desktop
    # Open KChess when you log in: snapd starts the entry the app writes in the snap's own
    # `$XDG_CONFIG_HOME/autostart` (`apps/gpui/src/background.rs`).
    autostart: kchess.desktop
    plugs:
      - desktop
      - desktop-legacy
      # The system tray icon: StatusNotifierItem on the session bus.
      - unity7
      - home
      - x11
      - wayland
      - network
      - network-bind
      - opengl
      - audio-playback
      - audio-record
      - password-manager-service

parts:
  kchess:
    plugin: dump
    source: app
    organize:
      '*': app/
    stage-packages:
      - libvulkan1
      - mesa-vulkan-drivers
      - libxkbcommon-x11-0
      - libx11-xcb1
      - libasound2t64
"#,
        super::DESCRIPTION,
        website = kchess_delta::WEBSITE,
        source = kchess_delta::SOURCE,
        issues = kchess_delta::ISSUES,
    )
}

fn snapcraft_pack(destructive: Option<&str>) -> Command {
    let destructive = destructive == Some("1");
    let mut command = if destructive {
        let mut sudo = Command::new("sudo");
        sudo.arg("snapcraft");
        sudo
    } else {
        Command::new("snapcraft")
    };
    command.args(["pack", "--output", "kchess.snap"]);
    if destructive {
        command.arg("--destructive-mode");
    }
    command
}

fn snap(identity: &Identity, built: &Built, stage: &Path, out: &Path) -> Result<PathBuf> {
    let project = stage.join("snap");
    let app = project.join("app");
    stage_folder(identity, built, &app)?;
    std::fs::copy(
        root().join("apps/gpui/build/icon.png"),
        app.join("kchess.png"),
    )
    .map_err(|cause| cause.to_string())?;
    let entry =
        desktop_entry(identity, "kchess").replace("Icon=kchess", "Icon=${SNAP}/app/kchess.png");
    std::fs::write(app.join("kchess.desktop"), entry).map_err(|cause| cause.to_string())?;
    std::fs::create_dir_all(project.join("snap")).map_err(|cause| cause.to_string())?;
    std::fs::write(
        project.join("snap/snapcraft.yaml"),
        snapcraft_yaml(&identity.version),
    )
    .map_err(|cause| cause.to_string())?;
    let package = out.join(identity.asset(Asset::Snap));
    say("Making the Snap…");
    let packed = project.join("kchess.snap");
    let mut snapcraft = snapcraft_pack(std::env::var("KCHESS_SNAP_DESTRUCTIVE").ok().as_deref());
    let status = snapcraft
        .current_dir(&project)
        .status()
        .map_err(|cause| format!("Could not run snapcraft: {cause}"))?;
    if !status.success() {
        return Err(format!("snapcraft failed ({status})."));
    }
    std::fs::rename(&packed, &package)
        .or_else(|_| std::fs::copy(&packed, &package).map(|_| ()))
        .map_err(|cause| format!("Cannot move the Snap to {}: {cause}", package.display()))?;
    Ok(package)
}

pub fn package_snap(
    identity: &Identity,
    built: &Built,
    stage: &Path,
    out: &Path,
) -> Result<Vec<PathBuf>> {
    snap(identity, built, stage, out).map(|snap| vec![snap])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_appimage_pins_name_fixed_releases() {
        for pin in [APPIMAGETOOL, APPIMAGE_RUNTIME] {
            assert!(
                !pin.url().contains("/continuous/"),
                "{} is a moving release",
                pin.url()
            );
        }
    }

    const LDCONFIG: &str = "\
\tlibxkbcommon.so.0 (libc6,x86-64) => /lib/x86_64-linux-gnu/libxkbcommon.so.0
\tlibxkbcommon-x11.so.0 (libc6,x86-64) => /lib/x86_64-linux-gnu/libxkbcommon-x11.so.0
\tlibxcb-xkb.so.1 (libc6) => /lib/i386-linux-gnu/libxcb-xkb.so.1
\tlibxcb-xkb.so.1 (libc6,x86-64) => /lib/x86_64-linux-gnu/libxcb-xkb.so.1
";

    #[test]
    fn the_appimage_bundles_every_library_beyond_the_system_ones_with_their_own() {
        let needs_of = |path: &Path| {
            Ok(match path.file_name().unwrap().to_str().unwrap() {
                "libxkbcommon-x11.so.0" => {
                    vec![
                        "libxkbcommon.so.0".into(),
                        "libxcb-xkb.so.1".into(),
                        "libxcb.so.1".into(),
                    ]
                }
                "libxcb-xkb.so.1" => vec!["libxcb.so.1".into(), "libc.so.6".into()],
                _ => vec!["libc.so.6".into()],
            })
        };
        let wanted = libraries_to_bundle(
            [
                "libasound.so.2",
                "libxcb.so.1",
                "libxkbcommon-x11.so.0",
                "libxkbcommon.so.0",
                "libc.so.6",
            ]
            .map(String::from),
            needs_of,
            |name| locate(LDCONFIG, name),
        )
        .unwrap();
        let names: Vec<_> = wanted.iter().map(|(name, _)| name.as_str()).collect();
        assert_eq!(
            names,
            [
                "libxcb-xkb.so.1",
                "libxkbcommon-x11.so.0",
                "libxkbcommon.so.0"
            ]
        );
        assert_eq!(
            wanted[0].1,
            Path::new("/lib/x86_64-linux-gnu/libxcb-xkb.so.1")
        );
    }

    #[test]
    fn the_appimage_refuses_a_library_this_system_lacks() {
        let missing = libraries_to_bundle(
            ["libwhatever.so.3".to_string()],
            |_| Ok(Vec::new()),
            |name| locate(LDCONFIG, name),
        )
        .unwrap_err();
        assert!(missing.contains("libwhatever.so.3"), "{missing}");
    }

    #[test]
    fn a_program_that_loads_a_library_from_outside_the_appimage_fails_the_package() {
        let dir = Path::new("/stage/AppDir");
        let inside = "\
\tlinux-vdso.so.1 (0x00007ffd)
\tlibxkbcommon-x11.so.0 => /stage/AppDir/lib/libxkbcommon-x11.so.0 (0x00007f01)
\tlibxcb.so.1 => /lib/x86_64-linux-gnu/libxcb.so.1 (0x00007f02)
\tlibXau.so.6 => /lib/x86_64-linux-gnu/libXau.so.6 (0x00007f05)
\tlibc.so.6 => /lib/x86_64-linux-gnu/libc.so.6 (0x00007f03)
\t/lib64/ld-linux-x86-64.so.2 (0x00007f04)
";
        let bundled = [(
            "libxkbcommon-x11.so.0".to_string(),
            PathBuf::from("/lib/x86_64-linux-gnu/libxkbcommon-x11.so.0"),
        )];
        resolved_inside(inside, dir, &bundled).unwrap();
        let outside = inside.replace(
            "/stage/AppDir/lib/libxkbcommon-x11.so.0",
            "/lib/x86_64-linux-gnu/libxkbcommon-x11.so.0",
        );
        let error = resolved_inside(&outside, dir, &bundled).unwrap_err();
        assert!(error.contains("libxkbcommon-x11.so.0"), "{error}");
        let missing = inside.replace(
            "/stage/AppDir/lib/libxkbcommon-x11.so.0 (0x00007f01)",
            "not found",
        );
        assert!(resolved_inside(&missing, dir, &bundled).is_err());
        let missing_system = inside.replace(
            "/lib/x86_64-linux-gnu/libXau.so.6 (0x00007f05)",
            "not found",
        );
        assert!(resolved_inside(&missing_system, dir, &bundled).is_err());
    }

    #[test]
    fn a_program_that_rhel_9_cannot_start_is_not_packaged() {
        let dir = tempfile::tempdir().unwrap();
        let program = |name: &str, versions: &[(&str, &[&str])]| {
            std::fs::write(
                dir.path().join(name),
                elf::fake_program(&["libm.so.6"], versions),
            )
            .unwrap();
        };
        let first: (&str, &[&str]) = ("GLIBC_2.2.5", &["memcpy"]);
        program("kchess", &[first, ("GLIBC_2.35", &["hypot"])]);
        program("stockfish", &[first, ("GLIBC_2.35", &["_dl_find_object"])]);
        reach_older_systems(dir.path()).unwrap();
        let glibc = |name: &str| {
            elf::needs(&std::fs::read(dir.path().join(name)).unwrap())
                .unwrap()
                .glibc
        };
        assert_eq!(glibc("kchess"), Some((2, 2)));
        assert_eq!(glibc("stockfish"), Some((2, 35)), "the release's own file");
        program("kchess-cli", &[first, ("GLIBC_2.36", &["arc4random"])]);
        let refused = reach_older_systems(dir.path()).unwrap_err();
        assert!(refused.contains("needs glibc 2.36"), "{refused}");
    }

    #[test]
    fn the_deb_needs_the_newest_glibc_any_of_its_programs_does() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(
            dir.path().join("kchess"),
            elf::fake_elf(&["libc.so.6"], &["GLIBC_2.39"]),
        )
        .unwrap();
        std::fs::create_dir(dir.path().join("voice")).unwrap();
        std::fs::write(
            dir.path().join("voice/libvosk.so"),
            elf::fake_elf(&["libc.so.6"], &["GLIBC_2.35"]),
        )
        .unwrap();
        std::fs::write(dir.path().join("THIRD_PARTY_LICENSES.txt"), "GLIBC_2.99").unwrap();
        assert_eq!(glibc_needed(dir.path()).unwrap(), (2, 39));
        let identity = Identity::new("2026.12.1".into());
        assert!(
            control(&identity, 1, (2, 39)).contains("\nDepends: libc6 (>= 2.39), libxkbcommon0,"),
            "{}",
            control(&identity, 1, (2, 39))
        );
    }
}
