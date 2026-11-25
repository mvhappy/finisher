//! The worker's measurer (plan 6A Decision 3): the same `fin-text` measurer `fin-node` uses,
//! over the server's font cache opened read-only, then the project's font asset files the
//! manifest names (inputs the job's binding places, opened through the no-follow opener and kept
//! only when their SHA-256 is the one their asset pins; several assets may pin one SHA, and each
//! is tried in order). The measurer and its font systems (keyed by the faces' SHA-256) stay
//! across jobs; each job replaces the sources.
//!
//! The font cache is read through `fin-library`'s no-follow opener too (plan 6B-1 Task 18, spec
//! §25.5 residual 1): `<cache>/<sha256>` must be a regular file, never a link, of at most
//! [`MAX_FILE_SIZE`] bytes, and its bytes must hash to its name. `fin-fonts`' `FontCache` opened
//! it by path and followed a link there. Under `--replay` the open is by the whole chain from the
//! job directory ([`DirInput::open_for_read`], #675): the cache swapped for a link is refused.
//!
//! **Kept bytes** (#130 re-review, R3; #584): a face's bytes, once read, are given again while a
//! no-follow stat of their file stamps as the handle they were read through did (size, mtime,
//! file identity and, on Unix, ctime: a rewrite in place that keeps the size and puts the mtime
//! back still moves the ctime; on Windows, with no ctime, such a rewrite is not seen, and the
//! bytes given out still hash to the pinned SHA-256), at most [`KEPT_BYTES`] of them, the least recently given out
//! first. A job's new sources start from nothing kept, under the one lock that swaps them, so
//! bytes read from the last job's sources are never kept for the next.

use std::collections::HashMap;
use std::fs::File;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use fin_fonts::{MAX_FILE_SIZE, is_sha256, sha256_hex};
use fin_library::Expect;
#[cfg(not(unix))]
use fin_library::RawRel;
use fin_media::jobs::ManifestFonts;
use fin_text::FontBytes;

use super::bound::{DirInput, FileInput, Inputs};

#[derive(Default)]
struct Sources {
    /// Shared: a fetch takes the job's sources by clone.
    cache: Option<Arc<DirInput>>,
    files: HashMap<String, Vec<FileInput>>,
}

/// The most font bytes [`Provider`] keeps between reads.
const KEPT_BYTES: usize = 256 * 1024 * 1024;

/// What a font file's facts say: a regular file of this size, modification time, change time
/// (Unix; 0 elsewhere) and file identity (`fin_library::file_identity`: device and inode, on
/// Windows the volume serial and 128-bit file id). Another file there, or the same one
/// rewritten, stamps otherwise.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
struct Stamp {
    size: u64,
    mtime_ns: i64,
    ctime_ns: i64,
    node: (u64, u128),
}

impl Stamp {
    fn of(m: &std::fs::Metadata, node: (u64, u128)) -> Option<Stamp> {
        if !m.file_type().is_file() {
            return None;
        }
        #[cfg(unix)]
        let ctime_ns = {
            use std::os::unix::fs::MetadataExt;
            m.ctime() * 1_000_000_000 + m.ctime_nsec()
        };
        #[cfg(not(unix))]
        let ctime_ns = 0;
        Some(Stamp {
            size: m.len(),
            mtime_ns: mtime_ns(m),
            ctime_ns,
            node,
        })
    }

    /// The stamp of the handle the bytes are read through (fstat, not a stat before the open).
    fn of_handle(f: &File) -> Option<Stamp> {
        Stamp::of(&f.metadata().ok()?, fin_library::file_identity(f)?)
    }

    /// The stamp of what is at `path` now, never through a link.
    fn at(path: &Path) -> Option<Stamp> {
        // A font file the job's sources name (`scripts/clippy-allow.json`).
        #[allow(clippy::disallowed_methods)]
        let m = std::fs::symlink_metadata(path).ok()?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::MetadataExt;
            Stamp::of(&m, (m.dev(), u128::from(m.ino())))
        }
        // No file id in a stat here: from the handle the no-follow opener gives (against what
        // the stat saw), as it takes it.
        #[cfg(not(unix))]
        {
            if !m.file_type().is_file() {
                return None;
            }
            let (dir, name) = (path.parent()?, path.file_name()?.to_str()?);
            let rel = RawRel::new(vec![name.as_bytes().to_vec()]).ok()?;
            let expect = Expect {
                size: m.len(),
                mtime_ns: mtime_ns(&m),
                file_id: None,
                dev: None,
            };
            Stamp::of_handle(&fin_library::open_for_read(dir, &rel, &expect, false).ok()?)
        }
    }
}

