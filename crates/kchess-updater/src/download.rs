use super::*;

pub(crate) fn causes(error: &dyn std::error::Error) -> String {
    let mut line = error.to_string();
    let mut source = error.source();
    while let Some(cause) = source {
        line.push_str(&format!(": {cause}"));
        source = cause.source();
    }
    line
}

pub(crate) fn failed(message: &'static str) -> impl FnOnce(reqwest::Error) -> String {
    move |error| {
        log::write(
            Level::Warn,
            "updates",
            &format!("{message}: {}", causes(&error)),
        );
        message.to_string()
    }
}

pub fn on_runtime<T: Send + 'static>(
    work: impl Future<Output = T> + Send + 'static,
) -> futures::channel::oneshot::Receiver<T> {
    let (done, result) = futures::channel::oneshot::channel();
    std::thread::spawn(move || {
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build();
        if let Ok(runtime) = runtime {
            let _ = done.send(runtime.block_on(work));
        }
    });
    result
}

pub(crate) fn http() -> Result<reqwest::Client, String> {
    kchess_host::http::client()
        .user_agent(kchess_contracts::USER_AGENT)
        .connect_timeout(Duration::from_secs(20))
        .read_timeout(IDLE)
        .no_gzip()
        .build()
        .map_err(|cause| cause.to_string())
}

pub(crate) const TRIES: u32 = 3;

pub(crate) enum Answer {
    Fail(String),
    Retry(String),
}

pub(crate) async fn retried<T, F: Future<Output = Result<T, Answer>>>(
    what: &str,
    mut request: impl FnMut() -> F,
) -> Result<T, String> {
    let mut tries = 1;
    loop {
        match request().await {
            Ok(answer) => return Ok(answer),
            Err(Answer::Fail(cause)) => return Err(cause),
            Err(Answer::Retry(cause)) if tries < TRIES => {
                log(&format!("{what}: {cause}, trying again ({tries}/{TRIES})"));
                tokio::time::sleep(backoff(tries)).await;
                tries += 1;
            }
            Err(Answer::Retry(cause)) => return Err(cause),
        }
    }
}

pub(crate) fn answered(
    response: Result<reqwest::Response, reqwest::Error>,
    failure: &'static str,
    refused: impl FnOnce(reqwest::StatusCode) -> String,
) -> Result<reqwest::Response, Answer> {
    let response = response.map_err(failed(failure)).map_err(Answer::Retry)?;
    let status = response.status();
    if status.is_success() {
        return Ok(response);
    }
    log(&format!("{failure}: the server answered {status}"));
    let cause = refused(status);
    if status.is_server_error() || status == reqwest::StatusCode::TOO_MANY_REQUESTS {
        Err(Answer::Retry(cause))
    } else {
        Err(Answer::Fail(cause))
    }
}

pub async fn latest(feed: String) -> Result<Release, String> {
    let url = format!("{feed}/repos/{REPOSITORY}/releases/latest");
    let client = http()?;
    retried("check", || async {
        let response = client
            .get(&url)
            .header("Accept", "application/vnd.github+json")
            .timeout(Duration::from_secs(30))
            .send()
            .await;
        answered(response, "Could not reach the update server", |status| {
            format!("The update server answered {status}.")
        })?
        .json::<Release>()
        .await
        .map_err(failed("The update server's answer could not be read"))
        .map_err(Answer::Retry)
    })
    .await
}

pub async fn recent(feed: String) -> Result<Vec<Release>, String> {
    let url = format!("{feed}/repos/{REPOSITORY}/releases?per_page={RECENT}");
    let client = http()?;
    retried("notes", || async {
        let response = client
            .get(&url)
            .header("Accept", "application/vnd.github+json")
            .timeout(Duration::from_secs(30))
            .send()
            .await;
        answered(response, "Could not reach the update server", |status| {
            format!("The update server answered {status}.")
        })?
        .json::<Vec<Release>>()
        .await
        .map_err(failed("The update server's answer could not be read"))
        .map_err(Answer::Retry)
    })
    .await
}

pub(crate) const RECENT: usize = 10;

pub(crate) const RESUMES: u32 = 4;
pub(crate) const RESUME_AFTER: Duration = Duration::from_secs(2);

pub(crate) fn backoff(attempt: u32) -> Duration {
    RESUME_AFTER * 2u32.pow(attempt.saturating_sub(1))
}

