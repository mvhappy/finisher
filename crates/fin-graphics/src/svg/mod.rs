//! SVG rasters (6D Decision 13; spec §11.2). The worker sanitises a file first ([`sanitise`],
//! the one pre-pass, `prepass/`: only ever in a worker, fin-node parses no SVG); [`load`] then
//! parses it into
//! a `usvg` tree whose text uses **only the project's pinned faces** ([`font_db`]: never a
//! system font, never a fallback face), and [`raster`] draws it with `resvg` on `tiny-skia` at
//! a size from the raster ladder ([`raster_size`]).
//!
//! An unpinned family draws nothing (no fallback): the worker reports it as a `FONT_UNPINNED`
//! part skip of a drawn layer ([`unpinned`]). SVG rasters are hashed per architecture only
//! (tiny-skia's SIMD paths, Decision 25).
//!
//! [`convert`] is **the one conversion** (`convert.rs`): `media.svgCheck`'s throwaway worker
//! runs it at add, on the same bytes and with the same faces, before any look may (6D Decision
//! 13, owner decision 2026-11-15). Its image resolver takes `data:` PNG, JPEG and WebP within
//! the limits only and nothing by path or URL (`SVG_UNSAFE`), and its font resolver records the
//! families usvg asks for (`svgFonts`).

use std::collections::{BTreeSet, HashSet};
use std::sync::{Arc, Mutex, PoisonError};

use fin_core::{CoreError, FontPin};
use fin_text::FontBytes;
use serde_json::json;
use usvg::fontdb;

mod convert;
mod faces;
pub mod prepass;
mod raster;

pub use convert::{
    CONVERT_STACK, MAX_IMAGE_BYTES, MAX_IMAGE_PIXELS, is_generic_family, on_convert_stack,
};
pub use faces::{Faces, MAX_TEXT_MEMORY, TEXT_CHAR_BYTES, TEXT_CHUNK_BYTES, TEXT_POINT_BYTES};
pub use prepass::{
    MAX_DEPTH, MAX_DRAWN_ELEMENTS, MAX_ELEMENTS, MAX_NESTING, MAX_REFERENCE_EDGES,
    MAX_SELECTOR_COMBINATORS, MAX_STYLE_MATCHES, MAX_TEXT_CHARS, MAX_TEXT_SHAPING, MAX_TREF_SCAN,
    MAX_VARIATION_SETTINGS, NODES_LIMIT, POSITIONED_CHAR_WEIGHT, REFERENCE_COST, SvgFacts,
    TEXT_SPAN_WEIGHT, sanitise, sanitise_for, scan, xml_options,
};
pub use raster::{MAX_RASTER_SIDE, largest_raster, raster, raster_size};

/// usvg's family for text that names none: generic, so nothing pins it.
pub const DEFAULT_FAMILY: &str = "serif";

/// The most characters of a refusal's reason: a reason may quote the file (a `url(…)`, an
/// attribute name, a size, an `href`), and the worker's answer must stay small (a 20 MB `url(`
/// once made it past the job result's limit: `SVG_UNCHECKED {failed}`).
const MAX_REASON_CHARS: usize = 200;

/// `reason`, cut to [`MAX_REASON_CHARS`] characters.
pub(crate) fn short_reason(reason: &str) -> std::borrow::Cow<'_, str> {
    match reason.char_indices().nth(MAX_REASON_CHARS) {
        Some((at, _)) => format!("{}…", &reason[..at]).into(),
        None => reason.into(),
    }
}

pub(crate) fn invalid(reason: &str) -> CoreError {
    let reason = &*short_reason(reason);
    CoreError::new("SVG_INVALID", format!("the SVG cannot be read: {reason}"))
        .with_details(json!({ "reason": reason }))
        .with_fix("export the SVG again from its editor (plain SVG, sizes in px)")
}

/// A font database holding exactly the faces `pins` name whose bytes `fonts` has: each
/// pinned file loaded once, and of a collection only the pinned face indices. Nothing else is
/// ever loaded (no system fonts).
pub fn font_db(fonts: &dyn FontBytes, pins: &[FontPin]) -> fontdb::Database {
    font_db_of(fonts, pins.iter().map(|p| (p.sha256.as_str(), p.face))).0
}

