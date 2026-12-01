//! An asset file's limits and the staged copy a workspace file is placed from (plan 7G
//! Decisions 9 and 10; spec 7 §11.1).
//!
//! - [`kind_of`]: the kind a file's first bytes say it is ([`super::sniff`], the probe's own
//!   allow-list); a type outside it is `ASSET_TYPE_UNSUPPORTED {path, detected?}`.
//! - [`check`]: a file to link where it lies, opened as the probe opens it (beneath a root when
//!   given), its size checked against its kind's linked limit (`packages/contracts/limits.json`
//!   `linkedMaxBytes`: none for a media file or image, which is never copied (#869); 16 MiB an
//!   SVG or Lottie template, read whole) **before anything is probed**:
//!   `ASSET_TOO_LARGE {path, size, max, kind}`.
//! - [`stage`]: a workspace file copied into a private staging file while it is hashed, bounded
//!   by its kind's placed limit (`placedMaxBytes`: 2 GiB a media file or image, 16 MiB an SVG or
//!   Lottie template), then synced. The source is opened beneath the workspace folder with no
//!   link on the way ([`crate::open`]: a symlink anywhere is `PATH_NOT_ALLOWED`), its first bytes
//!   decide the kind before a byte is written, and everything after (probe, checks, placing)
//!   reads the staged copy, never the workspace file again: a file the agent rewrites meanwhile
//!   can change what is copied, never make the copy disagree with its probe or its name.

use std::collections::BTreeMap;
use std::fs::{File, OpenOptions};
use std::io::{self, Read, Write};
use std::path::Path;
use std::sync::LazyLock;

use fin_core::CoreError;
use serde::Deserialize;
use serde_json::json;

use crate::{READ_LIMIT, Sniffed, absolute, io_error, open, sniff};

/// The limits table's JSON, as committed (the one source `fin` and finisherd read too).
pub const LIMITS_JSON: &str = include_str!("../../../packages/contracts/limits.json");

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct LimitsDoc {
    placed_max_bytes: BTreeMap<String, u64>,
    /// `None`: no limit.
    linked_max_bytes: BTreeMap<String, Option<u64>>,
}

static LIMITS: LazyLock<LimitsDoc> = LazyLock::new(|| {
    serde_json::from_str::<LimitsDoc>(LIMITS_JSON).expect("packages/contracts/limits.json")
});

/// Which of the table's limits a file is held to (#869).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Use {
    /// A workspace file the server copies into `assets/` ([`stage`]).
    Placed,
    /// A file linked where it lies, nothing copied ([`check`]).
    Linked,
}

/// How many first bytes decide a kind: the sniff's 16, and enough text to find an SVG's `<`.
const HEAD: usize = 512;
/// The copy's piece size.
const CHUNK: usize = 1 << 20;

/// The largest file of `kind` (`media`, `image`, `svg`, `lottieTemplate`) for `use_`, `None`
/// for no limit (a linked media file or image); a kind the table does not list is bounded by the
/// probe's read limit only (fonts and LUTs are read whole).
pub fn max_bytes(use_: Use, kind: &str) -> Option<u64> {
    match use_ {
        Use::Placed => Some(
            LIMITS
                .placed_max_bytes
                .get(kind)
                .copied()
                .unwrap_or(READ_LIMIT),
        ),
        Use::Linked => LIMITS
            .linked_max_bytes
            .get(kind)
            .copied()
            .unwrap_or(Some(READ_LIMIT)),
    }
}

