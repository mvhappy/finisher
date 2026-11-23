//! The worker's measurer (plan 6A Decision 3): the same `fin-text` measurer `fin-node` uses,
//! over the server's font cache opened read-only, then the project's font asset files the
//! manifest lists (opened through the no-follow opener and kept only when their SHA-256 is the
//! one their asset pins). The measurer and its font systems (keyed by the faces' SHA-256) stay
//! across jobs; each job replaces the sources.
//!
//! The font cache is read through `fin-library`'s no-follow opener too (plan 6B-1 Task 18, spec
//! §25.5 residual 1): `<cache>/<sha256>` must be a regular file, never a link, of at most
//! [`MAX_FILE_SIZE`] bytes, and its bytes must hash to its name. `fin-fonts`' `FontCache` opened
//! it by path and followed a link there.

use std::collections::HashMap;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use fin_fonts::{MAX_FILE_SIZE, is_sha256, sha256_hex};
use fin_library::{Expect, RawRel};
use fin_media::jobs::{ManifestFonts, OriginalFile};
use fin_text::FontBytes;

use super::open_cache::open_original;

#[derive(Default)]
struct Sources {
    cache: Option<PathBuf>,
    files: HashMap<String, Vec<OriginalFile>>,
}

/// The most font bytes [`Provider`] keeps between reads.
const KEPT_BYTES: usize = 256 * 1024 * 1024;

/// What a no-follow stat of a font file says: a regular file of this size, modification time and
/// (on Unix) device and inode. Another file there, or the same one rewritten, stamps otherwise.
#[derive(Clone, Copy, PartialEq, Eq)]
struct Stamp {
    size: u64,
    mtime_ns: i64,
    node: (u64, u64),
}

impl Stamp {
    fn of(m: &std::fs::Metadata) -> Option<Stamp> {
        if !m.file_type().is_file() {
            return None;
        }
        #[cfg(unix)]
        let node = {
            use std::os::unix::fs::MetadataExt;
            (m.dev(), m.ino())
        };
        #[cfg(not(unix))]
        let node = (0, 0);
        Some(Stamp {
            size: m.len(),
            mtime_ns: mtime_ns(m),
            node,
        })
    }

    fn at(path: &Path) -> Option<Stamp> {
        // A font file the job's sources name (`scripts/clippy-allow.json`).
        #[allow(clippy::disallowed_methods)]
        let m = std::fs::symlink_metadata(path).ok()?;
        Stamp::of(&m)
    }
}

/// A face's bytes, kept with the file they were read from and its stamp then.
struct Kept {
    path: PathBuf,
    stamp: Stamp,
    bytes: Arc<[u8]>,
}

