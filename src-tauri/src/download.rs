//! Downloads a model file with resume and a SHA-256 check.
//!
//! The file is written to `<name>.part` and renamed only after its hash matches
//! the one built into TidyAI. A dropped connection is retried from where it stopped.

use crate::models::CatalogModel;
use futures_util::StreamExt;
use sha2::{Digest, Sha256};
use std::{
    fs,
    io::{Read, Seek, SeekFrom, Write},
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

/// How long to wait before each retry. Progress starts the list again.
const RETRY_AFTER: [u64; 5] = [1, 3, 10, 20, 30];

/// Where a model is kept until it is complete.
pub fn part_file(dest: &Path) -> PathBuf {
    dest.with_extension("gguf.part")
}

pub async fn download(
    model: &CatalogModel,
    dest: &Path,
    cancel: Arc<AtomicBool>,
    mut on_progress: impl FnMut(Progress),
) -> Result<Outcome, String> {
    let part = part_file(dest);
    if let Some(dir) = dest.parent() {
        fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    }
    let client = reqwest::Client::builder()
        .connect_timeout(Duration::from_secs(20))
        .read_timeout(Duration::from_secs(30))
        .build()
        .map_err(|e| e.to_string())?;

    let mut failures = 0;
    loop {
        let before = size_of(&part);
        match fetch(&client, model, &part, &cancel, &mut on_progress).await {
            Ok(true) => break,
            Ok(false) => return Ok(Outcome::Paused),
            Err(Failure::Final(e)) => return Err(e),
            Err(Failure::Retry(e)) => {
                if size_of(&part) > before {
                    failures = 0;
                }
                let Some(wait) = RETRY_AFTER.get(failures) else {
                    return Err(format!(
                        "The download stopped: {e}. Try again to continue it."
                    ));
                };
                failures += 1;
                for _ in 0..wait * 5 {
                    if cancel.load(Ordering::Relaxed) {
                        return Ok(Outcome::Paused);
                    }
                    tokio::time::sleep(Duration::from_millis(200)).await;
                }
            }
        }
    }

    on_progress(Progress {
        downloaded: model.bytes,
        total: model.bytes,
        seconds_left: Some(0.0),
    });
    let part_for_hash = part.clone();
    let actual = tokio::task::spawn_blocking(move || sha256_file(&part_for_hash))
        .await
        .map_err(|e| e.to_string())?
        .map_err(|e| e.to_string())?;
    if !actual.eq_ignore_ascii_case(model.sha256) {
        let _ = fs::remove_file(&part);
        return Err("The download was damaged. Try again to download it fresh.".into());
    }
    fs::rename(&part, dest).map_err(|e| e.to_string())?;
    Ok(Outcome::Done(dest.to_path_buf()))
}

enum Failure {
    /// A network problem that may pass.
    Retry(String),
    Final(String),
}

fn size_of(path: &Path) -> u64 {
    fs::metadata(path).map(|m| m.len()).unwrap_or(0)
}

/// Download what is missing from `part`. False if the user paused it.
async fn fetch(
    client: &reqwest::Client,
    model: &CatalogModel,
    part: &Path,
    cancel: &AtomicBool,
    on_progress: &mut impl FnMut(Progress),
) -> Result<bool, Failure> {
    let disk = |e: std::io::Error| Failure::Final(format!("Couldn't save the download: {e}"));
    let mut have = size_of(part);
    if have == model.bytes {
        return Ok(true);
    }
    if have > model.bytes {
        have = 0;
    }
    let mut req = client.get(model.url);
    if have > 0 {
        req = req.header(reqwest::header::RANGE, format!("bytes={have}-"));
    }
    let resp = req
        .send()
        .await
        .map_err(|_| Failure::Retry("couldn't reach Hugging Face".into()))?;
    let status = resp.status();
    if status.is_server_error() || status == reqwest::StatusCode::TOO_MANY_REQUESTS {
        return Err(Failure::Retry(format!("Hugging Face is busy ({status})")));
    } else if !status.is_success() {
        return Err(Failure::Final(format!("The download failed ({status}).")));
    } else if status != reqwest::StatusCode::PARTIAL_CONTENT {
        // The server ignored the range, so start over.
        have = 0;
    }

    let mut file = fs::OpenOptions::new()
        .create(true)
        .write(true)
        .truncate(false)
        .open(part)
        .map_err(disk)?;
    file.set_len(have).map_err(disk)?;
    file.seek(SeekFrom::End(0)).map_err(disk)?;

    let mut stream = resp.bytes_stream();
    let started = Instant::now();
    let start_bytes = have;
    let mut last: Option<Instant> = None;
    while let Some(chunk) = stream.next().await {
        if cancel.load(Ordering::Relaxed) {
            return Ok(false);
        }
        let chunk = chunk.map_err(|_| Failure::Retry("the connection dropped".into()))?;
        file.write_all(&chunk).map_err(disk)?;
        have += chunk.len() as u64;
        if have > model.bytes {
            break;
        }
        if last.is_none_or(|l| l.elapsed() >= Duration::from_millis(250)) {
            last = Some(Instant::now());
            let rate = (have - start_bytes) as f64 / started.elapsed().as_secs_f64().max(0.1);
            on_progress(Progress {
                downloaded: have,
                total: model.bytes,
                seconds_left: (rate > 0.0).then(|| (model.bytes - have) as f64 / rate),
            });
        }
    }
    if have < model.bytes {
        return Err(Failure::Retry("the connection dropped".into()));
    }
    Ok(true)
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
    use std::net::TcpListener;

    const ABC: &str = "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad";

    /// A web server that answers each connection with the next response, and the
    /// request headers it got.
    fn serve(responses: Vec<&'static str>) -> (String, std::thread::JoinHandle<Vec<String>>) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}/m", listener.local_addr().unwrap());
        let handle = std::thread::spawn(move || {
            responses
                .into_iter()
                .map(|r| {
                    let (mut s, _) = listener.accept().unwrap();
                    let mut buf = [0; 4096];
                    let n = s.read(&mut buf).unwrap();
                    s.write_all(r.as_bytes()).unwrap();
                    String::from_utf8_lossy(&buf[..n]).to_lowercase()
                })
                .collect()
        });
        (url, handle)
    }

    fn model(url: String, sha256: &'static str) -> CatalogModel {
        CatalogModel {
            id: "test",
            summary: "",
            min_memory_gb: 0,
            url: url.leak(),
            bytes: 3,
            sha256,
            ..crate::models::SMALL
        }
    }

    fn run(name: &str, m: &CatalogModel) -> (Result<Outcome, String>, PathBuf) {
        let dir = std::env::temp_dir().join(format!("tidy-dl-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let dest = dir.join("m.gguf");
        let result = tauri::async_runtime::block_on(download(m, &dest, Arc::default(), |_| {}));
        (result, dir)
    }

    #[test]
    fn continues_after_a_dropped_connection() {
        let (url, server) = serve(vec![
            "HTTP/1.1 200 OK\r\nContent-Length: 3\r\n\r\na",
            "HTTP/1.1 206 Partial Content\r\nContent-Length: 2\r\n\r\nbc",
        ]);
        let (result, dir) = run("drop", &model(url, ABC));
        let content = fs::read(dir.join("m.gguf"));
        fs::remove_dir_all(&dir).unwrap();
        assert!(matches!(result, Ok(Outcome::Done(_))));
        assert_eq!(content.unwrap(), b"abc");
        assert!(server.join().unwrap()[1].contains("range: bytes=1-"));
    }

    #[test]
    fn refuses_a_file_that_was_changed() {
        let (url, _) = serve(vec!["HTTP/1.1 200 OK\r\nContent-Length: 3\r\n\r\nabX"]);
        let (result, dir) = run("sha", &model(url, ABC));
        let left = fs::read_dir(&dir).unwrap().count();
        fs::remove_dir_all(&dir).unwrap();
        assert!(result.err().unwrap().contains("damaged"));
        assert_eq!(left, 0);
    }
}