/// The kind `head` (a file's first bytes) shows, for the limits: `media`, `image`, `svg`,
/// `lottieTemplate`, `font` or `lut` (the probe decides the rest from the whole file). `Err`
/// for a type outside the probe's allow-list, with what it looked like when known (`woff`).
pub fn kind_of(head: &[u8]) -> Result<&'static str, Option<&'static str>> {
    Ok(match sniff(&head[..head.len().min(16)]) {
        Sniffed::Media | Sniffed::Wav | Sniffed::Audio(_) => "media",
        Sniffed::Image => "image",
        Sniffed::Zip => "lottieTemplate",
        Sniffed::Font(_) => "font",
        Sniffed::Woff => return Err(Some("woff")),
        Sniffed::Unknown => return Err(None),
        Sniffed::Text => {
            let text = head.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(head);
            match text.iter().find(|b| !b.is_ascii_whitespace()) {
                Some(b'<') => "svg",
                _ => "lut",
            }
        }
    })
}

/// `ASSET_TYPE_UNSUPPORTED {path, detected?}`.
pub fn type_unsupported(path: &Path, detected: Option<&str>) -> CoreError {
    let mut details = json!({ "path": absolute(path).to_string_lossy() });
    if let Some(d) = detected {
        details["detected"] = json!(d);
    }
    CoreError::new(
        "ASSET_TYPE_UNSUPPORTED",
        "the file is not a type Finisher adds as an asset",
    )
    .with_details(details)
    .with_fix(
        "use an MP4, MOV, M4A, WebM, MKV, WAV, AIFF, CAF, FLAC, Ogg or MP3 file, a PNG, JPEG, \
             WebP or SVG image, a dotLottie template, a TTF, OTF or TTC font, or a 3D .cube LUT",
    )
}

/// `ASSET_TOO_LARGE {path, size, max, kind}`.
pub fn too_large(path: &Path, size: u64, max: u64, kind: &str) -> CoreError {
    CoreError::new(
        "ASSET_TOO_LARGE",
        format!("the file is {size} bytes; a {kind} asset is at most {max} bytes"),
    )
    .with_details(
        json!({ "path": absolute(path).to_string_lossy(), "size": size, "max": max, "kind": kind }),
    )
    .with_fix(format!(
        "use a smaller file: a {kind} asset is at most {} MiB",
        max >> 20
    ))
}

/// The kind of a file whose first bytes are `head` and whose size is `size`, within its limit
/// for `use_`.
pub fn limit(path: &Path, head: &[u8], size: u64, use_: Use) -> Result<&'static str, CoreError> {
    let kind = kind_of(head).map_err(|d| type_unsupported(path, d))?;
    if let Some(max) = max_bytes(use_, kind)
        && size > max
    {
        return Err(too_large(path, size, max, kind));
    }
    Ok(kind)
}

/// What [`check`] found: the file's kind (as [`kind_of`]) and size.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Checked {
    pub kind: &'static str,
    pub size: u64,
}

/// Up to `buf.len()` bytes from `r` (fewer only at its end).
fn read_up_to(r: &mut impl Read, buf: &mut [u8]) -> io::Result<usize> {
    let mut n = 0;
    while n < buf.len() {
        match r.read(&mut buf[n..]) {
            Ok(0) => break,
            Ok(k) => n += k,
            Err(e) if e.kind() == io::ErrorKind::Interrupted => {}
            Err(e) => return Err(e),
        }
    }
    Ok(n)
}

fn opened(root: Option<&Path>, path: &Path) -> Result<(File, std::fs::Metadata), CoreError> {
    match root {
        Some(root) => open::open_beneath(root, path).map_err(|r| r.into_core(path, Some(root))),
        None => open::open(path).map_err(|r| r.into_core(path, None)),
    }
}

/// The linked-file limits of the file at `path` (beneath `root` when given, as
/// [`crate::probe_beneath`] opens it), from its size and first bytes; nothing else is read.
pub fn check(root: Option<&Path>, path: &Path) -> Result<Checked, CoreError> {
    let (mut file, meta) = opened(root, path)?;
    let mut head = [0u8; HEAD];
    let n = read_up_to(&mut file, &mut head).map_err(|e| io_error(path, &e))?;
    let kind = limit(path, &head[..n], meta.len(), Use::Linked)?;
    Ok(Checked {
        kind,
        size: meta.len(),
    })
}

