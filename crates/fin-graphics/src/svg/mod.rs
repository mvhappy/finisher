//! SVG rasters (6D Decision 13; spec §11.2). The worker sanitises a file first
//! (`fin_probe::svg::sanitise`, the one sanitiser, also run at add); [`load`] then parses it into
//! a `usvg` tree whose text uses **only the project's pinned faces** ([`font_db`]: never a
//! system font, never a fallback face), and [`raster`] draws it with `resvg` on `tiny-skia` at
//! a size from the raster ladder ([`raster_size`]).
//!
//! An unpinned family draws nothing (no fallback): the worker reports it as a `FONT_UNPINNED`
//! part skip of a drawn layer ([`unpinned`]). SVG rasters are hashed per architecture only
//! (tiny-skia's SIMD paths, Decision 25).
//!
//! `load` is defence in depth behind the sanitiser: its image resolver takes `data:` PNG, JPEG
//! and WebP only and nothing by path or URL.

use std::collections::HashSet;
use std::sync::Arc;

use fin_core::{CoreError, FontPin};
use fin_text::FontBytes;
use serde_json::json;
use usvg::fontdb;

mod raster;

pub use raster::{MAX_RASTER_SIDE, raster, raster_size};

/// usvg's family for text that names none: generic, so nothing pins it (as the sanitiser's).
const DEFAULT_FAMILY: &str = "serif";
/// Element, text and attribute nodes a parse takes at most (as the sanitiser's).
const NODES_LIMIT: u32 = 1_000_000;
const GENERIC: [&str; 5] = ["serif", "sans-serif", "monospace", "cursive", "fantasy"];

fn is_generic(family: &str) -> bool {
    GENERIC.iter().any(|g| g.eq_ignore_ascii_case(family))
}

pub(crate) fn invalid(reason: &str) -> CoreError {
    CoreError::new("SVG_INVALID", format!("the SVG cannot be read: {reason}"))
        .with_details(json!({ "reason": reason }))
        .with_fix("export the SVG again from its editor (plain SVG, sizes in px)")
}

/// A font database holding exactly the faces `pins` name whose bytes `fonts` has: each
/// pinned file loaded once, and of a collection only the pinned face indices. Nothing else is
/// ever loaded (no system fonts).
pub fn font_db(fonts: &dyn FontBytes, pins: &[FontPin]) -> fontdb::Database {
    let mut db = fontdb::Database::new();
    let mut wanted: Vec<(&str, HashSet<u32>)> = Vec::new();
    for p in pins {
        match wanted.iter_mut().find(|(sha, _)| *sha == p.sha256) {
            Some((_, faces)) => {
                faces.insert(p.face);
            }
            None => wanted.push((&p.sha256, HashSet::from([p.face]))),
        }
    }
    for (sha, faces) in wanted {
        let Some(bytes) = fonts.get(sha) else {
            continue;
        };
        for id in db.load_font_source(fontdb::Source::Binary(Arc::new(bytes))) {
            if db.face(id).is_some_and(|f| !faces.contains(&f.index)) {
                db.remove_face(id);
            }
        }
    }
    db
}

/// The families of `families` (an SVG's `svgFonts`) no pin names: generic families always,
/// named ones no pin's family equals.
pub fn unpinned(families: &[String], pins: &[FontPin]) -> Vec<String> {
    families
        .iter()
        .filter(|f| is_generic(f) || !pins.iter().any(|p| p.family == **f))
        .cloned()
        .collect()
}

fn stretch(s: usvg::FontStretch) -> fontdb::Stretch {
    use usvg::FontStretch as F;
    match s {
        F::UltraCondensed => fontdb::Stretch::UltraCondensed,
        F::ExtraCondensed => fontdb::Stretch::ExtraCondensed,
        F::Condensed => fontdb::Stretch::Condensed,
        F::SemiCondensed => fontdb::Stretch::SemiCondensed,
        F::Normal => fontdb::Stretch::Normal,
        F::SemiExpanded => fontdb::Stretch::SemiExpanded,
        F::Expanded => fontdb::Stretch::Expanded,
        F::ExtraExpanded => fontdb::Stretch::ExtraExpanded,
        F::UltraExpanded => fontdb::Stretch::UltraExpanded,
    }
}

fn style(s: usvg::FontStyle) -> fontdb::Style {
    match s {
        usvg::FontStyle::Normal => fontdb::Style::Normal,
        usvg::FontStyle::Italic => fontdb::Style::Italic,
        usvg::FontStyle::Oblique => fontdb::Style::Oblique,
    }
}

/// Text selects a face by its named families only, in order (generic families and usvg's
/// default never match), and a character no selected face has is left out (no fallback).
fn pinned_only() -> usvg::FontResolver<'static> {
    usvg::FontResolver {
        select_font: Box::new(|font, db| {
            font.families().iter().find_map(|f| match f {
                usvg::FontFamily::Named(name) if !is_generic(name) => db.query(&fontdb::Query {
                    families: &[fontdb::Family::Name(name)],
                    weight: fontdb::Weight(font.weight()),
                    stretch: stretch(font.stretch()),
                    style: style(font.style()),
                }),
                _ => None,
            })
        }),
        select_fallback: Box::new(|_, _, _| None),
    }
}

/// `data:` PNG, JPEG and WebP images (by their bytes), nothing by path or URL.
fn data_images_only() -> usvg::ImageHrefResolver<'static> {
    usvg::ImageHrefResolver {
        resolve_data: Box::new(|_, data, _| {
            let at = |i: usize, magic: &[u8]| data.get(i..i + magic.len()) == Some(magic);
            if at(0, b"\x89PNG\r\n\x1a\n") {
                Some(usvg::ImageKind::PNG(data))
            } else if at(0, &[0xFF, 0xD8, 0xFF]) {
                Some(usvg::ImageKind::JPEG(data))
            } else if at(0, b"RIFF") && at(8, b"WEBP") {
                Some(usvg::ImageKind::WEBP(data))
            } else {
                None
            }
        }),
        resolve_string: Box::new(|_, _| None),
    }
}

/// The usvg tree of a (sanitised) SVG, its text laid out with the faces of `pins` alone
/// ([`font_db`]). `SVG_INVALID {reason}` when it does not parse; `SVG_UNSAFE` for an
/// `<!ENTITY` (refused before parsing, as the sanitiser does).
pub fn load(
    bytes: &[u8],
    fonts: &dyn FontBytes,
    pins: &[FontPin],
) -> Result<usvg::Tree, CoreError> {
    let text = std::str::from_utf8(bytes).map_err(|_| invalid("the SVG is not UTF-8"))?;
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    if text.contains("<!ENTITY") {
        return Err(CoreError::new(
            "SVG_UNSAFE",
            "the SVG holds something Finisher does not draw: the SVG declares XML entities",
        )
        .with_details(json!({ "reason": "the SVG declares XML entities" })));
    }
    let xml = usvg::roxmltree::ParsingOptions {
        allow_dtd: true,
        nodes_limit: NODES_LIMIT,
        ..usvg::roxmltree::ParsingOptions::default()
    };
    let doc = usvg::roxmltree::Document::parse_with_options(text, xml)
        .map_err(|e| invalid(&format!("malformed XML: {e}")))?;
    let opts = usvg::Options {
        font_family: DEFAULT_FAMILY.into(),
        image_href_resolver: data_images_only(),
        font_resolver: pinned_only(),
        fontdb: Arc::new(font_db(fonts, pins)),
        ..usvg::Options::default()
    };
    usvg::Tree::from_xmltree(&doc, &opts).map_err(|e| invalid(&e.to_string()))
}