pub(crate) const PROGRESS_STEP: u64 = 1 << 20;

pub(crate) struct Part {
    pub(crate) file: std::io::BufWriter<std::fs::File>,
    pub(crate) hasher: Sha256,
    pub(crate) received: u64,
    pub(crate) total: u64,
    pub(crate) reported: u64,
}

impl Part {
    pub(crate) fn open(path: &Path, total: u64) -> std::io::Result<Part> {
        use std::io::{Read as _, Seek as _};
        let mut file = std::fs::File::options()
            .create(true)
            .truncate(false)
            .read(true)
            .write(true)
            .open(path)?;
        let mut hasher = Sha256::new();
        let mut received = 0u64;
        let mut buffer = vec![0u8; 1 << 20];
        loop {
            let read = file.read(&mut buffer)?;
            if read == 0 {
                break;
            }
            hasher.update(&buffer[..read]);
            received += read as u64;
        }
        file.seek(std::io::SeekFrom::End(0))?;
        Ok(Part {
            file: std::io::BufWriter::with_capacity(1 << 20, file),
            hasher,
            received,
            total,
            reported: 0,
        })
    }

    pub(crate) fn restart(&mut self) -> std::io::Result<()> {
        use std::io::{Seek as _, Write as _};
        self.file.flush()?;
        self.file.get_mut().set_len(0)?;
        self.file.get_mut().seek(std::io::SeekFrom::Start(0))?;
        self.hasher = Sha256::new();
        self.received = 0;
        self.reported = 0;
        Ok(())
    }

    pub(crate) fn write(&mut self, chunk: &[u8]) -> std::io::Result<()> {
        std::io::Write::write_all(&mut self.file, chunk)?;
        self.hasher.update(chunk);
        self.received += chunk.len() as u64;
        Ok(())
    }

    pub(crate) fn report(
        &mut self,
        progress: &futures::channel::mpsc::UnboundedSender<(u64, u64)>,
    ) {
        if self.received - self.reported >= PROGRESS_STEP || self.received >= self.total {
            self.reported = self.received;
            let _ = progress.unbounded_send((self.received, self.total));
        }
    }

    pub(crate) fn finish(&mut self) -> std::io::Result<String> {
        std::io::Write::flush(&mut self.file)?;
        Ok(kchess_delta::hex(&self.hasher.clone().finalize()))
    }
}

pub(crate) enum Stop {
    Fail(String),
    Dropped(String),
}

pub(crate) fn content_range(value: &str) -> Option<(u64, Option<u64>)> {
    let (range, total) = value.trim().strip_prefix("bytes ")?.split_once('/')?;
    let first = range.split_once('-')?.0.trim().parse().ok()?;
    Some((first, total.trim().parse().ok()))
}

pub(crate) async fn receive(
    client: &reqwest::Client,
    url: &str,
    part: &mut Part,
    progress: &futures::channel::mpsc::UnboundedSender<(u64, u64)>,
) -> Result<(), Stop> {
    let io = |cause: std::io::Error| Stop::Fail(cause.to_string());
    let mut request = client.get(url);
    if part.received > 0 {
        request = request.header(reqwest::header::RANGE, format!("bytes={}-", part.received));
    }
    let response = request
        .send()
        .await
        .map_err(failed("Could not download the update"))
        .map_err(Stop::Dropped)?;
    let status = response.status();
    if status == reqwest::StatusCode::RANGE_NOT_SATISFIABLE {
        part.restart().map_err(io)?;
        return Err(Stop::Dropped("The download stopped".into()));
    }
    if status.is_server_error() {
        log(&format!("download answered {status}"));
        return Err(Stop::Dropped("Could not download the update".into()));
    }
    if !status.is_success() {
        log(&format!("download answered {status}"));
        return Err(Stop::Fail("Could not download the update".into()));
    }
    let resumed = status == reqwest::StatusCode::PARTIAL_CONTENT
        && response
            .headers()
            .get(reqwest::header::CONTENT_RANGE)
            .and_then(|value| value.to_str().ok())
            .and_then(content_range)
            .is_some_and(|(first, total)| {
                if let Some(total) = total {
                    part.total = total;
                }
                first == part.received
            });
    if !resumed {
        if part.received > 0 {
            part.restart().map_err(io)?;
        }
        part.total = response.content_length().unwrap_or(part.total);
    }
    let mut body = response.bytes_stream();
    while let Some(chunk) = body.next().await {
        let chunk = chunk
            .map_err(failed("The download stopped"))
            .map_err(Stop::Dropped)?;
        part.write(&chunk).map_err(io)?;
        part.report(progress);
    }
    if part.total > 0 && part.received < part.total {
        return Err(Stop::Dropped("The download stopped".into()));
    }
    Ok(())
}