/// What [`stage`] copied: its kind, size and BLAKE3 (64 lower-case hex digits).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Staged {
    pub kind: &'static str,
    pub size: u64,
    pub blake3: String,
}

#[cfg(any(test, feature = "fixtures"))]
type MidCopy = (std::path::PathBuf, Box<dyn FnOnce() + Send>);

#[cfg(any(test, feature = "fixtures"))]
static MID_COPY: std::sync::Mutex<Option<MidCopy>> = std::sync::Mutex::new(None);

/// Test hook: the next [`stage`] of `source` (on any thread) runs `f` after its first piece is
/// copied (a workspace file rewritten while it is copied).
#[cfg(any(test, feature = "fixtures"))]
#[doc(hidden)]
pub fn after_first_piece_for_test(source: &Path, f: impl FnOnce() + Send + 'static) {
    *MID_COPY.lock().unwrap_or_else(|p| p.into_inner()) = Some((source.to_path_buf(), Box::new(f)));
}

#[cfg_attr(not(any(test, feature = "fixtures")), allow(unused_variables))]
fn mid_copy(source: &Path) {
    #[cfg(any(test, feature = "fixtures"))]
    {
        let mut armed = MID_COPY.lock().unwrap_or_else(|p| p.into_inner());
        if armed.as_ref().is_some_and(|(p, _)| p == source)
            && let Some((_, f)) = armed.take()
        {
            drop(armed);
            f();
        }
    }
}

/// A new file at `dest`, created exclusively and owner-only.
fn create(dest: &Path) -> io::Result<File> {
    let mut o = OpenOptions::new();
    o.write(true).create_new(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut o, 0o600);
    o.open(dest)
}

/// Copies `path` (a regular file beneath the canonical `root`, reached with no link on the way)
/// to the new file `dest` while hashing it, at most its kind's placed limit, then syncs `dest`. The
/// kind comes from the first piece, before anything is written. On any refusal or failure
/// `dest` is removed. `PATH_NOT_ALLOWED`, `ASSET_TYPE_UNSUPPORTED`, `ASSET_TOO_LARGE` (also for
/// a file that grows past the limit while it is copied), the open's errors, `IO_ERROR` for the
/// staging file.
pub fn stage(root: &Path, path: &Path, dest: &Path) -> Result<Staged, CoreError> {
    let (mut file, meta) = opened(Some(root), path)?;
    let mut buf = vec![0u8; CHUNK];
    let mut n = read_up_to(&mut file, &mut buf).map_err(|e| io_error(path, &e))?;
    let kind = limit(path, &buf[..n], meta.len(), Use::Placed)?;
    let max = max_bytes(Use::Placed, kind).unwrap_or(u64::MAX);
    let staging_error = |e: io::Error| {
        CoreError::new(
            "IO_ERROR",
            format!("the staging file could not be written: {e}"),
        )
        .with_details(json!({ "path": dest.to_string_lossy() }))
    };
    let mut out = create(dest).map_err(staging_error)?;
    let copied = (|| {
        let mut hasher = blake3::Hasher::new();
        let mut size = 0u64;
        let mut first = true;
        while n > 0 {
            size += n as u64;
            if size > max {
                return Err(too_large(path, size, max, kind));
            }
            hasher.update(&buf[..n]);
            out.write_all(&buf[..n]).map_err(staging_error)?;
            if std::mem::take(&mut first) {
                mid_copy(path);
            }
            n = read_up_to(&mut file, &mut buf).map_err(|e| io_error(path, &e))?;
        }
        fin_shm::sync_file(&out).map_err(staging_error)?;
        Ok(Staged {
            kind,
            size,
            blake3: hasher.finalize().to_hex().to_string(),
        })
    })();
    if copied.is_err() {
        drop(out);
        let _ = std::fs::remove_file(dest);
    }
    copied
}

#[cfg(test)]
#[path = "place_tests.rs"]
mod tests;
