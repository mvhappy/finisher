//! Fonts for the browser (6F Task 5, Decision 18): the pinned font files the client fetched
//! through `fonts.url`, by SHA-256, as `fin-text`'s [`FontBytes`].
//!
//! - **Only checked bytes.** [`FetchedFonts::insert`] keeps a file only when its SHA-256 is the
//!   name it was fetched by (`FONT_FETCH_FAILED {sha256, got, reason: hashMismatch}` otherwise,
//!   as the server's own fetcher answers a mismatch), so a layout measured here is one measured
//!   with the pinned bytes, as natively.
//! - **Names, not paths.** A name is 64 lowercase hex digits (`INVALID_FORMAT` otherwise), the
//!   form a pin records.
//! - **Shared bytes.** A clone shares every file (`Arc`), so the render worker can keep adding
//!   to its set and hand the session a copy each time.
//!
//! The session measures with `fin_text::Measurer` over these bytes ([`Session::set_fonts`]):
//! a pinned file not fetched leaves its captions unmeasured with the faces missing, as natively.
//!
//! [`Session::set_fonts`]: crate::core::session::Session::set_fonts

use std::collections::BTreeMap;
use std::sync::Arc;

use fin_core::CoreError;
use fin_text::FontBytes;
use serde_json::json;
use sha2::{Digest, Sha256};

/// Pinned font files by SHA-256 (lowercase hex), each checked against its name.
#[derive(Clone, Default)]
pub struct FetchedFonts {
    files: BTreeMap<String, Arc<[u8]>>,
}

impl std::fmt::Debug for FetchedFonts {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_list().entries(self.files.keys()).finish()
    }
}

/// Whether `s` is a SHA-256 as a pin records it: 64 lowercase hex digits.
fn is_sha256(s: &str) -> bool {
    s.len() == 64
        && s.bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

/// SHA-256 of `bytes`, lowercase hex.
pub fn sha256_hex(bytes: &[u8]) -> String {
    let digest = Sha256::digest(bytes);
    let mut out = String::with_capacity(64);
    for b in digest {
        out.push(char::from(b"0123456789abcdef"[usize::from(b >> 4)]));
        out.push(char::from(b"0123456789abcdef"[usize::from(b & 15)]));
    }
    out
}

impl FetchedFonts {
    pub fn new() -> FetchedFonts {
        FetchedFonts::default()
    }

    /// Keeps `bytes` as the file `sha256` when they hash to it. Errors, keeping nothing:
    /// `INVALID_FORMAT` (not a SHA-256 in lowercase hex), `FONT_FETCH_FAILED {sha256, got,
    /// reason: hashMismatch}`. The same bytes again are a no-op.
    pub fn insert(&mut self, sha256: &str, bytes: impl Into<Arc<[u8]>>) -> Result<(), CoreError> {
        if !is_sha256(sha256) {
            return Err(CoreError::new(
                "INVALID_FORMAT",
                "a font file is named by its SHA-256: 64 lowercase hex digits",
            )
            .with_details(json!({ "what": "sha256", "reason": sha256 }))
            .with_fix("pass the sha256 the project's font pin records"));
        }
        let bytes = bytes.into();
        let got = sha256_hex(&bytes);
        if got != sha256 {
            return Err(CoreError::new(
                "FONT_FETCH_FAILED",
                format!("the bytes fetched for font file {sha256} hash to {got}"),
            )
            .with_details(json!({ "sha256": sha256, "got": got, "reason": "hashMismatch" }))
            .with_fix("fetch the file again through a new fonts.url; captions using it stay unmeasured until then"));
        }
        self.files.entry(got).or_insert(bytes);
        Ok(())
    }

    /// Whether the file `sha256` is held.
    pub fn has(&self, sha256: &str) -> bool {
        self.files.contains_key(sha256)
    }

    /// The SHA-256 of every file held, in order.
    pub fn shas(&self) -> impl Iterator<Item = &str> {
        self.files.keys().map(String::as_str)
    }

    pub fn len(&self) -> usize {
        self.files.len()
    }

    pub fn is_empty(&self) -> bool {
        self.files.is_empty()
    }
}

impl FontBytes for FetchedFonts {
    fn get(&self, sha256: &str) -> Option<Arc<[u8]>> {
        self.files.get(sha256).cloned()
    }
}
