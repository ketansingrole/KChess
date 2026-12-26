#![cfg_attr(not(target_os = "macos"), allow(dead_code))]

use std::path::{Path, PathBuf};

use kchess_delta::Asset;

use super::{Built, Identity, copy_licenses, copy_program, copy_voice};
use crate::util::{Result, escape_markup, root, run, run_redacted, say};

const MICROPHONE: &str =
    "KChess uses your microphone to recognize spoken chess moves and square names on this device.";

#[derive(Clone, Copy)]
pub enum Value<'a> {
    Text(&'a str),
    True,
    False,
}

pub fn plist(entries: &[(&str, Value)]) -> String {
    let mut out = String::from(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<!DOCTYPE plist PUBLIC \"-//Apple//DTD PLIST 1.0//EN\" \"http://www.apple.com/DTDs/PropertyList-1.0.dtd\">\n<plist version=\"1.0\">\n<dict>\n",
    );
    for (key, value) in entries {
        out.push_str(&format!("  <key>{key}</key>\n"));
        match value {
            Value::Text(text) => {
                out.push_str(&format!("  <string>{}</string>\n", escape_markup(text)))
            }
            Value::True => out.push_str("  <true/>\n"),
            Value::False => out.push_str("  <false/>\n"),
        }
    }
    out.push_str("</dict>\n</plist>\n");
    out
}

pub fn info_plist(identity: &Identity, store: bool) -> String {
    let mut entries = vec![
        ("CFBundleName", Value::Text(identity.name)),
        ("CFBundleDisplayName", Value::Text(identity.name)),
        ("CFBundleIdentifier", Value::Text(identity.app_id)),
        ("CFBundleExecutable", Value::Text(identity.mac_exe)),
        ("CFBundleIconFile", Value::Text("icon")),
        ("CFBundlePackageType", Value::Text("APPL")),
        ("CFBundleShortVersionString", Value::Text(&identity.version)),
        ("CFBundleVersion", Value::Text(&identity.version)),
        (
            "LSApplicationCategoryType",
            Value::Text("public.app-category.board-games"),
        ),
        ("LSMinimumSystemVersion", Value::Text(super::MACOS_MINIMUM)),
        ("NSHumanReadableCopyright", Value::Text(super::COPYRIGHT)),
        ("NSMicrophoneUsageDescription", Value::Text(MICROPHONE)),
        ("NSHighResolutionCapable", Value::True),
    ];
    if store {
        entries.push(("ITSAppUsesNonExemptEncryption", Value::False));
    }
    plist(&entries)
}

fn developer_id_entitlements() -> String {
    plist(&[("com.apple.security.device.audio-input", Value::True)])
}

pub fn apple_silicon() -> Result {
    if std::env::consts::ARCH == "aarch64" {
        Ok(())
    } else {
        Err("macOS packages are Apple Silicon only.".into())
    }
}

pub fn text(path: &Path) -> String {
    path.to_string_lossy().to_string()
}

fn sign_identity() -> String {
    std::env::var("KCHESS_SIGN_IDENTITY").unwrap_or_default()
}

fn sign(app: &Path, nested: &[PathBuf], stage: &Path) -> Result {
    let identity = sign_identity();
    if identity.is_empty() {
        say("Signing ad hoc (no KCHESS_SIGN_IDENTITY)…");
        for path in nested {
            run("codesign", &["--force", "--sign", "-", &text(path)])?;
        }
        return run("codesign", &["--force", "--sign", "-", &text(app)]);
    }
    say(&format!("Signing as {identity} with the hardened runtime…"));
    let entitlements = stage.join("entitlements.plist");
    std::fs::write(&entitlements, developer_id_entitlements())
        .map_err(|cause| cause.to_string())?;
    let flags = [
        "--force",
        "--timestamp",
        "--options",
        "runtime",
        "--sign",
        identity.as_str(),
    ];
    for path in nested {
        let mut args: Vec<&str> = flags.to_vec();
        let path = text(path);
        args.push(&path);
        run("codesign", &args)?;
    }
    let mut args: Vec<&str> = flags.to_vec();
    let (entitlements_text, app_text) = (text(&entitlements), text(app));
    args.extend(["--entitlements", &entitlements_text, &app_text]);
    run("codesign", &args)?;
    let _ = std::fs::remove_file(&entitlements);
    Ok(())
}