pub(crate) async fn receive_all(
    client: &reqwest::Client,
    url: &str,
    part: &mut Part,
    progress: &futures::channel::mpsc::UnboundedSender<(u64, u64)>,
) -> Result<String, String> {
    let mut resumes = 0;
    loop {
        match receive(client, url, part, progress).await {
            Ok(()) => break,
            Err(Stop::Fail(cause)) => return Err(cause),
            Err(Stop::Dropped(cause)) if resumes < RESUMES => {
                resumes += 1;
                log(&format!(
                    "{cause} at {} of {} bytes, resuming ({resumes}/{RESUMES})",
                    part.received, part.total
                ));
                tokio::time::sleep(backoff(resumes)).await;
            }
            Err(Stop::Dropped(cause)) => return Err(cause),
        }
    }
    part.finish().map_err(|cause| cause.to_string())
}

pub(crate) const KEPT: &str = ".kept";

pub fn kept_folder(root: &Path, version: &str) -> PathBuf {
    root.join(KEPT).join(version)
}

const STAGED: &str = ".staged";

pub struct Downloaded {
    pub path: PathBuf,
    pub hold: Option<std::fs::File>,
}

pub(crate) fn hold_kept(folder: &Path) -> Option<std::fs::File> {
    let hold = std::fs::File::options()
        .create(true)
        .write(true)
        .truncate(false)
        .open(folder.join(STAGED))
        .warn_on_err()?;
    hold.lock_shared().warn_on_err()?;
    Some(hold)
}

pub fn prune_kept(root: &Path, stale: impl Fn(Option<Version>) -> bool) {
    let Ok(entries) = std::fs::read_dir(root.join(KEPT)) else {
        return;
    };
    for entry in entries.filter_map(Result::ok) {
        let name = entry.file_name().to_string_lossy().to_string();
        if !stale(parse_version(&name)) {
            continue;
        }
        let path = entry.path();
        let busy = [".lock", STAGED].iter().any(|name| {
            std::fs::File::options()
                .write(true)
                .open(path.join(name))
                .is_ok_and(|lock| lock.try_lock().is_err())
        });
        if !busy {
            std::fs::remove_dir_all(&path).ok_if_missing().warn_on_err();
        }
    }
}

pub(crate) async fn small_file(
    client: &reqwest::Client,
    release: &Release,
    name: &str,
    missing: &'static str,
    failure: &'static str,
) -> Result<String, String> {
    let entry = release
        .assets
        .iter()
        .find(|entry| entry.name == name)
        .ok_or(missing)?;
    retried(name, || async {
        let response = client
            .get(&entry.browser_download_url)
            .timeout(Duration::from_secs(60))
            .send()
            .await;
        answered(response, failure, |_| failure.to_string())?
            .text()
            .await
            .map_err(failed(failure))
            .map_err(Answer::Retry)
    })
    .await
}

const NO_RELEASE_KEY: &str = "This KChess has no release key to check the update with";

