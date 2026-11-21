//! The one usvg conversion of an SVG (6D Decision 13, owner decision 2026-11-15): used by
//! `media.svgCheck`'s throwaway worker and by `media.look`, so a passing check ran exactly the
//! conversion the look runs. It records the font families usvg asks for (`svgFonts`) and
//! refuses every external reference and every embedded image that is not a PNG, JPEG or WebP
//! within the limits, as `SVG_UNSAFE {reason}`.
//!
//! usvg converts and resvg renders recursively, so both run on a thread of [`CONVERT_STACK`]
//! ([`on_convert_stack`]), never on the caller's.

use std::collections::BTreeSet;
use std::sync::{Arc, Mutex, PoisonError};

use fin_core::CoreError;
use serde_json::json;
use usvg::fontdb;

/// The largest embedded (`data:`) image, decoded (as the sanitiser's pre-pass).
pub const MAX_IMAGE_BYTES: usize = 16 * 1024 * 1024;
/// The most pixels an embedded image may have (6D Decision 12's `ImageLimits::max_pixels`).
pub const MAX_IMAGE_PIXELS: u64 = 64_000_000;
/// The stack of the thread usvg converts and resvg renders on: recursion within the
/// sanitiser's `MAX_NESTING` needs under 2 MiB in a debug build (measured, 6D Task 14 review
/// B1), but the calling thread's stack is not ours to know (1 MiB on a Windows main thread).
pub const CONVERT_STACK: usize = 16 * 1024 * 1024;

const GENERIC: [&str; 5] = ["serif", "sans-serif", "monospace", "cursive", "fantasy"];

/// Whether `family` is a CSS generic family (never pinned).
pub fn is_generic_family(family: &str) -> bool {
    GENERIC.iter().any(|g| g.eq_ignore_ascii_case(family))
}

pub(crate) fn unsafe_svg(reason: &str) -> CoreError {
    let reason = &*super::short_reason(reason);
    CoreError::new(
        "SVG_UNSAFE",
        format!("the SVG holds something Finisher does not draw: {reason}"),
    )
    .with_details(json!({ "reason": reason }))
    .with_fix(
        "remove scripts, event attributes, foreignObject and external references (links, \
         external CSS) from the SVG; embed images as data: PNG, JPEG or WebP",
    )
}

/// `f` on a thread of [`CONVERT_STACK`]: `None` when it panicked (or no thread could start).
#[cfg(not(target_family = "wasm"))]
pub fn on_convert_stack<T: Send>(f: impl FnOnce() -> T + Send) -> Option<T> {
    std::thread::scope(|s| {
        std::thread::Builder::new()
            .name("svg-convert".into())
            .stack_size(CONVERT_STACK)
            .spawn_scoped(s, f)
            .ok()?
            .join()
            .ok()
    })
}

/// Where threads do not exist (`wasm`), `f` runs inline. A panic is `None` only where panics
/// unwind (`wasm32-unknown-unknown` aborts); the stack is the runtime's (1 MiB by default).
#[cfg(target_family = "wasm")]
pub fn on_convert_stack<T: Send>(f: impl FnOnce() -> T + Send) -> Option<T> {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(f)).ok()
}

/// The families of one text span as usvg resolved them (after `<use>`, inheritance, style
/// sheets and `inherit`): its named families, or (none named) its generic ones.
fn span_families(font: &usvg::Font) -> Vec<String> {
    let name = |f: &usvg::FontFamily| match f {
        usvg::FontFamily::Named(s) => s.trim().to_string(),
        generic => generic.to_string(),
    };
    let all: Vec<String> = font
        .families()
        .iter()
        .map(name)
        .filter(|s| !s.is_empty())
        .collect();
    let named: Vec<String> = all
        .iter()
        .filter(|f| !is_generic_family(f))
        .cloned()
        .collect();
    if named.is_empty() { all } else { named }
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
/// Every span's families are recorded in `asked` first.
pub(crate) fn pinned_only(asked: Arc<Mutex<BTreeSet<String>>>) -> usvg::FontResolver<'static> {
    usvg::FontResolver {
        select_font: Box::new(move |font, db| {
            asked
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .extend(span_families(font));
            font.families().iter().find_map(|f| match f {
                usvg::FontFamily::Named(name) if !is_generic_family(name) => {
                    db.query(&fontdb::Query {
                        families: &[fontdb::Family::Name(name)],
                        weight: fontdb::Weight(font.weight()),
                        stretch: stretch(font.stretch()),
                        style: style(font.style()),
                    })
                }
                _ => None,
            })
        }),
        select_fallback: Box::new(|_, _, _| None),
    }
}

fn allowed_mime(mime: &str) -> bool {
    matches!(
        mime,
        "image/png" | "image/jpeg" | "image/jpg" | "image/webp"
    )
}

/// What an embedded image's bytes are, when they are a PNG, JPEG or WebP within the limits;
/// else why not.
fn embedded_image(mime: &str, data: Arc<Vec<u8>>) -> Result<usvg::ImageKind, String> {
    if !allowed_mime(&mime.to_ascii_lowercase()) {
        return Err(format!(
            "an embedded image must be PNG, JPEG or WebP (it is {mime:?})"
        ));
    }
    if data.len() > MAX_IMAGE_BYTES {
        return Err("an embedded image is over 16 MiB".into());
    }
    let at = |i: usize, magic: &[u8]| data.get(i..i + magic.len()) == Some(magic);
    let kind = if at(0, b"\x89PNG\r\n\x1a\n") {
        usvg::ImageKind::PNG(data.clone())
    } else if at(0, &[0xFF, 0xD8, 0xFF]) {
        usvg::ImageKind::JPEG(data.clone())
    } else if at(0, b"RIFF") && at(8, b"WEBP") {
        usvg::ImageKind::WEBP(data.clone())
    } else {
        return Err("an embedded image must be PNG, JPEG or WebP (its bytes are not)".into());
    };
    let size = imagesize::blob_size(&data)
        .map_err(|_| "an embedded image's header cannot be read".to_string())?;
    let pixels = (size.width as u64).saturating_mul(size.height as u64);
    if pixels == 0 || pixels > MAX_IMAGE_PIXELS {
        return Err(format!(
            "an embedded image is {}×{} px; at most {MAX_IMAGE_PIXELS} pixels",
            size.width, size.height
        ));
    }
    Ok(kind)
}

/// usvg's `<image>` resolver: `data:` images through [`embedded_image`], nothing by path or
/// URL; the first refusal is kept in `refused`.
pub(crate) fn refusing_resolver(
    refused: Arc<Mutex<Option<String>>>,
) -> usvg::ImageHrefResolver<'static> {
    let keep = |refused: &Mutex<Option<String>>, why: String| {
        refused
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .get_or_insert(why);
    };
    let on_string = refused.clone();
    usvg::ImageHrefResolver {
        resolve_data: Box::new(move |mime, data, _| match embedded_image(mime, data) {
            Ok(kind) => Some(kind),
            Err(why) => {
                keep(&refused, why);
                None
            }
        }),
        resolve_string: Box::new(move |href, _| {
            let shown: String = href.chars().take(80).collect();
            keep(&on_string, format!("an external href ({shown})"));
            None
        }),
    }
}
