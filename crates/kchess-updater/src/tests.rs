#![allow(
    clippy::disallowed_methods,
    reason = "a test waits for the programs it runs, on its own thread (allowed: some platforms run none)"
)]
use super::{
    Install, Package, Release, Signer, Workspace, aside, asset_name, detect, downloads_in,
    incoming, latest, offer, parse_version, replace_by, signed_alike, swap_file, tidy,
};
use kchess_contracts::{CoreError, said};
use sha2::{Digest, Sha256};
use std::io::Read as _;
use std::path::{Path, PathBuf};

static PROCESSES: std::sync::Mutex<()> = std::sync::Mutex::new(());

fn processes() -> std::sync::MutexGuard<'static, ()> {
    PROCESSES
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

fn scratch(name: &str) -> PathBuf {
    let folder = std::env::temp_dir().join(format!("kchess-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&folder);
    std::fs::create_dir_all(&folder).unwrap();
    folder
}

#[test]
fn only_a_package_updates_itself() {
    let bundle = Path::new("/Applications/KChess.app");
    assert_eq!(
        detect("macos", &bundle.join("Contents/MacOS/kchess"), None),
        Some(Install {
            package: Package::MacZip,
            path: bundle.to_path_buf()
        })
    );
    assert_eq!(
        detect("macos", Path::new("/repo/target/release/KChess"), None),
        None
    );

    let folder = scratch("detect");
    let installed = folder.join("Programs/kchess");
    std::fs::create_dir_all(&installed).unwrap();
    let exe = installed.join("KChess.exe");
    assert_eq!(
        detect("windows", &exe, None),
        None,
        "no uninstaller beside it"
    );
    std::fs::write(installed.join("Uninstall KChess.exe"), "").unwrap();
    assert_eq!(
        detect("windows", &exe, None),
        Some(Install {
            package: Package::WindowsInstaller,
            path: installed.clone()
        })
    );

    let appimage = folder.join("KChess.AppImage");
    std::fs::write(&appimage, "").unwrap();
    let mounted = Path::new("/tmp/.mount_KChess/kchess");
    assert_eq!(
        detect("linux", mounted, Some(appimage.clone())),
        Some(Install {
            package: Package::AppImage,
            path: appimage
        })
    );
    assert_eq!(
        detect("linux", Path::new("/opt/KChess/kchess"), None),
        Some(Install {
            package: Package::Deb,
            path: PathBuf::from("/opt/KChess/kchess")
        })
    );
    assert_eq!(
        detect("linux", Path::new("/home/me/kchess/kchess"), None),
        None
    );
    let _ = std::fs::remove_dir_all(&folder);
}

#[cfg(target_os = "macos")]
#[test]
fn the_new_bundle_takes_the_old_ones_place() {
    let folder = scratch("replace");
    let (installed, staged) = (folder.join("KChess.app"), folder.join("new/KChess.app"));
    std::fs::create_dir_all(&installed).unwrap();
    std::fs::create_dir_all(&staged).unwrap();
    std::fs::write(installed.join("kchess"), "old").unwrap();
    std::fs::write(staged.join("kchess"), "new").unwrap();
    super::replace(&staged, &installed).unwrap();
    assert_eq!(
        std::fs::read_to_string(installed.join("kchess")).unwrap(),
        "new"
    );
    assert!(!folder.join(".KChess.app-old").exists());
    assert!(!incoming(&installed).exists());
    let _ = std::fs::remove_dir_all(&folder);
}

#[test]
fn an_interrupted_replacement_leaves_the_installed_app_whole() {
    let folder = scratch("interrupted");
    let installed = folder.join("KChess.app");
    std::fs::create_dir_all(&installed).unwrap();
    std::fs::write(installed.join("kchess"), "old").unwrap();
    let partial = incoming(&installed);
    std::fs::create_dir_all(&partial).unwrap();
    std::fs::write(partial.join("half"), "").unwrap();
    let install = Install {
        package: Package::MacZip,
        path: installed.clone(),
    };
    tidy(Some(&install), None);
    assert!(!partial.exists());
    assert_eq!(
        std::fs::read_to_string(installed.join("kchess")).unwrap(),
        "old"
    );
    let _ = std::fs::remove_dir_all(&folder);
}

#[test]
fn without_an_exchange_the_installed_app_stays_in_place() {
    let folder = scratch("no-exchange");
    let (installed, staged) = (folder.join("KChess.app"), folder.join("new/KChess.app"));
    std::fs::create_dir_all(&installed).unwrap();
    std::fs::create_dir_all(&staged).unwrap();
    std::fs::write(installed.join("kchess"), "old").unwrap();
    std::fs::write(staged.join("kchess"), "new").unwrap();
    let unsupported = |_: &Path, _: &Path| Err(std::io::ErrorKind::Unsupported.into());
    let failed = replace_by(&staged, &installed, unsupported).unwrap_err();
    assert_eq!(failed.said, said::UPDATE_COULD_NOT_REPLACE_KCHESS);
    assert_eq!(
        std::fs::read_to_string(installed.join("kchess")).unwrap(),
        "old"
    );
    assert!(!aside(&installed).exists());
    assert!(!incoming(&installed).exists());
    let _ = std::fs::remove_dir_all(&folder);
}

#[test]
fn each_running_app_keeps_its_own_downloads() {
    let _processes = processes();
    let folder = scratch("workspaces");
    let root = downloads_in(&folder).unwrap();
    let first = Workspace::open(&root).unwrap();
    let staged = first.path.join("2026.11.0/update");
    std::fs::create_dir_all(staged.parent().unwrap()).unwrap();
    std::fs::write(&staged, "checked").unwrap();
    let second = Workspace::open(&root).unwrap();
    assert!(staged.exists());
    let stopped = first.path.clone();
    drop(first);
    let _third = Workspace::open(&root).unwrap();
    assert!(!stopped.exists());
    assert!(second.path.exists());
    let _ = std::fs::remove_dir_all(&folder);
}

#[cfg(unix)]
#[test]
fn downloads_never_go_through_a_folder_that_is_not_private() {
    use std::os::unix::fs::PermissionsExt as _;
    let folder = scratch("private");
    let elsewhere = folder.join("elsewhere");
    std::fs::create_dir_all(&elsewhere).unwrap();
    let cache = folder.join("cache");
    std::fs::create_dir_all(&cache).unwrap();
    std::os::unix::fs::symlink(&elsewhere, cache.join("kchess-update")).unwrap();
    assert!(downloads_in(&cache).is_err(), "a link is refused");
    let fresh = folder.join("fresh");
    let root = downloads_in(&fresh).unwrap();
    for dir in [root.parent().unwrap(), root.as_path()] {
        let mode = std::fs::metadata(dir).unwrap().permissions().mode();
        assert_eq!(mode & 0o077, 0, "only its owner can use {}", dir.display());
    }
    let _ = std::fs::remove_dir_all(&folder);
}

#[test]
fn the_new_appimage_replaces_the_running_one() {
    let folder = scratch("appimage");
    let (installed, staged) = (folder.join("KChess.AppImage"), folder.join("download"));
    std::fs::write(&installed, "old").unwrap();
    std::fs::write(&staged, "new").unwrap();
    swap_file(&staged, &installed).unwrap();
    assert_eq!(std::fs::read_to_string(&installed).unwrap(), "new");
    assert!(!folder.join(".KChess.AppImage.new").exists());
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        let mode = std::fs::metadata(&installed).unwrap().permissions().mode();
        assert_eq!(mode & 0o111, 0o111, "executable");
    }
    let _ = std::fs::remove_dir_all(&folder);
}

#[test]
fn an_update_is_signed_as_the_app_it_replaces() {
    let developer = Signer {
        valid: true,
        identity: Some("TEAM123".into()),
        app: Some("com.kchess.app".into()),
    };
    assert_eq!(signed_alike(&developer, &developer.clone()), Ok(()));
    let other_team = Signer {
        identity: Some("OTHER".into()),
        ..developer.clone()
    };
    assert!(signed_alike(&developer, &other_team).is_err());
    let ad_hoc = Signer {
        valid: true,
        identity: None,
        app: Some("com.kchess.app".into()),
    };
    assert!(
        signed_alike(&developer, &ad_hoc).is_err(),
        "lost its signer"
    );
    assert_eq!(signed_alike(&ad_hoc, &ad_hoc.clone()), Ok(()));
    let broken = Signer {
        valid: false,
        ..ad_hoc.clone()
    };
    assert!(signed_alike(&ad_hoc, &broken).is_err());
    let other_app = Signer {
        app: Some("com.example.other".into()),
        ..ad_hoc.clone()
    };
    assert!(signed_alike(&ad_hoc, &other_app).is_err());
    let ad_hoc_build = Signer {
        app: developer.app.clone(),
        ..ad_hoc.clone()
    };
    assert_eq!(signed_alike(&ad_hoc_build, &developer), Ok(()));
    assert_eq!(signed_alike(&Signer::default(), &Signer::default()), Ok(()));
}

#[test]
fn packages_are_named_as_the_release_names_them() {
    let x64 = std::env::consts::ARCH == "x86_64";
    let name = |package| asset_name("2026.11.0", package).unwrap();
    assert!(name(Package::MacZip).starts_with("KChess-2026.11.0-mac-"));
    if x64 {
        assert_eq!(
            name(Package::WindowsInstaller),
            "KChess-2026.11.0-win-x64.exe"
        );
        assert_eq!(
            name(Package::AppImage),
            "KChess-2026.11.0-linux-x86_64.AppImage"
        );
        assert_eq!(name(Package::Deb), "KChess-2026.11.0-linux-amd64.deb");
    }
    let digest = "AB".repeat(32);
    let sums = format!(
        "{digest} *{}\n{}  other.zip\n",
        name(Package::Deb),
        "f".repeat(64)
    );
    assert_eq!(
        kchess_delta::sums::digest_of(&sums, &name(Package::Deb)),
        Some(digest.to_ascii_lowercase())
    );
    assert_eq!(kchess_delta::sums::digest_of(&sums, "missing.zip"), None);
}

struct Feed {
    server: kchess_testkit::Server,
}

impl Feed {
    fn url(&self) -> String {
        self.server.base().to_string()
    }
}

fn feed(version: &str, package: &[u8], sums: impl Fn(&str, &str) -> String) -> Feed {
    feed_signed(version, package, sums, |_| None)
}

fn feed_signed(
    version: &str,
    package: &[u8],
    sums: impl Fn(&str, &str) -> String,
    sign: impl Fn(&[u8]) -> Option<String>,
) -> Feed {
    let name = asset_name(version, Package::AppImage).unwrap();
    let digest: String = Sha256::digest(package)
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect();
    let sums = sums(&digest, &name).into_bytes();
    let signature = sign(&sums);
    let mut files = vec![
        (format!("/{name}"), package.to_vec()),
        ("/SHA256SUMS.txt".into(), sums),
    ];
    if let Some(signature) = &signature {
        files.push(("/SHA256SUMS.txt.sig".into(), signature.clone().into_bytes()));
    }
    let files = std::sync::Arc::new(std::sync::Mutex::new(files));
    let served = std::sync::Arc::clone(&files);
    let server = kchess_testkit::Server::start(move |request, out| {
        let files = served.lock().unwrap();
        match files.iter().find(|(file, _)| file == request.path()) {
            Some((_, body)) => kchess_testkit::respond(out, 200, "application/octet-stream", body),
            None => kchess_testkit::respond(out, 404, "text/plain", b""),
        }
    })
    .unwrap();
    let assets = server.base().to_string();
    let mut listed = vec![
        serde_json::json!({ "name": name, "browser_download_url": format!("{assets}/{name}"), "size": package.len() }),
        serde_json::json!({ "name": "SHA256SUMS.txt", "browser_download_url": format!("{assets}/SHA256SUMS.txt") }),
    ];
    if signature.is_some() {
        listed.push(serde_json::json!({ "name": "SHA256SUMS.txt.sig", "browser_download_url": format!("{assets}/SHA256SUMS.txt.sig") }));
    }
    let release = serde_json::json!({
        "tag_name": format!("v{version}"),
        "html_url": "https://example.invalid/release",
        "assets": listed,
    });
    files.lock().unwrap().push((
        "/repos/ketansingrole/KChess/releases/latest".into(),
        release.to_string().into_bytes(),
    ));
    Feed { server }
}

#[test]
fn old_kept_downloads_are_removed() {
    let _processes = processes();
    let root = scratch("prune");
    let kept = |version: &str| super::kept_folder(&root, version);
    for version in ["2026.10.1", "2026.11.0", "2026.12.0", "junk"] {
        std::fs::create_dir_all(kept(version)).unwrap();
    }
    let busy = std::fs::File::create(kept("2026.10.1").join(".lock")).unwrap();
    busy.lock().unwrap();
    std::fs::create_dir_all(kept("2026.10.2")).unwrap();
    let ready = kept("2026.10.2").join("KChess.AppImage");
    std::fs::write(&ready, "package").unwrap();
    let held = super::hold_kept(&kept("2026.10.2")).expect("held");
    let current = parse_version("2026.11.0");
    super::prune_kept(&root, |version| version.is_none() || version <= current);
    assert!(kept("2026.10.1").exists(), "still being downloaded");
    assert!(ready.exists(), "offered elsewhere");
    assert!(!kept("2026.11.0").exists() && !kept("junk").exists());
    assert!(kept("2026.12.0").exists());
    drop(busy);
    drop(held);
    super::prune_kept(&root, |version| version.is_none() || version <= current);
    assert!(!kept("2026.10.2").exists(), "no longer offered");

    super::clear_stopped(&root);
    assert!(kept("2026.12.0").exists());
    let _ = std::fs::remove_dir_all(&root);
}

#[tokio::test(start_paused = true)]
async fn a_request_that_may_pass_is_tried_again_after_the_backoff() {
    use super::download::{Answer, RESUME_AFTER, TRIES, retried};
    let started = tokio::time::Instant::now();
    let mut tried = Vec::new();
    let answer = retried("the check", || {
        tried.push(started.elapsed());
        let tries = tried.len();
        async move {
            if tries < TRIES as usize {
                Err(Answer::Retry(CoreError::new(
                    said::UPDATE_SERVER_UNREACHABLE,
                )))
            } else {
                Ok(tries)
            }
        }
    })
    .await;
    assert_eq!(answer, Ok(TRIES as usize));
    assert_eq!(
        tried,
        [
            std::time::Duration::ZERO,
            RESUME_AFTER,
            RESUME_AFTER + RESUME_AFTER * 2
        ]
    );
}

#[test]
fn a_partial_answer_says_where_it_starts() {
    use super::content_range;
    assert_eq!(content_range("bytes 100-199/1000"), Some((100, Some(1000))));
    assert_eq!(content_range("bytes 5-9/*"), Some((5, None)));
    assert_eq!(content_range("items 1-2/3"), None);
}

fn block_on<T: Send + 'static>(work: impl std::future::Future<Output = T> + Send + 'static) -> T {
    futures::executor::block_on(super::on_runtime(work)).unwrap()
}