pub(crate) async fn download_signed(
    release: Release,
    asset: Asset,
    folder: PathBuf,
    progress: futures::channel::mpsc::UnboundedSender<(u64, u64)>,
    key: Option<Vec<u8>>,
) -> Result<Downloaded, String> {
    let key = key.ok_or(NO_RELEASE_KEY)?;
    let client = http()?;
    let sums = small_file(
        &client,
        &release,
        sums::FILE,
        "The release lists no checksums",
        "Could not download the checksums",
    )
    .await?;
    let signature = small_file(
        &client,
        &release,
        sums::SIGNATURE,
        "The release's checksums are not signed",
        "Could not download the checksum signature",
    )
    .await?;
    sums_signed_by(&key, sums.as_bytes(), &signature)?;
    let expected = sums::digest_of(&sums, &asset.name)
        .ok_or("The release lists no checksum for this package")?;
    let fail = |cause: std::io::Error| cause.to_string();
    std::fs::create_dir_all(&folder).map_err(fail)?;
    let lock = std::fs::File::options()
        .create(true)
        .truncate(false)
        .write(true)
        .open(folder.join(".lock"))
        .map_err(fail)?;
    lock.lock().map_err(fail)?;
    let file_path = folder.join(&asset.name);
    if kchess_delta::file_digest(&file_path).is_ok_and(|digest| digest == expected) {
        log(&format!("{} was already downloaded", asset.name));
        let size = std::fs::metadata(&file_path).map_or(asset.size, |meta| meta.len());
        let _ = progress.unbounded_send((size, size));
        let hold = hold_kept(&folder);
        return Ok(Downloaded {
            path: file_path,
            hold,
        });
    }
    std::fs::remove_file(&file_path)
        .ok_if_missing()
        .warn_on_err();
    let part_path = folder.join(format!("{}.part", asset.name));
    let mut part = Part::open(&part_path, asset.size).map_err(fail)?;
    let carried = part.received;
    if carried > 0 {
        log(&format!(
            "carrying on from {carried} bytes of {}",
            asset.name
        ));
    }
    let url = &asset.browser_download_url;
    let mut digest = receive_all(&client, url, &mut part, &progress).await;
    if carried > 0 && digest.as_ref().is_ok_and(|digest| *digest != expected) {
        log("the kept part did not match; downloading it again");
        part.restart().map_err(fail)?;
        digest = receive_all(&client, url, &mut part, &progress).await;
    }
    let digest = digest?;
    drop(part);
    if digest != expected {
        std::fs::remove_file(&part_path)
            .ok_if_missing()
            .warn_on_err();
        return Err("The downloaded update did not match its checksum".into());
    }
    std::fs::rename(&part_path, &file_path).map_err(fail)?;
    let hold = hold_kept(&folder);
    drop(lock);
    Ok(Downloaded {
        path: file_path,
        hold,
    })
}

#[allow(
    clippy::disallowed_methods,
    reason = "the updater's own thread runs it (`on_runtime`); allowed, not expected, since some platforms' builds have no such call"
)]
pub(crate) fn unpack(tools: &Tools, archive: &Path, folder: &Path) -> Result<PathBuf, String> {
    let unpacked = folder.join("app");
    std::fs::remove_dir_all(&unpacked)
        .ok_if_missing()
        .warn_on_err();
    std::fs::create_dir_all(&unpacked).map_err(|cause| cause.to_string())?;
    let status = Command::new(&tools.ditto)
        .args(["-x", "-k"])
        .arg(archive)
        .arg(&unpacked)
        .status();
    if !status.is_ok_and(|status| status.success()) {
        return Err("The update could not be unpacked".into());
    }
    std::fs::read_dir(&unpacked)
        .map_err(|cause| cause.to_string())?
        .filter_map(Result::ok)
        .map(|entry| entry.path())
        .find(|path| path.extension().is_some_and(|ext| ext == "app"))
        .ok_or_else(|| "The update holds no app".into())
}

#[allow(clippy::too_many_arguments)]
pub(crate) async fn fetch(
    release: Release,
    asset: Asset,
    package: Package,
    install: Option<Install>,
    folder: PathBuf,
    work: PathBuf,
    progress: futures::channel::mpsc::UnboundedSender<(u64, u64)>,
    key: Option<Vec<u8>>,
) -> Result<Downloaded, String> {
    let tools = Tools::system();
    let file = download_signed(release, asset, folder, progress, key).await?;
    let staged = match package {
        Package::MacZip => Downloaded {
            path: unpack(&tools, &file.path, &work)?,
            hold: None,
        },
        _ => file,
    };
    if let Some(install) = install {
        signed_as_running(&tools, package, &install, &staged.path)?;
    }
    Ok(staged)
}

pub(crate) fn patch_asset(release: &Release, package: Package, current: &str) -> Option<Asset> {
    let version = release.tag_name.trim_start_matches('v');
    let name = asset_name(version, package)?;
    let whole = release.assets.iter().find(|asset| asset.name == name)?;
    let patch = patch::asset_name(&name, current)?;
    release
        .assets
        .iter()
        .find(|asset| asset.name == patch && (whole.size == 0 || asset.size < whole.size))
        .cloned()
}