/// A face's bytes, kept with the file they were read from, its stamp then, and when they were
/// last given.
struct Kept {
    path: PathBuf,
    stamp: Stamp,
    bytes: Arc<[u8]>,
    used: u64,
}

/// The job's sources and the bytes kept from them, under one lock.
struct Memo {
    sources: Sources,
    /// The bytes read from them, by SHA-256: given again while their file stamps the same (a
    /// stat, not a read and a hash, for every frame that draws them), read again once it does not.
    kept: HashMap<String, Kept>,
    /// Their bytes together, at most `cap`.
    held: usize,
    cap: usize,
    /// Which sources (one more each `set`): bytes read from others are not kept.
    job: u64,
    /// Gives so far (the kept bytes' recency).
    tick: u64,
}

impl Default for Memo {
    fn default() -> Memo {
        Memo {
            sources: Sources::default(),
            kept: HashMap::new(),
            held: 0,
            cap: KEPT_BYTES,
            job: 0,
            tick: 0,
        }
    }
}

impl Memo {
    fn forget(&mut self, sha256: &str) {
        if let Some(k) = self.kept.remove(sha256) {
            self.held -= k.bytes.len();
        }
    }

    /// Keeps `k`, the least recently given out first while they would not fit.
    fn keep(&mut self, sha256: &str, k: Kept) {
        self.forget(sha256);
        if k.bytes.len() > self.cap {
            return;
        }
        while self.held + k.bytes.len() > self.cap {
            let Some(oldest) = self
                .kept
                .iter()
                .min_by_key(|(_, k)| k.used)
                .map(|(s, _)| s.clone())
            else {
                break;
            };
            self.forget(&oldest);
        }
        self.held += k.bytes.len();
        self.kept.insert(sha256.to_string(), k);
    }
}

/// What a read of a face's file found: the sources' job, the file, its bytes and stamp.
struct Fetched {
    job: u64,
    path: PathBuf,
    bytes: Arc<[u8]>,
    stamp: Stamp,
}

#[derive(Default)]
struct Provider {
    memo: Mutex<Memo>,
    /// Font files read so far (tests: what a warm frame costs).
    read: AtomicUsize,
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

/// The modification time as the opener reads it (ns since the Unix epoch).
fn mtime_ns(m: &std::fs::Metadata) -> i64 {
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        m.mtime() * 1_000_000_000 + m.mtime_nsec()
    }
    #[cfg(not(unix))]
    {
        let ns = |d: std::time::Duration| i64::try_from(d.as_nanos()).unwrap_or(i64::MAX);
        match m
            .modified()
            .map(|t| t.duration_since(std::time::UNIX_EPOCH))
        {
            Ok(Ok(d)) => ns(d),
            Ok(Err(e)) => ns(e.duration()).saturating_neg(),
            Err(_) => 0,
        }
    }
}

/// The bytes of `f` (at most [`MAX_FILE_SIZE`]) when they hash to `sha256`, with the handle's
/// stamp.
fn read_checked(f: File, sha256: &str) -> Option<(Arc<[u8]>, Stamp)> {
    let stamp = Stamp::of_handle(&f)?;
    let mut bytes = Vec::new();
    f.take(MAX_FILE_SIZE + 1).read_to_end(&mut bytes).ok()?;
    (sha256_hex(&bytes) == sha256).then(|| (bytes.into(), stamp))
}

/// `<dir>/<sha256>` from the font cache: a regular file (not a link), opened by the no-follow
/// opener against what a no-follow stat saw, whose bytes hash to its name; and its handle's
/// stamp.
fn from_cache(dir: &DirInput, sha256: &str) -> Option<(Arc<[u8]>, Stamp)> {
    if !is_sha256(sha256) {
        return None;
    }
    // The server's own cache directory, never a library path (`scripts/clippy-allow.json`).
    #[allow(clippy::disallowed_methods)]
    let m = std::fs::symlink_metadata(dir.path().join(sha256)).ok()?;
    if !m.file_type().is_file() || m.len() > MAX_FILE_SIZE {
        return None;
    }
    let expect = Expect {
        size: m.len(),
        mtime_ns: mtime_ns(&m),
        file_id: None,
        dev: None,
    };
    read_checked(dir.open_for_read(sha256.as_bytes(), &expect).ok()?, sha256)
}

/// A font asset's file `o`, through the no-follow opener (checked against its bound facts).
fn from_file(o: &FileInput, sha256: &str) -> Option<(Arc<[u8]>, Stamp)> {
    if o.facts.size > MAX_FILE_SIZE {
        return None;
    }
    read_checked(o.open().ok()?, sha256)
}