async fn check_and_download_signed(
    feed: String,
    folder: PathBuf,
    key: Option<Vec<u8>>,
) -> Result<PathBuf, CoreError> {
    check_and_download_held(feed, folder, key)
        .await
        .map(|downloaded| downloaded.path)
}

async fn check_and_download_held(
    feed: String,
    folder: PathBuf,
    key: Option<Vec<u8>>,
) -> Result<super::Downloaded, CoreError> {
    let release: Release = latest(feed).await?;
    let version =
        offer(&release, "2026.10.12", Some(Package::AppImage)).expect("an update offered");
    let name = asset_name(&version, Package::AppImage).unwrap();
    let asset = release
        .assets
        .iter()
        .find(|asset| asset.name == name)
        .cloned()
        .unwrap();
    let (progress, _heard) = futures::channel::mpsc::unbounded();
    super::download_signed(release, asset, folder, progress, key).await
}

fn key_pair() -> ring::signature::Ed25519KeyPair {
    let random = ring::rand::SystemRandom::new();
    let pkcs8 = ring::signature::Ed25519KeyPair::generate_pkcs8(&random).unwrap();
    ring::signature::Ed25519KeyPair::from_pkcs8(pkcs8.as_ref()).unwrap()
}

fn base64(bytes: &[u8]) -> String {
    use base64::Engine as _;
    base64::engine::general_purpose::STANDARD.encode(bytes)
}

