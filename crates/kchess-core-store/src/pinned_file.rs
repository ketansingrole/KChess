use std::path::Path;

use sha2::{Digest as _, Sha256};
use tokio::io::AsyncWriteExt as _;
use tokio_util::sync::CancellationToken;

use crate::download;
use kchess_contracts::error::{CoreError, Result};
use kchess_contracts::said::Said;

pub struct PinnedFile<'a> {
    pub name: &'a str,
    pub url: &'a str,
    pub bytes: u64,
    pub sha256: &'a str,
}

pub struct Words {
    pub download: download::Wording,
    pub not_saved: Said,
    pub not_kept: Said,
    pub mismatch: Said,
}

pub struct Fetching<'a> {
    pub client: &'a crate::net::Http,
    pub usage: download::Usage<'a>,
    pub token: &'a CancellationToken,
    pub words: &'static Words,
}

pub async fn present(directory: &Path, file: &PinnedFile<'_>) -> bool {
    tokio::fs::metadata(directory.join(file.name))
        .await
        .is_ok_and(|meta| meta.is_file() && meta.len() == file.bytes)
}

pub async fn fetch(
    fetching: Fetching<'_>,
    file: &PinnedFile<'_>,
    directory: &Path,
    tell: &(impl Fn(u64) + Sync),
) -> Result<()> {
    let words = fetching.words;
    let part = directory.join(format!("{}.part", file.name));
    write(fetching, file, &part, tell).await?;
    tokio::fs::rename(&part, directory.join(file.name))
        .await
        .map_err(|cause| CoreError::caused_by(words.not_kept.clone(), cause))
}

async fn write(
    fetching: Fetching<'_>,
    file: &PinnedFile<'_>,
    part: &Path,
    tell: &(impl Fn(u64) + Sync),
) -> Result<()> {
    let Fetching {
        client,
        usage,
        token,
        words,
    } = fetching;
    let limits = download::Limits {
        max_bytes: file.bytes,
        deadline: None,
    };
    let mut body = download::open(
        client,
        || client.get(file.url),
        limits,
        token,
        usage,
        &words.download,
    )
    .await?;
    let not_saved = |cause| CoreError::caused_by(words.not_saved.clone(), cause);
    let mut out = tokio::fs::File::create(part).await.map_err(not_saved)?;
    let mut hash = Sha256::new();
    while let Some(chunk) = body.next().await? {
        hash.update(&chunk);
        out.write_all(&chunk).await.map_err(not_saved)?;
        tell(chunk.len() as u64);
    }
    out.flush().await.map_err(not_saved)?;
    if body.received() != file.bytes || kchess_delta::hex(&hash.finalize()) != file.sha256 {
        return Err(CoreError::new(words.mismatch.clone()));
    }
    Ok(())
}