#[derive(Default)]
struct Provider {
    sources: Mutex<Sources>,
    /// The bytes read this job, by SHA-256: given again while their file stamps the same (a stat,
    /// not a read and a hash, for every frame that draws them), read again once it does not.
    kept: Mutex<HashMap<String, Kept>>,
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

/// `<dir>/<sha256>` from the font cache: a regular file (not a link), opened by the no-follow
/// opener against what a no-follow stat saw, whose bytes hash to its name; and that stat.
fn from_cache(dir: &Path, sha256: &str) -> Option<(Arc<[u8]>, Stamp)> {
    if !is_sha256(sha256) {
        return None;
    }
    // The server's own cache directory, never a library path (`scripts/clippy-allow.json`).
    #[allow(clippy::disallowed_methods)]
    let m = std::fs::symlink_metadata(dir.join(sha256)).ok()?;
    let stamp = Stamp::of(&m)?;
    if !m.file_type().is_file() || m.len() > MAX_FILE_SIZE {
        return None;
    }
    let expect = Expect {
        size: m.len(),
        mtime_ns: mtime_ns(&m),
        file_id: None,
        dev: None,
    };
    let rel = RawRel::new(vec![sha256.as_bytes().to_vec()]).ok()?;
    let f = fin_library::open_for_read(dir, &rel, &expect, false).ok()?;
    let mut bytes = Vec::new();
    f.take(MAX_FILE_SIZE + 1).read_to_end(&mut bytes).ok()?;
    (sha256_hex(&bytes) == sha256).then(|| (bytes.into(), stamp))
}

impl Provider {
    fn from_file(o: &OriginalFile, sha256: &str) -> Option<(Arc<[u8]>, Stamp)> {
        if o.size > MAX_FILE_SIZE {
            return None;
        }
        let stamp = Stamp::at(Path::new(&o.path))?;
        let f = open_original(o).ok()?;
        let mut bytes = Vec::new();
        f.take(MAX_FILE_SIZE + 1).read_to_end(&mut bytes).ok()?;
        (sha256_hex(&bytes) == sha256).then(|| (bytes.into(), stamp))
    }
}

impl FontBytes for Provider {
    /// The bytes of `sha256`'s face file: the kept ones while their file stamps as it did when
    /// they were read, else read again (the font cache first, then the asset files) and kept.
    fn get(&self, sha256: &str) -> Option<Arc<[u8]>> {
        {
            let mut kept = lock(&self.kept);
            match kept.get(sha256) {
                Some(k) if Stamp::at(&k.path) == Some(k.stamp) => return Some(k.bytes.clone()),
                Some(_) => {
                    kept.remove(sha256);
                }
                None => {}
            }
        }
        let (cache, files) = {
            let s = lock(&self.sources);
            (
                s.cache.clone(),
                s.files.get(sha256).cloned().unwrap_or_default(),
            )
        };
        self.read.fetch_add(1, Ordering::Relaxed);
        let (path, (bytes, stamp)) = cache
            .and_then(|d| from_cache(&d, sha256).map(|b| (d.join(sha256), b)))
            .or_else(|| {
                files
                    .iter()
                    .find_map(|o| Self::from_file(o, sha256).map(|b| (PathBuf::from(&o.path), b)))
            })?;
        let mut kept = lock(&self.kept);
        let held: usize = kept.values().map(|k| k.bytes.len()).sum();
        if held + bytes.len() > KEPT_BYTES {
            kept.clear();
        }
        if bytes.len() <= KEPT_BYTES {
            let k = Kept {
                path,
                stamp,
                bytes: bytes.clone(),
            };
            kept.insert(sha256.to_string(), k);
        }
        Some(bytes)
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

    /// Takes the job's font sources.
    pub fn set(&self, fonts: &ManifestFonts) {
        lock(&self.provider.kept).clear();
        let mut s = lock(&self.provider.sources);
        s.cache = fonts.cache.as_ref().map(PathBuf::from);
        s.files.clear();
        for f in &fonts.files {
            s.files
                .entry(f.sha256.clone())
                .or_default()
                .push(f.original.clone());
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
mod tests {
    #![allow(clippy::disallowed_methods)]
    use super::*;

    #[test]
    fn the_font_cache_opens_regular_files_only() {
        let d = tempfile::tempdir().unwrap();
        let cache = d.path().join("fonts");
        std::fs::create_dir_all(&cache).unwrap();
        let font = b"a font's bytes".to_vec();
        let sha = sha256_hex(&font);
        // A regular file whose bytes hash to its name is read.
        std::fs::write(cache.join(&sha), &font).unwrap();
        assert_eq!(from_cache(&cache, &sha).unwrap().0.as_ref(), &font[..]);
        // A link there is not followed, even to the right bytes.
        std::fs::remove_file(cache.join(&sha)).unwrap();
        let elsewhere = d.path().join("elsewhere.ttf");
        std::fs::write(&elsewhere, &font).unwrap();
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink(&elsewhere, cache.join(&sha)).unwrap();
            assert!(from_cache(&cache, &sha).is_none());
            std::fs::remove_file(cache.join(&sha)).unwrap();
        }
        // Other bytes, a bad name or a missing file: nothing.
        std::fs::write(cache.join(&sha), b"other bytes").unwrap();
        assert!(from_cache(&cache, &sha).is_none());
        assert!(from_cache(&cache, "../elsewhere.ttf").is_none());
        assert!(from_cache(&cache, &sha256_hex(b"absent")).is_none());
    }

    /// A face's bytes are read once and given again while their file stamps the same; a file
    /// removed, replaced by other bytes or by a link is read again (and so given no more), and
    /// a job's new sources start from nothing kept.
    #[test]
    fn bytes_are_kept_while_their_file_is_unchanged() {
        let d = tempfile::tempdir().unwrap();
        let cache = d.path().join("fonts");
        std::fs::create_dir_all(&cache).unwrap();
        let font = b"a font's bytes".to_vec();
        let sha = sha256_hex(&font);
        std::fs::write(cache.join(&sha), &font).unwrap();
        let fonts = Fonts::new();
        let sources = ManifestFonts {
            cache: Some(cache.to_str().unwrap().into()),
            files: Vec::new(),
        };
        fonts.set(&sources);
        let get = || fonts.bytes().get(&sha).map(|b| b.to_vec());
        assert_eq!(get(), Some(font.clone()));
        assert_eq!(get(), Some(font.clone()));
        assert_eq!(fonts.files_read(), 1);
        // Replaced (another file there): read again.
        std::fs::remove_file(cache.join(&sha)).unwrap();
        std::fs::write(d.path().join("new"), &font).unwrap();
        std::fs::rename(d.path().join("new"), cache.join(&sha)).unwrap();
        assert_eq!(get(), Some(font.clone()));
        assert_eq!(fonts.files_read(), 2);
        // Other bytes, then a link to the right ones, then nothing: never the kept bytes.
        std::fs::write(cache.join(&sha), b"other bytes, longer").unwrap();
        assert_eq!(get(), None);
        #[cfg(unix)]
        {
            std::fs::remove_file(cache.join(&sha)).unwrap();
            std::fs::write(d.path().join("elsewhere"), &font).unwrap();
            assert_eq!(get(), None);
            std::os::unix::fs::symlink(d.path().join("elsewhere"), cache.join(&sha)).unwrap();
            assert_eq!(get(), None);
        }
        std::fs::remove_file(cache.join(&sha)).unwrap();
        assert_eq!(get(), None);
        // A new job's sources: read again.
        std::fs::write(cache.join(&sha), &font).unwrap();
        assert_eq!(get(), Some(font.clone()));
        let read = fonts.files_read();
        fonts.set(&sources);
        assert_eq!(get(), Some(font));
        assert_eq!(fonts.files_read(), read + 1);
    }
}
