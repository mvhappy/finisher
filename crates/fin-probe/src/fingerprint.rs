//! The fast file fingerprints (arch D40, plan arch-schema9 Task 5) and the check of a file
//! against a stored value. Two sampled layouts, which read the same bytes:
//!
//! - `fp1:` + hex(BLAKE3(`size` ‖ `mtime_ns` ‖ samples)): schema 8's, kept to check `legacy`
//!   assets;
//! - `fp2:` + hex(BLAKE3(`size` ‖ samples)): the same without mtime, so equal bytes give the
//!   same value on every machine, whenever the file was touched.
//!
//! `size` is the length as a little-endian `u64` (8 bytes); `mtime_ns` nanoseconds since the
//! Unix epoch as a little-endian `i64` (8 bytes, saturating, 0 when unavailable). The samples
//! are bytes `[0, 64 KiB)`, 64 KiB from `size/2 − 32 KiB` and the last 64 KiB; a file under
//! 192 KiB is hashed whole (once) in their place. The full hash is `blake3:` + hex(BLAKE3 of
//! every byte), the form `fin_library::hash` and `library.lookup` use.
//!
//! `apps/finisherd/src/media/asset-url.ts` computes the same in TypeScript; both are pinned by
//! `tests/data/fingerprint-vectors.json`.

use std::fs::Metadata;
use std::io::{self, Read, Seek, SeekFrom};
use std::path::Path;

use crate::open;

const SAMPLE: u64 = 64 * 1024;
/// Files smaller than this are hashed whole instead of as head/middle/tail samples.
const WHOLE_FILE_LIMIT: u64 = 3 * SAMPLE;
/// The hex digits of a BLAKE3 hash.
const HEX_LEN: usize = 64;

/// What a reader's identity is: its length and modification time (`fp1` folds in both, `fp2`
/// the length alone; the mtime stays a server-local change hint). For a file,
/// [`FileMeta::of`] its metadata.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FileMeta {
    pub size: u64,
    /// Nanoseconds since the Unix epoch (negative before it); 0 when unavailable.
    pub mtime_ns: i64,
}

impl FileMeta {
    pub fn of(meta: &Metadata) -> FileMeta {
        FileMeta {
            size: meta.len(),
            mtime_ns: mtime_ns(meta),
        }
    }
}

fn mtime_ns(meta: &Metadata) -> i64 {
    let ns = |d: std::time::Duration| i64::try_from(d.as_nanos()).unwrap_or(i64::MAX);
    match meta
        .modified()
        .map(|t| t.duration_since(std::time::UNIX_EPOCH))
    {
        Ok(Ok(d)) => ns(d),
        Ok(Err(e)) => ns(e.duration()).saturating_neg(),
        Err(_) => 0,
    }
}

/// The fingerprint an asset record carries, of the file at `path` ([`fingerprint_reader`]).
/// Opened as by [`crate::probe`]: without blocking, and only a regular file (else
/// `InvalidInput`).
pub fn fingerprint(path: &Path) -> io::Result<String> {
    let (mut file, meta) = open::open(path)?;
    fingerprint_reader(&mut file, FileMeta::of(&meta))
}

/// The fingerprint an asset record carries (and [`crate::Probe::fingerprint`]), of a reader of
/// `meta.size` bytes. The one constructor of the record's value: [`fp2_reader`] since model
/// schema 9 (plan arch-schema9 Task 8); a stored `fp1` is checked by [`fingerprint_matches`].
pub fn fingerprint_reader<R: Read + Seek>(r: R, meta: FileMeta) -> io::Result<String> {
    fp2_reader(r, meta)
}

/// `fp1` of a reader of `meta.size` bytes (the layout above). A reader shorter than
/// `meta.size` under 192 KiB hashes what it holds (schema 8's behaviour, kept byte for byte).
pub fn fp1_reader<R: Read + Seek>(mut r: R, meta: FileMeta) -> io::Result<String> {
    let mut hasher = blake3::Hasher::new();
    hasher.update(&meta.size.to_le_bytes());
    hasher.update(&meta.mtime_ns.to_le_bytes());
    samples(&mut r, meta.size, &mut hasher)?;
    Ok(format!("fp1:{}", hasher.finalize().to_hex()))
}

/// `fp2` of a reader of `meta.size` bytes (the layout above; `meta.mtime_ns` is not read). A
/// reader shorter than `meta.size` is `UnexpectedEof`.
pub fn fp2_reader<R: Read + Seek>(mut r: R, meta: FileMeta) -> io::Result<String> {
    let mut hasher = blake3::Hasher::new();
    hasher.update(&meta.size.to_le_bytes());
    if samples(&mut r, meta.size, &mut hasher)? != meta.size.min(WHOLE_FILE_LIMIT) {
        return Err(short());
    }
    Ok(format!("fp2:{}", hasher.finalize().to_hex()))
}

/// `blake3:` + the BLAKE3 of the reader's first `size` bytes, read from its start; a reader
/// shorter than `size` is `UnexpectedEof`.
pub fn content_hash_reader<R: Read + Seek>(mut r: R, size: u64) -> io::Result<String> {
    let mut hasher = blake3::Hasher::new();
    r.seek(SeekFrom::Start(0))?;
    if io::copy(&mut (&mut r).take(size), &mut hasher)? != size {
        return Err(short());
    }
    Ok(format!("blake3:{}", hasher.finalize().to_hex()))
}

/// Whether the reader (of `meta.size` bytes) holds the content `expected` names, checked with
/// the algorithm its tag names: `fp2:` by [`fp2_reader`], `fp1:` by [`fp1_reader`] (`legacy`
/// assets) and `blake3:` by hashing every byte ([`content_hash_reader`]). A value with another
/// tag, or not 64 lower-case hex digits after its tag, never matches and reads nothing.
pub fn fingerprint_matches<R: Read + Seek>(
    expected: &str,
    r: R,
    meta: FileMeta,
) -> io::Result<bool> {
    let Some((tag, hex)) = expected.split_once(':') else {
        return Ok(false);
    };
    if hex.len() != HEX_LEN || !hex.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f')) {
        return Ok(false);
    }
    let actual = match tag {
        "fp2" => fp2_reader(r, meta)?,
        "fp1" => fp1_reader(r, meta)?,
        "blake3" => content_hash_reader(r, meta.size)?,
        _ => return Ok(false),
    };
    Ok(actual == expected)
}

/// Feeds `hasher` the samples of a reader of `size` bytes; returns the bytes fed.
fn samples<R: Read + Seek>(r: &mut R, size: u64, hasher: &mut blake3::Hasher) -> io::Result<u64> {
    r.seek(SeekFrom::Start(0))?;
    if size < WHOLE_FILE_LIMIT {
        let mut all = Vec::with_capacity(size as usize);
        r.take(size).read_to_end(&mut all)?;
        hasher.update(&all);
        return Ok(all.len() as u64);
    }
    let mut buf = vec![0u8; SAMPLE as usize];
    for offset in [0, size / 2 - SAMPLE / 2, size - SAMPLE] {
        r.seek(SeekFrom::Start(offset))?;
        r.read_exact(&mut buf)?;
        hasher.update(&buf);
    }
    Ok(WHOLE_FILE_LIMIT)
}

fn short() -> io::Error {
    io::Error::new(
        io::ErrorKind::UnexpectedEof,
        "the file is shorter than its size",
    )
}
