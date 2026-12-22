#[cfg(unix)]
use super::super::Install;
use super::super::{
    Package, Signer, Tools, authenticode, codesign_details, codesign_verify, developer_requirement,
    downloads_in, meets_requirement, signer, swap_file,
};
use super::{processes, scratch};
#[cfg(unix)]
use kchess_contracts::{CoreError, said};
use std::path::Path;
#[cfg(unix)]
use std::path::PathBuf;

const DEVELOPER_ID: &str = "Executable=/Applications/KChess.app/Contents/MacOS/KChess
Identifier=com.kchess.app
Format=app bundle with Mach-O thin (arm64)
CodeDirectory v=20500 size=51297 flags=0x10000(runtime) hashes=1592+7 location=embedded
Signature size=9046
Authority=Developer ID Application: Ketan Singrole (TEAM123456)
Authority=Developer ID Certification Authority
Authority=Apple Root CA
Timestamp=27 Nov 2026 at 10:02:11
Info.plist entries=24
TeamIdentifier=TEAM123456
Runtime Version=15.0.0
Sealed Resources version=2 rules=13 files=118
Internal requirements count=1 size=212
";

const AD_HOC: &str = "Executable=/Applications/KChess.app/Contents/MacOS/KChess
Identifier=com.kchess.app
Format=app bundle with Mach-O thin (arm64)
CodeDirectory v=20400 size=51233 flags=0x2(adhoc) hashes=1592+7 location=embedded
Signature=adhoc
Info.plist entries=24
TeamIdentifier=not set
Sealed Resources version=2 rules=13 files=118
Internal requirements count=0 size=12
";

#[test]
fn codesign_names_the_team_and_the_app() {
    assert_eq!(
        codesign_details(DEVELOPER_ID),
        Signer {
            valid: false,
            identity: Some("TEAM123456".into()),
            app: Some("com.kchess.app".into()),
        }
    );
    assert_eq!(
        codesign_details(AD_HOC),
        Signer {
            valid: false,
            identity: None,
            app: Some("com.kchess.app".into()),
        },
        "an ad hoc signature has no team"
    );
    assert_eq!(
        codesign_details("/Applications/KChess.app: code object is not signed at all\n"),
        Signer::default()
    );
}

#[test]
fn authenticode_is_valid_only_when_powershell_says_so() {
    assert_eq!(
        authenticode("Valid\r\nCN=Ketan Singrole, O=Ketan Singrole, C=GB\r\n"),
        Signer {
            valid: true,
            identity: Some("CN=Ketan Singrole, O=Ketan Singrole, C=GB".into()),
            app: None,
        }
    );
    assert_eq!(
        authenticode("HashMismatch\r\nCN=Ketan Singrole\r\n"),
        Signer::default(),
        "a broken signature names no signer"
    );
    assert_eq!(authenticode("NotSigned\r\n\r\n"), Signer::default());
    assert_eq!(
        authenticode(""),
        Signer::default(),
        "PowerShell did not run"
    );
}

#[test]
fn codesign_is_given_its_options_before_the_bundle() {
    let tools = Tools::system();
    let bundle = Path::new("/Applications/KChess.app");
    let requirement = developer_requirement("com.kchess.app", "TEAM123456");
    let verify = codesign_verify(&tools, bundle, Some(&requirement));
    assert_eq!(verify.get_program(), "codesign");
    let args: Vec<_> = verify.get_args().collect();
    assert_eq!(
        args,
        [
            "--verify",
            "--deep",
            "--strict",
            "-R",
            requirement.as_str(),
            "/Applications/KChess.app"
        ]
    );
}

#[cfg(unix)]
fn script(path: &Path, body: &str) -> PathBuf {
    use std::os::unix::fs::PermissionsExt as _;
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, format!("#!/bin/sh\n{body}\n")).unwrap();
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o755)).unwrap();
    path.to_path_buf()
}

#[cfg(unix)]
fn gone() -> u32 {
    let mut done = std::process::Command::new("true").spawn().unwrap();
    let id = done.id();
    done.wait().unwrap();
    id
}

