//! The user's Metal shader caches a confined media worker reads and writes (owner option (b),
//! 2026-11-29, #189; spec 7 §25.4). Metal finds its caches through `confstr`'s
//! `_CS_DARWIN_USER_CACHE_DIR` (answered by `com.apple.bsd.dirhelper`) and keeps them in three
//! folders there, shared by every unsandboxed process of the user; without read-write on them a
//! confined worker compiles every pipeline from scratch (~1.3 s a first GPU job on an M4).
//! Residual: a confined media worker can write (and so could poison) those caches, which the
//! user's other apps read; 7C Task 21 (#876, a Finisher-owned read-only `MTLBinaryArchive`) is
//! planned to remove it.

use std::path::{Path, PathBuf};

/// The cache folders under the user's cache directory, by name.
pub const METAL_CACHE_DIRS: [&str; 3] = [
    "com.apple.metal",
    "com.apple.metalfe",
    "com.apple.gpuarchiver",
];

/// [`METAL_CACHE_DIRS`] under `cache_dir`.
pub fn metal_caches_in(cache_dir: &Path) -> Vec<PathBuf> {
    METAL_CACHE_DIRS.iter().map(|d| cache_dir.join(d)).collect()
}

/// [`METAL_CACHE_DIRS`] under this user's `$DARWIN_USER_CACHE_DIR`, resolved; none elsewhere or
/// when the directory cannot be read.
pub fn metal_caches() -> Vec<PathBuf> {
    user_cache_dir()
        .map(|d| metal_caches_in(&d))
        .unwrap_or_default()
}

#[cfg(target_os = "macos")]
fn user_cache_dir() -> Option<PathBuf> {
    let mut buf = vec![0u8; 1024];
    // SAFETY: `confstr` writes at most `buf.len()` bytes, NUL-terminated, and returns the length
    // it needs (0 on error).
    let n = unsafe {
        libc::confstr(
            libc::_CS_DARWIN_USER_CACHE_DIR,
            buf.as_mut_ptr().cast(),
            buf.len(),
        )
    };
    if n == 0 || n > buf.len() {
        return None;
    }
    buf.truncate(n - 1);
    let p = PathBuf::from(String::from_utf8(buf).ok()?);
    std::fs::canonicalize(p).ok()
}

#[cfg(not(target_os = "macos"))]
fn user_cache_dir() -> Option<PathBuf> {
    None
}