impl Provider {
    /// The kept bytes of `sha256` while their file stamps as when they were read, else the
    /// current sources' job (a read follows).
    fn kept_or_job(&self, sha256: &str) -> Result<Arc<[u8]>, (u64, Sources)> {
        let mut m = lock(&self.memo);
        m.tick += 1;
        let tick = m.tick;
        if let Some(k) = m.kept.get_mut(sha256) {
            if Stamp::at(&k.path) == Some(k.stamp) {
                k.used = tick;
                return Ok(k.bytes.clone());
            }
            m.forget(sha256);
        }
        let files = m.sources.files.get(sha256).cloned().unwrap_or_default();
        let sources = Sources {
            cache: m.sources.cache.clone(),
            files: HashMap::from([(sha256.to_string(), files)]),
        };
        Err((m.job, sources))
    }

    /// Reads `sha256`'s face file from `sources` (the font cache first, then the asset files).
    fn fetch(&self, job: u64, sources: &Sources, sha256: &str) -> Option<Fetched> {
        self.read.fetch_add(1, Ordering::Relaxed);
        let files = sources
            .files
            .get(sha256)
            .map(Vec::as_slice)
            .unwrap_or_default();
        let (path, (bytes, stamp)) = sources
            .cache
            .as_ref()
            .and_then(|d| from_cache(d, sha256).map(|b| (d.path().join(sha256), b)))
            .or_else(|| {
                files
                    .iter()
                    .find_map(|o| from_file(o, sha256).map(|b| (PathBuf::from(o.path()), b)))
            })?;
        Some(Fetched {
            job,
            path,
            bytes,
            stamp,
        })
    }

    /// Keeps what `fetch` read, unless the sources were replaced since.
    fn keep(&self, sha256: &str, f: &Fetched) {
        let mut m = lock(&self.memo);
        if m.job != f.job {
            return;
        }
        let used = m.tick;
        let k = Kept {
            path: f.path.clone(),
            stamp: f.stamp,
            bytes: f.bytes.clone(),
            used,
        };
        m.keep(sha256, k);
    }
}

impl FontBytes for Provider {
    /// The bytes of `sha256`'s face file: the kept ones while their file stamps as it did when
    /// they were read, else read again (the font cache first, then the asset files) and kept.
    fn get(&self, sha256: &str) -> Option<Arc<[u8]>> {
        let (job, sources) = match self.kept_or_job(sha256) {
            Ok(bytes) => return Some(bytes),
            Err(read) => read,
        };
        let f = self.fetch(job, &sources, sha256)?;
        self.keep(sha256, &f);
        Some(f.bytes)
    }
}

/// The measurer and where its bytes come from.
pub struct Fonts {
    provider: Arc<Provider>,
    measurer: fin_text::Measurer,
}

impl Fonts {
    pub fn new() -> Fonts {
        let provider = Arc::new(Provider::default());
        let bytes: Arc<dyn FontBytes> = provider.clone();
        Fonts {
            measurer: fin_text::Measurer::new(bytes),
            provider,
        }
    }

    /// Takes the job's font sources, where `inputs` binds them, keeping nothing read from the
    /// last ones (one lock). An input not here is left out (its faces are unmeasured).
    pub fn set(&self, fonts: &ManifestFonts, inputs: &Inputs) {
        let mut m = lock(&self.provider.memo);
        m.job += 1;
        m.kept.clear();
        m.held = 0;
        m.sources.cache = fonts
            .cache_input
            .as_ref()
            .and_then(|n| inputs.dir(n))
            .map(|d| Arc::new(d.clone()));
        m.sources.files.clear();
        for f in &fonts.files {
            let Ok(file) = inputs.file(&f.input) else {
                continue;
            };
            m.sources
                .files
                .entry(f.sha256.clone())
                .or_default()
                .push(file.clone());
        }
    }

    pub fn measurer(&self) -> &fin_text::Measurer {
        &self.measurer
    }

    /// The bytes the measurer reads (a caption's raster draws the same files).
    pub fn bytes(&self) -> &dyn FontBytes {
        self.provider.as_ref()
    }

    /// How many times the font files were read (each time a face's bytes were not kept).
    #[cfg(test)]
    pub(crate) fn files_read(&self) -> usize {
        self.provider.read.load(Ordering::Relaxed)
    }
}

#[cfg(test)]
#[path = "fonts_test.rs"]
mod tests;