#[test]
fn an_update_needs_checksums_signed_by_the_release_key() {
    use ring::signature::KeyPair as _;
    let folder = scratch("signed");
    let package = b"the new KChess".to_vec();
    let release_key = key_pair();
    let public = release_key.public_key().as_ref().to_vec();
    let sums = |digest: &str, name: &str| format!("{digest}  {name}\n");

    let served = feed_signed("2026.11.0", &package, sums, |sums| {
        Some(base64(release_key.sign(sums).as_ref()))
    });
    let file = block_on(check_and_download_signed(
        served.url(),
        folder.join("ok"),
        Some(public.clone()),
    ))
    .unwrap();
    assert_eq!(std::fs::read(&file).unwrap(), package);

    let served = feed("2026.11.0", &package, sums);
    assert_eq!(
        block_on(check_and_download_signed(
            served.url(),
            folder.join("unsigned"),
            Some(public.clone())
        )),
        Err(CoreError::new(said::UPDATE_NOT_SIGNED_BY_KCHESS).with_detail("SHA256SUMS.txt.sig"))
    );

    let other_key = key_pair();
    let served = feed_signed("2026.11.0", &package, sums, |sums| {
        Some(base64(other_key.sign(sums).as_ref()))
    });
    assert_eq!(
        block_on(check_and_download_signed(
            served.url(),
            folder.join("forged"),
            Some(public.clone())
        )),
        Err(CoreError::new(said::UPDATE_NOT_SIGNED_BY_KCHESS)
            .with_detail("the checksums are signed by another key"))
    );
    assert!(!folder.join("forged").exists(), "nothing downloaded");

    let served = feed_signed("2026.11.0", &package, sums, |_| Some("not base64!".into()));
    assert_eq!(
        block_on(check_and_download_signed(
            served.url(),
            folder.join("garbled"),
            Some(public)
        )),
        Err(CoreError::new(said::UPDATE_NOT_SIGNED_BY_KCHESS)
            .with_detail("the checksum signature could not be read"))
    );
    let _ = std::fs::remove_dir_all(&folder);
}

