//! Downloads a model file with resume and a SHA-256 check.
//!
//! The file is written to `<name>.part` and renamed only after it is complete
//! and, when Hugging Face publishes a hash for it, after the hash matches.

use futures_util::StreamExt;
use sha2::{Digest, Sha256};
use std::{
    fs,
    io::{Read, Write},
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant},
};

#[derive(Debug, Clone, Copy)]
pub struct Progress {
    pub downloaded: u64,
    pub total: u64,
    pub seconds_left: Option<f64>,
}

pub enum Outcome {
    Done(PathBuf),
    Paused,
}

/// Size and SHA-256 that Hugging Face reports for a file, read from the
/// redirect response so no bytes are downloaded.
async fn remote_info(url: &str) -> Result<(Option<u64>, Option<String>), String> {
    let client = reqwest::Client::builder()
        .redirect(reqwest::redirect::Policy::none())
        .build()
        .map_err(|e| e.to_string())?;
    let resp = client
        .head(url)
        .timeout(Duration::from_secs(20))
        .send()
        .await
        .map_err(|e| format!("couldn't reach Hugging Face: {e}"))?;
    let header = |name: &str| {
        resp.headers()
            .get(name)
            .and_then(|v| v.to_str().ok())
            .map(|v| v.trim_matches('"').to_string())
    };
    let size = header("x-linked-size")
        .or_else(|| header("content-length"))
        .and_then(|s| s.parse().ok());
    let sha = header("x-linked-etag")
        .filter(|s| s.len() == 64 && s.chars().all(|c| c.is_ascii_hexdigit()));
    Ok((size, sha))
}

pub async fn download(
    url: &str,
    dest: &Path,
    cancel: Arc<AtomicBool>,
    mut on_progress: impl FnMut(Progress),
) -> Result<Outcome, String> {
    let (size_hint, expected_sha) = remote_info(url).await?;
    let part = dest.with_extension("gguf.part");
    if let Some(dir) = dest.parent() {
        fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    }
    let mut have = fs::metadata(&part).map(|m| m.len()).unwrap_or(0);

    let client = reqwest::Client::new();
    let mut req = client.get(url);
    if have > 0 {
        req = req.header(reqwest::header::RANGE, format!("bytes={have}-"));
    }
    let resp = req
        .send()
        .await
        .map_err(|e| format!("couldn't start the download: {e}"))?;
    let status = resp.status();
    if status == reqwest::StatusCode::RANGE_NOT_SATISFIABLE {
        // The part file is already complete.
    } else if !status.is_success() {
        return Err(format!("the download failed ({status})"));
    } else if have > 0 && status != reqwest::StatusCode::PARTIAL_CONTENT {
        // The server ignored the range, so start over.
        have = 0;
    }
    let total = size_hint
        .or_else(|| resp.content_length().map(|l| l + have))
        .unwrap_or(0);

    let mut file = fs::OpenOptions::new()
        .create(true)
        .write(true)
        .append(have > 0)
        .truncate(have == 0)
        .open(&part)
        .map_err(|e| e.to_string())?;

    if status != reqwest::StatusCode::RANGE_NOT_SATISFIABLE {
        let mut stream = resp.bytes_stream();
        let started = Instant::now();
        let start_bytes = have;
        let mut last = Instant::now() - Duration::from_secs(1);
        while let Some(chunk) = stream.next().await {
            if cancel.load(Ordering::Relaxed) {
                file.flush().map_err(|e| e.to_string())?;
                return Ok(Outcome::Paused);
            }
            let chunk = chunk.map_err(|e| format!("the connection dropped: {e}"))?;
            file.write_all(&chunk).map_err(|e| e.to_string())?;
            have += chunk.len() as u64;
            if last.elapsed() >= Duration::from_millis(250) {
                last = Instant::now();
                let rate = (have - start_bytes) as f64 / started.elapsed().as_secs_f64().max(0.1);
                on_progress(Progress {
                    downloaded: have,
                    total,
                    seconds_left: (rate > 0.0 && total > have)
                        .then(|| (total - have) as f64 / rate),
                });
            }
        }
        file.flush().map_err(|e| e.to_string())?;
    }
    drop(file);

    if let Some(expected) = expected_sha {
        let part_for_hash = part.clone();
        let actual = tokio::task::spawn_blocking(move || sha256_file(&part_for_hash))
            .await
            .map_err(|e| e.to_string())?
            .map_err(|e| e.to_string())?;
        if !actual.eq_ignore_ascii_case(&expected) {
            let _ = fs::remove_file(&part);
            return Err("The download was damaged. Try again to download it fresh.".into());
        }
    }
    fs::rename(&part, dest).map_err(|e| e.to_string())?;
    Ok(Outcome::Done(dest.to_path_buf()))
}

fn sha256_file(path: &Path) -> std::io::Result<String> {
    let mut f = fs::File::open(path)?;
    let mut hasher = Sha256::new();
    let mut buf = vec![0u8; 1 << 20];
    loop {
        let n = f.read(&mut buf)?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
    }
    Ok(hasher
        .finalize()
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hashes_files() {
        let p = std::env::temp_dir().join(format!("tidy-hash-{}", std::process::id()));
        fs::write(&p, b"abc").unwrap();
        let h = sha256_file(&p).unwrap();
        fs::remove_file(&p).unwrap();
        assert_eq!(
            h,
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
    }
}