fn notarize(apps: &[&Path], stage: &Path) -> Result {
    if sign_identity().is_empty() {
        return Ok(());
    }
    let var = |name: &str| std::env::var(name).unwrap_or_default();
    let (apple_id, password, team) = (
        var("APPLE_ID"),
        var("APPLE_APP_SPECIFIC_PASSWORD"),
        var("APPLE_TEAM_ID"),
    );
    if apple_id.is_empty() || password.is_empty() || team.is_empty() {
        return Err("Signed Mac packages require APPLE_ID, APPLE_APP_SPECIFIC_PASSWORD and APPLE_TEAM_ID for notarization.".into());
    }
    say("Notarizing…");
    let folder = stage.join("notarize");
    std::fs::create_dir_all(&folder).map_err(|cause| cause.to_string())?;
    for (index, app) in apps.iter().enumerate() {
        run(
            "ditto",
            &[&text(app), &text(&folder.join(format!("{index}.app")))],
        )?;
    }
    let upload = text(&stage.join("notarize.zip"));
    run("ditto", &["-c", "-k", &text(&folder), &upload])?;
    run_redacted(
        "xcrun",
        &[
            "notarytool",
            "submit",
            &upload,
            "--apple-id",
            &apple_id,
            "--password",
            &password,
            "--team-id",
            &team,
            "--wait",
        ],
        &[&password],
    )?;
    let _ = std::fs::remove_file(&upload);
    let _ = std::fs::remove_dir_all(&folder);
    for app in apps {
        run("xcrun", &["stapler", "staple", &text(app)])?;
    }
    Ok(())
}

pub fn assemble(
    identity: &Identity,
    built: &Built,
    app: &Path,
    store: bool,
) -> Result<Vec<PathBuf>> {
    let contents = app.join("Contents");
    let macos = contents.join("MacOS");
    let programs = built.programs(identity.mac_exe, !store);
    for (from, name) in &programs {
        copy_program(from, &macos.join(name))?;
    }
    let resources = contents.join("Resources");
    let mut nested = copy_voice(built, &resources)?;
    std::fs::copy(
        root().join("apps/gpui/build/icon.icns"),
        resources.join("icon.icns"),
    )
    .map_err(|cause| cause.to_string())?;
    copy_licenses(built, &resources)?;
    std::fs::write(contents.join("Info.plist"), info_plist(identity, store))
        .map_err(|cause| cause.to_string())?;
    let helpers = programs.iter().skip(1).map(|(_, name)| macos.join(name));
    nested.extend(helpers);
    Ok(nested)
}

pub fn package(
    identity: &Identity,
    built: &Built,
    stage: &Path,
    out: &Path,
) -> Result<Vec<PathBuf>> {
    apple_silicon()?;
    let app = stage.join(format!("{}.app", identity.name));
    let nested = assemble(identity, built, &app, false)?;
    sign(&app, &nested, stage)?;
    notarize(&[&app], stage)?;
    let zipped = stage.join("zip");
    run(
        "ditto",
        &[
            &text(&app),
            &text(&zipped.join(format!("{}.app", identity.name))),
        ],
    )?;

    let zip = out.join(identity.asset(Asset::MacZip));
    say("Making the zip…");
    run(
        "ditto",
        &["-c", "-k", "--sequesterRsrc", &text(&zipped), &text(&zip)],
    )?;
    say("Making the disk image…");
    let image = stage_disk_image(stage)?;
    run(
        "ditto",
        &[
            &text(&app),
            &text(&image.path().join(format!("{}.app", identity.name))),
        ],
    )?;
    let dmg = out.join(identity.asset(Asset::MacDmg));
    retrying(3, std::time::Duration::from_secs(10), || {
        run(
            "hdiutil",
            &[
                "create",
                "-volname",
                identity.name,
                "-srcfolder",
                &text(image.path()),
                "-fs",
                "HFS+",
                "-format",
                "UDZO",
                "-imagekey",
                "zlib-level=9",
                "-ov",
                &text(&dmg),
            ],
        )
    })?;
    image
        .close()
        .map_err(|cause| format!("Could not remove the disk image staging folder: {cause}"))?;
    verify_zip(identity, &zip)?;
    Ok(vec![zip, dmg])
}