#[test]
fn an_app_without_the_release_key_refuses_every_update() {
    let folder = scratch("keyless");
    let release_key = key_pair();
    let served = feed_signed(
        "2026.11.0",
        b"the new KChess",
        |digest, name| format!("{digest}  {name}\n"),
        |sums| Some(base64(release_key.sign(sums).as_ref())),
    );
    let target = folder.join("refused");
    assert_eq!(
        block_on(check_and_download_signed(
            served.url(),
            target.clone(),
            None
        )),
        Err(CoreError::new(said::UPDATE_KEY_MISSING))
    );
    assert!(!target.exists(), "nothing downloaded");
    let _ = std::fs::remove_dir_all(&folder);
}

#[test]
fn a_developer_id_update_must_be_signed_through_apple() {
    assert_eq!(
        super::developer_requirement("com.kchess.app", "TEAM123"),
        "=anchor apple generic and identifier \"com.kchess.app\" \
         and certificate leaf[subject.OU] = \"TEAM123\""
    );
}

fn noise(seed: u32, len: usize) -> Vec<u8> {
    let mut state = seed.max(1);
    (0..len)
        .map(|_| {
            state ^= state << 13;
            state ^= state >> 17;
            state ^= state << 5;
            state as u8
        })
        .collect()
}

fn patch_between(
    old: &kchess_delta::Tree,
    new: &kchess_delta::Tree,
    extras: &[(String, Vec<u8>)],
) -> Vec<u8> {
    let mut out = Vec::new();
    kchess_delta::build("2026.11.0", "2026.11.1", old, new, extras, &mut out).unwrap();
    out
}

