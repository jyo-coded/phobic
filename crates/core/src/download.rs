//! Resumable, verified downloads. A file is only moved into place after its SHA-256 matches.

use std::path::{Path, PathBuf};

use anyhow::{bail, Context, Result};
use futures_util::StreamExt;
use sha2::{Digest, Sha256};
use tokio::io::AsyncWriteExt;

/// Progress callback: (bytes done, bytes total if known).
pub type Progress<'a> = &'a (dyn Fn(u64, Option<u64>) + Send + Sync);

pub async fn sha256_file(path: &Path) -> Result<String> {
    let path = path.to_path_buf();
    tokio::task::spawn_blocking(move || -> Result<String> {
        use std::io::Read;
        let mut f = std::fs::File::open(&path)?;
        let mut h = Sha256::new();
        let mut buf = vec![0u8; 1 << 20];
        loop {
            let n = f.read(&mut buf)?;
            if n == 0 {
                break;
            }
            h.update(&buf[..n]);
        }
        Ok(hex::encode(h.finalize()))
    })
    .await?
}

/// Downloads `url` to `dest`, resuming a previous `.part` file, and checks the SHA-256 before the final rename.
pub async fn fetch(url: &str, dest: &Path, sha256: &str, progress: Progress<'_>) -> Result<PathBuf> {
    if dest.exists() && sha256_file(dest).await?.eq_ignore_ascii_case(sha256) {
        return Ok(dest.to_path_buf());
    }
    if let Some(dir) = dest.parent() {
        tokio::fs::create_dir_all(dir).await?;
    }
    let part = dest.with_extension(format!("{}.part", dest.extension().and_then(|e| e.to_str()).unwrap_or("")));
    let mut have = tokio::fs::metadata(&part).await.map(|m| m.len()).unwrap_or(0);

    let client = reqwest::Client::builder().user_agent("local-coding-agent/0.1").build()?;
    let mut req = client.get(url);
    if have > 0 {
        req = req.header(reqwest::header::RANGE, format!("bytes={have}-"));
    }
    let resp = req.send().await.with_context(|| format!("could not reach {url}"))?;
    let status = resp.status();
    if !(status.is_success() || status.as_u16() == 206) {
        bail!("download failed: {} returned {}", url, status);
    }
    if have > 0 && status.as_u16() != 206 {
        have = 0; // the server ignored the range: start over
    }
    let total = resp.content_length().map(|n| n + have);
    let mut file = tokio::fs::OpenOptions::new()
        .create(true)
        .write(true)
        .append(have > 0)
        .truncate(have == 0)
        .open(&part)
        .await?;
    let mut stream = resp.bytes_stream();
    let mut done = have;
    while let Some(chunk) = stream.next().await {
        let chunk = chunk.context("connection dropped during download; run it again to resume")?;
        file.write_all(&chunk).await?;
        done += chunk.len() as u64;
        progress(done, total);
    }
    file.flush().await?;
    drop(file);

    let got = sha256_file(&part).await?;
    if !got.eq_ignore_ascii_case(sha256) {
        let _ = tokio::fs::remove_file(&part).await;
        bail!("the downloaded file is not the expected one (SHA-256 {got}); it was deleted");
    }
    tokio::fs::rename(&part, dest).await?;
    Ok(dest.to_path_buf())
}