#[allow(clippy::too_many_arguments)]
pub async fn fetch_update(
    release: Release,
    asset: Asset,
    package: Package,
    install: Option<Install>,
    current: String,
    folder: PathBuf,
    work: PathBuf,
    progress: futures::channel::mpsc::UnboundedSender<(u64, u64)>,
    key: Option<Vec<u8>>,
) -> Result<Downloaded, String> {
    let patch = install
        .clone()
        .and_then(|install| Some((install, patch_asset(&release, package, &current)?)));
    if let Some((installed, delta)) = patch {
        let patched = fetch_patch(
            release.clone(),
            delta,
            package,
            installed,
            current,
            folder.clone(),
            work.clone(),
            progress.clone(),
            key.clone(),
        )
        .await;
        match patched {
            Ok(staged) => {
                return Ok(Downloaded {
                    path: staged,
                    hold: None,
                });
            }
            Err(cause) => log(&format!(
                "patch failed: {cause}; downloading the whole package"
            )),
        }
    }
    fetch(
        release, asset, package, install, folder, work, progress, key,
    )
    .await
}

pub(crate) fn while_held<T>(downloaded: Downloaded, use_file: impl FnOnce(&Path) -> T) -> T {
    let answer = use_file(&downloaded.path);
    drop(downloaded);
    answer
}

#[allow(clippy::too_many_arguments)]
pub(crate) async fn fetch_patch(
    release: Release,
    delta: Asset,
    package: Package,
    install: Install,
    current: String,
    folder: PathBuf,
    work: PathBuf,
    progress: futures::channel::mpsc::UnboundedSender<(u64, u64)>,
    key: Option<Vec<u8>>,
) -> Result<PathBuf, String> {
    let version = release.tag_name.trim_start_matches('v').to_string();
    let deb = asset_name(&version, package).unwrap_or_default();
    let downloaded = download_signed(release, delta, folder, progress, key).await?;
    let staged = while_held(downloaded, |file| {
        patch::rebuild(
            &patch::Patch {
                delta: file,
                package,
                install: &install.path,
                root: Path::new("/"),
                current: &current,
                version: &version,
                deb: &deb,
            },
            &work,
        )
    })?;
    signed_as_running(&Tools::system(), package, &install, &staged)?;
    Ok(staged)
}

pub fn downloads_root() -> Result<PathBuf, String> {
    let cache = dirs::cache_dir().ok_or("KChess has no folder to download updates to")?;
    downloads_in(&cache)
}

pub(crate) fn downloads_in(cache: &Path) -> Result<PathBuf, String> {
    std::fs::create_dir_all(cache).map_err(|cause| cause.to_string())?;
    let parent = cache.join("kchess-update");
    private_dir(&parent, cache)?;
    let root = parent.join(PREFIX);
    private_dir(&root, cache)?;
    Ok(root)
}

pub(crate) fn private_dir(dir: &Path, owner: &Path) -> Result<(), String> {
    let refused = || format!("The update folder {} is not private", dir.display());
    match std::fs::create_dir(dir) {
        Ok(()) => {}
        Err(cause) if cause.kind() == std::io::ErrorKind::AlreadyExists => {}
        Err(cause) => return Err(cause.to_string()),
    }
    let found = std::fs::symlink_metadata(dir).map_err(|cause| cause.to_string())?;
    if !found.is_dir() {
        return Err(refused());
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::{MetadataExt as _, PermissionsExt as _};
        let user = std::fs::metadata(owner)
            .map_err(|cause| cause.to_string())?
            .uid();
        if found.uid() != user {
            return Err(refused());
        }
        std::fs::set_permissions(dir, std::fs::Permissions::from_mode(0o700))
            .map_err(|cause| cause.to_string())?;
    }
    #[cfg(not(unix))]
    let _ = owner;
    Ok(())
}

pub struct Workspace {
    pub path: PathBuf,
    pub(crate) _held: std::fs::File,
}

impl Workspace {
    pub fn open(root: &Path) -> Result<Self, String> {
        let fail = |cause: std::io::Error| cause.to_string();
        let guard = std::fs::File::options()
            .create(true)
            .truncate(false)
            .write(true)
            .open(root.join(".lock"))
            .map_err(fail)?;
        guard.lock().map_err(fail)?;
        clear_stopped(root);
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|elapsed| elapsed.as_nanos())
            .unwrap_or_default();
        let name = format!("{}-{nanos}", std::process::id());
        let held = std::fs::File::create_new(root.join(format!("{name}.lock"))).map_err(fail)?;
        held.try_lock().map_err(|cause| cause.to_string())?;
        let path = root.join(name);
        std::fs::create_dir(&path).map_err(fail)?;
        Ok(Self { path, _held: held })
    }
}