#[cfg(unix)]
fn stand_ins(folder: &Path) -> Tools {
    Tools {
        codesign: folder.join("codesign").into(),
        powershell: folder.join("powershell").into(),
        ditto: folder.join("ditto").into(),
        elevate: folder.join("pkexec").into(),
        after: gone(),
    }
}

#[cfg(unix)]
#[test]
fn a_bundle_is_signed_as_codesign_says() {
    use super::super::signed_as_running;
    let _processes = processes();
    let folder = scratch("codesign-stand-in");
    let tools = stand_ins(&folder);
    script(
        &folder.join("codesign"),
        &format!(
            r#"echo "$@" >> '{log}'
for last; do :; done
case "$1" in
--verify)
  case "$last" in *tampered*) exit 1;; esac
  [ "$4" != "-R" ] && exit 0
  case "$last" in *real-developer*) exit 0;; *) exit 1;; esac;;
--display)
  case "$last" in
  *developer*) printf 'Identifier=com.kchess.app\nTeamIdentifier=TEAM123456\n' >&2;;
  *) printf 'Identifier=com.kchess.app\nTeamIdentifier=not set\n' >&2;;
  esac;;
esac"#,
            log = folder.join("asked").display()
        ),
    );
    let bundle = |name: &str| folder.join(format!("{name}.app"));
    let read = signer(&tools, Package::MacZip, &bundle("real-developer"));
    assert_eq!(
        read,
        Signer {
            valid: true,
            identity: Some("TEAM123456".into()),
            app: Some("com.kchess.app".into()),
        }
    );
    assert!(!signer(&tools, Package::MacZip, &bundle("tampered")).valid);

    let install = Install {
        package: Package::MacZip,
        path: bundle("real-developer"),
    };
    let update = |name: &str| signed_as_running(&tools, Package::MacZip, &install, &bundle(name));
    assert_eq!(update("real-developer-update"), Ok(()));
    assert_eq!(
        update("forged-developer"),
        Err(CoreError::new(said::UPDATE_NOT_SIGNED_BY_KCHESS)
            .with_detail("another developer signed it")),
        "the team claimed, without Apple's chain"
    );
    assert_eq!(
        update("ad-hoc"),
        Err(CoreError::new(said::UPDATE_NOT_SIGNED_BY_KCHESS)
            .with_detail("another developer signed it"))
    );
    assert_eq!(
        update("tampered-developer"),
        Err(CoreError::new(said::UPDATE_NOT_SIGNED_BY_KCHESS)
            .with_detail("the signature is not valid"))
    );
    let ad_hoc = Install {
        package: Package::MacZip,
        path: bundle("ad-hoc"),
    };
    assert_eq!(
        signed_as_running(&tools, Package::MacZip, &ad_hoc, &bundle("ad-hoc-update")),
        Ok(())
    );
    let asked = std::fs::read_to_string(folder.join("asked")).unwrap();
    assert!(
        asked.contains(&format!(
            "--verify --deep --strict -R {} {}",
            developer_requirement("com.kchess.app", "TEAM123456"),
            bundle("forged-developer").display()
        )),
        "{asked}"
    );
    let _ = std::fs::remove_dir_all(&folder);
}

#[test]
fn a_missing_tool_vouches_for_nothing() {
    let _processes = processes();
    let tools = Tools {
        codesign: "/nonexistent/codesign".into(),
        powershell: "/nonexistent/powershell".into(),
        ..Tools::system()
    };
    let path = Path::new("/nonexistent/KChess.app");
    assert_eq!(signer(&tools, Package::MacZip, path), Signer::default());
    assert_eq!(
        signer(&tools, Package::WindowsInstaller, path),
        Signer::default()
    );
    assert_eq!(signer(&tools, Package::AppImage, path), Signer::default());
    assert!(!meets_requirement(&tools, path, "=anchor apple generic"));
}