fn file_node(data: &[u8], executable: bool) -> kchess_delta::Node {
    kchess_delta::Node::File {
        data: data.to_vec(),
        executable,
    }
}

#[test]
fn a_patch_is_staged_as_its_package_installs() {
    use super::patch::{Patch, rebuild};
    use kchess_delta::UPDATE_EXE;
    let root = scratch("patch-kinds");
    let app = noise(7, 50_000);
    let mut app_next = app.clone();
    app_next[100..105].copy_from_slice(b"newer");
    let mut old = kchess_delta::Tree::new();
    old.insert("bin/app", file_node(&app, true));
    old.insert("engine", file_node(&noise(8, 40_000), true));
    let mut new = old.clone();
    new.insert("bin/app", file_node(&app_next, true));
    new.insert("notes.txt", file_node(b"odd", false));
    let installed = root.join("installed");
    for (path, node) in old.iter() {
        if let kchess_delta::Node::File { data, .. } = node {
            std::fs::create_dir_all(installed.join(path).parent().unwrap()).unwrap();
            std::fs::write(installed.join(path), data).unwrap();
        }
    }
    let extras = vec![
        (
            "control.tar.gz".to_string(),
            b"the control archive".to_vec(),
        ),
        (
            kchess_delta::WINDOWS_INSTALLER.to_string(),
            b"MZ installer".to_vec(),
        ),
    ];
    let delta = root.join("update.delta");
    std::fs::write(&delta, patch_between(&old, &new, &extras)).unwrap();
    let staged = |package: Package, work: &str| {
        rebuild(
            &Patch {
                delta: &delta,
                package,
                install: &installed,
                root: &installed,
                current: "2026.11.0",
                version: "2026.11.1",
                deb: "KChess-2026.11.1-linux-amd64.deb",
            },
            &root.join(work),
        )
    };

    let bundle = staged(Package::MacZip, "mac").unwrap();
    assert!(bundle.ends_with("patched/KChess.app"));
    assert_eq!(std::fs::read(bundle.join("bin/app")).unwrap(), app_next);

    let installer = staged(Package::WindowsInstaller, "windows").unwrap();
    assert_eq!(installer.file_name().unwrap(), UPDATE_EXE);
    assert_eq!(std::fs::read(&installer).unwrap(), b"MZ installer");
    let beside = installer.with_file_name("files");
    assert_eq!(std::fs::read(beside.join("notes.txt")).unwrap(), b"odd");
    assert_eq!(
        std::fs::read(beside.join("engine")).unwrap(),
        noise(8, 40_000)
    );

    let deb = staged(Package::Deb, "deb").unwrap();
    assert!(deb.ends_with("KChess-2026.11.1-linux-amd64.deb"));
    let bytes = std::fs::read(&deb).unwrap();
    assert!(bytes.starts_with(
        b"!<arch>\ndebian-binary   0           0     0     100644  4         `\n2.0\n"
    ));
    let control_at = bytes
        .windows(14)
        .position(|w| w == b"control.tar.gz")
        .unwrap();
    assert!(bytes[control_at..].starts_with(
        b"control.tar.gz  0           0     0     100644  19        `\nthe control archive\n"
    ));
    let data_at = bytes.windows(8).position(|w| w == b"data.tar").unwrap() + 60;
    let mut archive = tar::Archive::new(&bytes[data_at..]);
    let listed: Vec<(String, u32, Vec<u8>)> = archive
        .entries()
        .unwrap()
        .map(|entry| {
            let mut entry = entry.unwrap();
            let path = entry.path().unwrap().to_string_lossy().to_string();
            let mode = entry.header().mode().unwrap();
            let mut data = Vec::new();
            entry.read_to_end(&mut data).unwrap();
            (path, mode, data)
        })
        .collect();
    let names: Vec<(&str, u32)> = listed
        .iter()
        .map(|(path, mode, _)| (path.as_str(), *mode))
        .collect();
    assert_eq!(
        names,
        [
            ("bin/", 0o755),
            ("bin/app", 0o755),
            ("engine", 0o755),
            ("notes.txt", 0o644)
        ]
    );
    assert_eq!(listed[1].2, app_next);
    assert!(
        !deb.with_extension("data.tar").exists(),
        "the data archive is in the .deb"
    );

    let appimage = root.join("appimage.delta");
    let mut one = kchess_delta::Tree::new();
    one.insert(kchess_delta::APPIMAGE, file_node(&app, true));
    let mut next = kchess_delta::Tree::new();
    next.insert(kchess_delta::APPIMAGE, file_node(&app_next, true));
    std::fs::write(&appimage, patch_between(&one, &next, &[])).unwrap();
    let image = rebuild(
        &Patch {
            delta: &appimage,
            package: Package::AppImage,
            install: &installed.join("bin/app"),
            root: Path::new("/"),
            current: "2026.11.0",
            version: "2026.11.1",
            deb: "",
        },
        &root.join("appimage"),
    )
    .unwrap();
    assert_eq!(std::fs::read(&image).unwrap(), app_next);

    let refused = rebuild(
        &Patch {
            delta: &delta,
            package: Package::MacZip,
            install: &installed,
            root: &installed,
            current: "2026.10.9",
            version: "2026.11.1",
            deb: "",
        },
        &root.join("other"),
    );
    assert_eq!(
        refused,
        Err(CoreError::new(said::UPDATE_PATCH_UNUSABLE)
            .with_detail("it is from 2026.11.0 to 2026.11.1, not 2026.10.9 to 2026.11.1"))
    );
    let _ = std::fs::remove_dir_all(&root);
}

mod tools;