fn stage_disk_image(stage: &Path) -> Result<tempfile::TempDir> {
    let image = tempfile::Builder::new()
        .prefix("dmg-")
        .tempdir_in(stage)
        .map_err(|cause| {
            format!(
                "Could not stage the disk image in {}: {cause}",
                stage.display()
            )
        })?;
    std::os::unix::fs::symlink("/Applications", image.path().join("Applications"))
        .map_err(|cause| cause.to_string())?;
    Ok(image)
}

fn retrying(attempts: u32, pause: std::time::Duration, mut work: impl FnMut() -> Result) -> Result {
    let mut tried = 1;
    loop {
        match work() {
            Err(cause) if tried < attempts => {
                say(&format!("{cause}; trying again ({tried} of {attempts})…"));
                std::thread::sleep(pause);
                tried += 1;
            }
            done => return done,
        }
    }
}

fn plist_value<'a>(plist: &'a str, key: &str) -> Option<&'a str> {
    let after = plist.split_once(&format!("<key>{key}</key>"))?.1;
    let value = after.trim_start().strip_prefix("<string>")?;
    value.split_once("</string>").map(|(value, _)| value)
}

fn check_zip(identity: &Identity, mut entry: impl FnMut(&str) -> Option<Vec<u8>>) -> Result {
    let contents = format!("{}.app/Contents", identity.name);
    let plist = entry(&format!("{contents}/Info.plist"))
        .ok_or_else(|| format!("The zip has no {contents}/Info.plist."))?;
    let plist = String::from_utf8_lossy(&plist);
    let expected = [
        ("CFBundleIdentifier", identity.app_id),
        ("CFBundleExecutable", identity.mac_exe),
        ("CFBundleShortVersionString", identity.version.as_str()),
    ];
    for (key, value) in expected {
        if plist_value(&plist, key) != Some(value) {
            return Err(format!(
                "{contents}/Info.plist has {key} {:?}, not {value:?}.",
                plist_value(&plist, key)
            ));
        }
    }
    for file in [
        format!("MacOS/{}", identity.mac_exe),
        "_CodeSignature/CodeResources".into(),
    ] {
        if entry(&format!("{contents}/{file}")).is_none() {
            return Err(format!("The zip has no {contents}/{file}."));
        }
    }
    Ok(())
}

fn verify_zip(identity: &Identity, zip: &Path) -> Result {
    let file = std::fs::File::open(zip).map_err(|cause| cause.to_string())?;
    let mut archive = zip::ZipArchive::new(file).map_err(|cause| cause.to_string())?;
    check_zip(identity, |name| {
        use std::io::Read as _;
        let mut file = archive.by_name(name).ok()?;
        let mut bytes = Vec::new();
        file.read_to_end(&mut bytes).ok()?;
        Some(bytes)
    })?;
    say("The zip holds KChess.");
    Ok(())
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_busy_tool_is_tried_again() {
        let mut calls = 0;
        let made = super::retrying(3, std::time::Duration::ZERO, || {
            calls += 1;
            if calls < 2 {
                Err("hdiutil: create failed - Resource busy".into())
            } else {
                Ok(())
            }
        });
        assert!(made.is_ok());
        assert_eq!(calls, 2);
        let mut calls = 0;
        let failed = super::retrying(3, std::time::Duration::ZERO, || {
            calls += 1;
            Err(format!("busy {calls}"))
        });
        assert_eq!(failed.unwrap_err(), "busy 3");
    }

    use super::*;

    fn zip_of(identity: &Identity) -> std::collections::HashMap<String, Vec<u8>> {
        let mut files = std::collections::HashMap::new();
        let dir = "KChess.app";
        files.insert(
            format!("{dir}/Contents/Info.plist"),
            info_plist(identity, false).into_bytes(),
        );
        files.insert(format!("{dir}/Contents/MacOS/kchess"), vec![0]);
        files.insert(
            format!("{dir}/Contents/_CodeSignature/CodeResources"),
            vec![0],
        );
        files
    }

    #[test]
    fn the_zip_must_carry_the_signed_app() {
        let identity = Identity::new("2026.12.0".into());
        let good = zip_of(&identity);
        assert_eq!(check_zip(&identity, |name| good.get(name).cloned()), Ok(()));

        let mut unsigned = zip_of(&identity);
        unsigned.retain(|name, _| !name.contains("_CodeSignature"));
        assert!(check_zip(&identity, |name| unsigned.get(name).cloned()).is_err());

        let older = zip_of(&Identity::new("2026.11.0".into()));
        assert!(check_zip(&identity, |name| older.get(name).cloned()).is_err());
    }
}