/// [`font_db`] of `(SHA-256, face index)` pairs, and the pairs it loaded, sorted.
pub(crate) fn font_db_of<'a>(
    fonts: &dyn FontBytes,
    faces: impl IntoIterator<Item = (&'a str, u32)>,
) -> (fontdb::Database, Vec<(String, u32)>) {
    let mut loaded = Vec::new();
    let mut db = fontdb::Database::new();
    let mut wanted: Vec<(&str, HashSet<u32>)> = Vec::new();
    for (sha256, face) in faces {
        match wanted.iter_mut().find(|(sha, _)| *sha == sha256) {
            Some((_, faces)) => {
                faces.insert(face);
            }
            None => wanted.push((sha256, HashSet::from([face]))),
        }
    }
    for (sha, faces) in wanted {
        let Some(bytes) = fonts.get(sha) else {
            continue;
        };
        for id in db.load_font_source(fontdb::Source::Binary(Arc::new(bytes))) {
            match db.face(id).map(|f| f.index) {
                Some(index) if faces.contains(&index) => loaded.push((sha.to_string(), index)),
                _ => {
                    db.remove_face(id);
                }
            }
        }
    }
    loaded.sort();
    loaded.dedup();
    (db, loaded)
}

/// The families of `families` (an SVG's `svgFonts`) no pin names: generic families always,
/// named ones no pin's family equals.
pub fn unpinned(families: &[String], pins: &[FontPin]) -> Vec<String> {
    families
        .iter()
        .filter(|f| is_generic_family(f) || !pins.iter().any(|p| p.family == **f))
        .cloned()
        .collect()
}

/// A converted SVG: usvg's tree and the font families its text asked for ([`convert`]).
pub struct Converted {
    pub tree: usvg::Tree,
    /// `svgFonts`, sorted, as written: each laid-out span's named families, or its generic ones
    /// when it names none (usvg's default, `serif`, when it names nothing at all). Empty when no
    /// text is laid out.
    pub fonts: Vec<String>,
}

/// The usvg tree of a (sanitised) SVG, its text laid out with the faces of `pins` alone
/// ([`font_db`]). `SVG_INVALID {reason}` when it does not parse or convert; `SVG_UNSAFE
/// {reason}` for an `<!ENTITY` (refused before parsing), an external reference, or an embedded
/// image that is not a PNG, JPEG or WebP within [`MAX_IMAGE_BYTES`] and [`MAX_IMAGE_PIXELS`].
///
/// Recursive: call it on [`on_convert_stack`].
pub fn convert(
    bytes: &[u8],
    fonts: &dyn FontBytes,
    pins: &[FontPin],
) -> Result<Converted, CoreError> {
    convert_with(bytes, &Faces::new(fonts, pins))
}

/// [`convert`] with `faces` built already (the ones [`sanitise_for`] bounded the text with).
///
/// Recursive: call it on [`on_convert_stack`].
pub fn convert_with(bytes: &[u8], faces: &Faces) -> Result<Converted, CoreError> {
    let text = std::str::from_utf8(bytes).map_err(|_| invalid("the SVG is not UTF-8"))?;
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    if text.contains("<!ENTITY") {
        return Err(convert::unsafe_svg("the SVG declares XML entities"));
    }
    let xml = usvg::roxmltree::ParsingOptions {
        allow_dtd: true,
        nodes_limit: NODES_LIMIT,
        ..usvg::roxmltree::ParsingOptions::default()
    };
    let doc = usvg::roxmltree::Document::parse_with_options(text, xml)
        .map_err(|e| invalid(&format!("malformed XML: {e}")))?;
    let refused: Arc<Mutex<Option<String>>> = Arc::default();
    let asked: Arc<Mutex<BTreeSet<String>>> = Arc::default();
    let opts = usvg::Options {
        font_family: DEFAULT_FAMILY.into(),
        image_href_resolver: convert::refusing_resolver(refused.clone()),
        font_resolver: convert::pinned_only(asked.clone()),
        fontdb: faces.db(),
        ..usvg::Options::default()
    };
    let tree = usvg::Tree::from_xmltree(&doc, &opts);
    if let Some(why) = refused
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .take()
    {
        return Err(convert::unsafe_svg(&why));
    }
    let tree = tree.map_err(|e| invalid(&e.to_string()))?;
    let fonts = std::mem::take(&mut *asked.lock().unwrap_or_else(PoisonError::into_inner));
    Ok(Converted {
        tree,
        fonts: fonts.into_iter().collect(),
    })
}

/// [`convert`]'s tree alone.
pub fn load(
    bytes: &[u8],
    fonts: &dyn FontBytes,
    pins: &[FontPin],
) -> Result<usvg::Tree, CoreError> {
    convert(bytes, fonts, pins).map(|c| c.tree)
}
