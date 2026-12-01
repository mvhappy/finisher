//! One resumable download (4C Decision 32) into `<dir>/<sha256>.part`, with
//! `<dir>/<sha256>.part.json` `{url, received}` beside it. A later attempt (in this process or
//! another) at the same URL asks for the rest with `Range`; a server answering `200` restarts
//! it. The body may never exceed the expected size, and the finished file must hash to the
//! expected SHA-256. The caller holds whatever lock keeps a second writer away.
//!
//! Under a model policy ([`Http::strict`]) a `Content-Range` whose end is not `size − 1` or whose
//! total is not `size` fails at once, a body with another digest is never retried, and disk
//! errors are retryable (plan 8C Decision 10).

use std::fs::{self, File, OpenOptions};
use std::io::{self, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use serde::{Deserialize, Serialize};

use crate::http::Http;
use crate::{Failure, hash_file};

/// `part.json` is rewritten after this many bytes.
const JSON_EVERY: u64 = 1024 * 1024;

#[derive(Serialize, Deserialize)]
struct PartInfo {
    url: String,
    received: u64,
}

/// What to fetch and what it must be.
#[derive(Debug, Clone, Copy)]
pub struct Target<'a> {
    pub url: &'a str,
    pub sha256: &'a str,
    pub size: u64,
    /// Set to stop the body between reads (8C Task 29: a model unchosen while it downloads):
    /// `cancelled`, never retried, with `part` and `part.json` kept so a later attempt resumes.
    pub cancel: Option<&'a AtomicBool>,
}

/// `<dir>/<sha256>.part`.
pub fn part_path(dir: &Path, sha256: &str) -> PathBuf {
    dir.join(format!("{sha256}.part"))
}

/// `<dir>/<sha256>.part.json`.
pub fn json_path(dir: &Path, sha256: &str) -> PathBuf {
    dir.join(format!("{sha256}.part.json"))
}

fn io_failure(e: &io::Error, retry: bool) -> Failure {
    Failure::new("io", e.to_string(), retry)
}

fn write_json(path: &Path, url: &str, received: u64) {
    let info = PartInfo {
        url: url.to_string(),
        received,
    };
    if let Ok(bytes) = serde_json::to_vec(&info) {
        let _ = fs::write(path, bytes);
    }
}

/// How much of `part` an earlier attempt at `url` left: the smaller of `part.json`'s
/// `received` and the file's length, or 0 when `part.json` names another URL.
fn resumable(part: &Path, json: &Path, url: &str) -> u64 {
    let info: Option<PartInfo> = fs::read(json)
        .ok()
        .and_then(|b| serde_json::from_slice(&b).ok());
    let len = fs::metadata(part).map_or(0, |m| m.len());
    match info {
        Some(i) if i.url == url => i.received.min(len),
        _ => 0,
    }
}

fn discard(part: &Path, json: &Path) {
    let _ = fs::remove_file(part);
    let _ = fs::remove_file(json);
}

/// Downloads `t` into `<dir>/<sha256>.part` and returns its path once it is complete and
/// verified (`part.json` is left for the caller to remove once the file is placed).
/// `progress(received, size)` follows the body.
pub fn download(
    http: &Http,
    t: &Target<'_>,
    dir: &Path,
    progress: &mut dyn FnMut(u64, u64),
) -> Result<PathBuf, Failure> {
    let part = part_path(dir, t.sha256);
    let json = json_path(dir, t.sha256);
    let mut received = resumable(&part, &json, t.url);
    let resumed = received > 0;
    if received < t.size {
        received = fetch_rest(http, &part, &json, t, received, progress)?;
    }
    if received != t.size {
        discard(&part, &json);
        return Err(Failure::new(
            "tooLarge",
            format!("{} is larger than {} bytes", t.url, t.size),
            false,
        ));
    }
    match hash_file(&part) {
        Ok(h) if h == t.sha256 => Ok(part),
        Ok(h) => {
            discard(&part, &json);
            // A resumed file may hold an earlier, different body: fonts start afresh once more.
            Err(Failure::new(
                "hashMismatch",
                format!("{} has SHA-256 {h}, not {}", t.url, t.sha256),
                resumed && !http.strict(),
            ))
        }
        Err(e) => Err(io_failure(&e, http.strict())),
    }
}

