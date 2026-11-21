//! `FetchedFonts` for the render worker (Task 5): the pinned font files fetched through
//! `fonts.url`, each checked against its SHA-256 as it goes in; `Session.setFonts` measures
//! with a copy (the bytes are shared, so the JS object stays the caller's to add to and set
//! again). A refusal throws the error object `{code, message, details, fix?}`.

use wasm_bindgen::prelude::*;

use super::session::throw;
use crate::core::fonts;

/// Pinned font files by SHA-256.
#[wasm_bindgen]
#[derive(Default)]
pub struct FetchedFonts(pub(crate) fonts::FetchedFonts);

#[wasm_bindgen]
impl FetchedFonts {
    #[wasm_bindgen(constructor)]
    pub fn new() -> FetchedFonts {
        FetchedFonts::default()
    }

    /// Keeps `bytes` as the file `sha256` (lowercase hex) when they hash to it; else throws
    /// `FONT_FETCH_FAILED {sha256, got, reason: hashMismatch}` or `INVALID_FORMAT`, keeping nothing.
    pub fn insert(&mut self, sha256: &str, bytes: &[u8]) -> Result<(), JsValue> {
        self.0.insert(sha256, bytes).map_err(|e| throw(&e))
    }

    /// Whether the file `sha256` is held.
    pub fn has(&self, sha256: &str) -> bool {
        self.0.has(sha256)
    }

    /// How many files are held.
    #[wasm_bindgen(getter)]
    pub fn size(&self) -> u32 {
        u32::try_from(self.0.len()).unwrap_or(u32::MAX)
    }
}