#[test]
fn a_failed_swap_leaves_nothing_beside_the_app() {
    let folder = scratch("failed-swap");
    let installed = folder.join("KChess.AppImage");
    std::fs::create_dir_all(installed.join("inside")).unwrap();
    let staged = folder.join("new.AppImage");
    std::fs::write(&staged, "new").unwrap();
    let swapped = swap_file(&staged, &installed);
    assert!(
        swapped.as_ref().is_err_and(|cause| cause
            .message
            .starts_with("The update could not be installed")),
        "{swapped:?}"
    );
    assert!(!super::super::incoming(&installed).exists());
    assert!(installed.join("inside").is_dir());

    let bundle = folder.join("KChess.app");
    let replaced = super::super::replace_by(&folder.join("gone.app"), &bundle, |_, _| Ok(()));
    assert!(
        replaced.as_ref().is_err_and(|cause| cause
            .message
            .starts_with("The update could not be installed")),
        "{replaced:?}"
    );
    assert!(!super::super::incoming(&bundle).exists());
    let _ = std::fs::remove_dir_all(&folder);
}

#[cfg(unix)]
#[test]
fn a_patched_deb_keeps_its_links() {
    use super::super::patch::{Patch, rebuild};
    let root = scratch("patch-links");
    let mut old = kchess_delta::Tree::new();
    old.insert("opt/KChess/kchess", super::file_node(b"program", true));
    let mut new = old.clone();
    new.insert(
        "usr/bin/kchess",
        kchess_delta::Node::Link("/opt/KChess/kchess".into()),
    );
    new.insert("var/lib/kchess", kchess_delta::Node::Dir);
    let installed = root.join("installed");
    std::fs::create_dir_all(installed.join("opt/KChess")).unwrap();
    std::fs::write(installed.join("opt/KChess/kchess"), "program").unwrap();
    let delta = root.join("update.delta");
    let extras = [("control.tar.gz".to_string(), b"control".to_vec())];
    std::fs::write(&delta, super::patch_between(&old, &new, &extras)).unwrap();
    let deb = rebuild(
        &Patch {
            delta: &delta,
            package: Package::Deb,
            install: &installed,
            root: &installed,
            current: "2026.11.0",
            version: "2026.11.1",
            deb: "KChess.deb",
        },
        &root.join("work"),
    )
    .unwrap();
    let bytes = std::fs::read(&deb).unwrap();
    let data_at = bytes.windows(8).position(|w| w == b"data.tar").unwrap() + 60;
    let entries = || {
        tar::Archive::new(&bytes[data_at..])
            .entries()
            .unwrap()
            .map(Result::unwrap)
            .map(|entry| {
                let path = entry.path().unwrap().to_string_lossy().into_owned();
                (path, entry.header().entry_type())
            })
            .collect::<Vec<_>>()
    };
    assert!(
        entries().contains(&("var/lib/kchess/".into(), tar::EntryType::Directory)),
        "an empty folder: {:?}",
        entries()
    );
    let mut archive = tar::Archive::new(&bytes[data_at..]);
    let link = archive
        .entries()
        .unwrap()
        .map(Result::unwrap)
        .find(|entry| entry.path().unwrap().ends_with("usr/bin/kchess"))
        .unwrap();
    assert_eq!(link.header().entry_type(), tar::EntryType::Symlink);
    assert_eq!(
        link.link_name().unwrap().unwrap().to_string_lossy(),
        "/opt/KChess/kchess"
    );
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn downloads_go_to_a_private_folder_of_this_users_cache() {
    let cache = dirs::cache_dir().unwrap();
    assert_eq!(
        super::super::downloads_root(),
        downloads_in(&cache),
        "the same folder every start"
    );
    let folder = scratch("no-cache");
    std::fs::write(folder.join("file"), "").unwrap();
    assert!(downloads_in(&folder.join("file/cache")).is_err());
    #[cfg(unix)]
    assert!(super::super::private_dir(&folder.join("updates"), &folder.join("gone")).is_err());
    let _ = std::fs::remove_dir_all(&folder);
}