/// [`download`], retrying what [`Failure::retry`] allows: `backoff[i]` is the wait before
/// attempt `i + 2` (so `[1 s, 4 s, 16 s]` is one attempt and three retries), each resuming from
/// `part.json`. `sleep` waits (a test records the waits instead).
pub fn download_with_retry(
    http: &Http,
    t: &Target<'_>,
    dir: &Path,
    backoff: &[Duration],
    sleep: &mut dyn FnMut(Duration),
    progress: &mut dyn FnMut(u64, u64),
) -> Result<PathBuf, Failure> {
    let mut attempt = 0;
    loop {
        match download(http, t, dir, progress) {
            Ok(p) => return Ok(p),
            Err(f) if !f.retry || attempt >= backoff.len() => return Err(f),
            Err(_) => {
                sleep(backoff[attempt]);
                attempt += 1;
            }
        }
    }
}

/// Requests the bytes from `received` on and appends them; returns the new length.
fn fetch_rest(
    http: &Http,
    part: &Path,
    json: &Path,
    t: &Target<'_>,
    received: u64,
    progress: &mut dyn FnMut(u64, u64),
) -> Result<u64, Failure> {
    let strict = http.strict();
    let body = http.get(t.url, received)?;
    let exact = body.total == Some(t.size) && (!strict || body.last == t.size.checked_sub(1));
    if body.start > 0 && !exact {
        // Some CDNs range over another representation (a compressed one): fonts start afresh;
        // a model fetch fails at once.
        discard(part, json);
        return Err(Failure::new(
            "badRange",
            format!(
                "{} ranges to {:?} of {:?} bytes, not {} of {}",
                t.url,
                body.last,
                body.total,
                t.size.saturating_sub(1),
                t.size
            ),
            !strict,
        ));
    }
    let mut file = OpenOptions::new()
        .create(true)
        .write(true)
        .truncate(false)
        .open(part)
        .map_err(|e| io_failure(&e, strict))?;
    // A `200` restarts from zero; a `206` continues at `received`.
    let mut received = body.start;
    file.set_len(received).map_err(|e| io_failure(&e, strict))?;
    file.seek(SeekFrom::Start(received))
        .map_err(|e| io_failure(&e, strict))?;
    if body
        .length
        .is_some_and(|n| received.saturating_add(n) > t.size)
    {
        drop(file);
        discard(part, json);
        return Err(Failure::new(
            "tooLarge",
            format!("{} sends more than {} bytes", t.url, t.size),
            false,
        ));
    }
    write_json(json, t.url, received);
    progress(received, t.size);
    let result = copy_limited(
        body.reader,
        &mut file,
        &mut received,
        t,
        json,
        strict,
        progress,
    );
    let synced = fin_shm::sync_file(&file);
    drop(file);
    write_json(json, t.url, received);
    match result {
        Ok(()) if received > t.size => Ok(received),
        Ok(()) if received < t.size => Err(Failure::new(
            "truncated",
            format!("{} ended after {received} of {} bytes", t.url, t.size),
            true,
        )),
        Ok(()) => synced
            .map(|()| received)
            .map_err(|e| io_failure(&e, strict)),
        Err(f) => Err(f),
    }
}

/// Copies at most `size + 1` bytes (one more proves the body too long).
fn copy_limited(
    mut reader: Box<dyn Read + Send>,
    file: &mut File,
    received: &mut u64,
    t: &Target<'_>,
    json: &Path,
    strict: bool,
    progress: &mut dyn FnMut(u64, u64),
) -> Result<(), Failure> {
    let mut buf = vec![0u8; 64 * 1024];
    let mut since_json = 0;
    loop {
        if t.cancel.is_some_and(|c| c.load(Ordering::Relaxed)) {
            write_json(json, t.url, *received);
            return Err(Failure::new(
                "cancelled",
                format!("{} was cancelled after {received} bytes", t.url),
                false,
            ));
        }
        let room = (t.size + 1).saturating_sub(*received);
        if room == 0 {
            return Ok(());
        }
        let want = buf.len().min(usize::try_from(room).unwrap_or(usize::MAX));
        let n = match reader.read(&mut buf[..want]) {
            Ok(0) => return Ok(()),
            Ok(n) => n,
            Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
            Err(e) => {
                return Err(Failure::new(
                    "network",
                    format!("{}: {e} after {received} bytes", t.url),
                    true,
                ));
            }
        };
        file.write_all(&buf[..n])
            .map_err(|e| io_failure(&e, strict))?;
        *received += n as u64;
        since_json += n as u64;
        if since_json >= JSON_EVERY {
            since_json = 0;
            write_json(json, t.url, *received);
        }
        progress((*received).min(t.size), t.size);
    }
}
