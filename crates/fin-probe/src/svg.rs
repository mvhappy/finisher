//! SVG: the root `<svg>`'s `width`, `height` and `viewBox`, in px, then the sanitiser's pre-pass
//! ([`sanitise`], 6D Decision 13: `svg_sanitise.rs`), which refuses what a file may not hold.
//! Nothing here converts, renders or follows references: `finisherd` sends an SVG that passes to
//! `media.svgCheck`, the throwaway worker that converts it and reports its font families. A
//! DOCTYPE is accepted, but an `<!ENTITY` declaration is refused before parsing: entity
//! expansion is the "billion laughs" bomb (a few hundred KB expanding to gigabytes), and SVGs
//! do not need entities.
//!
//! What is not an SVG at all (not XML, another root, no size in px) is `UNSUPPORTED_CONTAINER`,
//! as before 6D; an SVG the pre-pass refuses is `SVG_UNSAFE`, one that does not parse
//! `SVG_INVALID`, each with `details.reason` and `details.path`.

use std::path::Path;

use fin_core::{AssetKind, CoreError, ImageInfo};
use serde_json::json;

use crate::{MAX_DIMENSION, Probe, absolute, unsupported};

pub use crate::svg_css::{MAX_SELECTOR_COMBINATORS, MAX_STYLE_MATCHES};
pub use crate::svg_sanitise::{
    MAX_DEPTH, MAX_IMAGE_BYTES, MAX_NESTING, NODES_LIMIT, REFERENCE_COST, SvgFacts, sanitise,
    xml_options,
};
pub use crate::svg_text::{
    MAX_TEXT_CHARS, MAX_TEXT_SHAPING, MAX_TREF_SCAN, POSITIONED_CHAR_WEIGHT, TEXT_SPAN_WEIGHT,
};

pub(crate) const SVG_NS: &str = "http://www.w3.org/2000/svg";

/// A `width` or `height`: px (a non-negative number, unitless or `px`), or a percentage,
/// which is of the viewport and so says nothing about the image's own size.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Length {
    Px(f64),
    Percent,
}

/// `Err` names what is wrong.
fn length(v: &str) -> Result<Length, String> {
    let v = v.trim();
    if let Some(num) = v.strip_suffix('%')
        && num.trim_end().parse::<f64>().is_ok_and(f64::is_finite)
    {
        return Ok(Length::Percent);
    }
    let num = v.strip_suffix("px").unwrap_or(v).trim_end();
    match num.parse::<f64>() {
        Ok(n) if n.is_finite() && n >= 0.0 => Ok(Length::Px(n)),
        _ => Err(format!("size {v:?} is not in px")),
    }
}

/// `min-x min-y width height`, separated by spaces and/or commas; width and height > 0.
fn view_box(v: &str) -> Result<(f64, f64), String> {
    let parts: Vec<&str> = v
        .split(|c: char| c == ',' || c.is_ascii_whitespace())
        .filter(|p| !p.is_empty())
        .collect();
    let nums: Option<Vec<f64>> = parts
        .iter()
        .map(|p| p.parse::<f64>().ok().filter(|n| n.is_finite()))
        .collect();
    match nums.as_deref() {
        Some(&[_, _, w, h]) if w > 0.0 && h > 0.0 => Ok((w, h)),
        _ => Err(format!(
            "viewBox {v:?} is not four numbers with a positive size"
        )),
    }
}

fn px(v: f64) -> Option<u32> {
    let r = (v + 0.5).floor();
    (r >= 1.0 && r <= f64::from(u32::MAX)).then_some(r as u32)
}

/// The size `width`/`height` give, else what `viewBox` gives (a single one of `width` and
/// `height` scales the `viewBox`'s aspect ratio, as browsers do). A percentage defers to the
/// `viewBox`; with no `viewBox` it is not a size.
fn size(
    width: Option<Length>,
    height: Option<Length>,
    vb: Option<(f64, f64)>,
) -> Result<(f64, f64), &'static str> {
    let percent = |l: Option<Length>| l == Some(Length::Percent);
    if vb.is_none() && (percent(width) || percent(height)) {
        return Err("a size in % is not in px and there is no viewBox");
    }
    let px = |l: Option<Length>| match l {
        Some(Length::Px(n)) => Some(n),
        _ => None,
    };
    match (px(width), px(height), vb) {
        (Some(w), Some(h), _) => Ok((w, h)),
        (Some(w), None, Some((vw, vh))) => Ok((w, w * vh / vw)),
        (None, Some(h), Some((vw, vh))) => Ok((h * vw / vh, h)),
        (None, None, Some(vb)) => Ok(vb),
        _ => Err("no width and height or viewBox"),
    }
}

/// The root's size in px, or why it has none (the probe's `UNSUPPORTED_CONTAINER` reason).
pub(crate) fn root_size(root: roxmltree::Node) -> Result<(u32, u32), String> {
    let tag = root.tag_name();
    if tag.name() != "svg" || tag.namespace().is_some_and(|ns| ns != SVG_NS) {
        return Err("the XML root is not <svg>".into());
    }
    let attr = |name: &str| root.attribute(name).map(length).transpose();
    let width = attr("width")?;
    let height = attr("height")?;
    let vb = root.attribute("viewBox").map(view_box).transpose()?;
    let (w, h) = size(width, height, vb).map_err(String::from)?;
    let (Some(width), Some(height)) = (px(w), px(h)) else {
        return Err("the SVG has no pixels".into());
    };
    if width > MAX_DIMENSION || height > MAX_DIMENSION {
        return Err(crate::too_large(width, height));
    }
    Ok((width, height))
}

pub(crate) fn probe(text: &str, path: &Path) -> Result<Probe, CoreError> {
    if text.contains("<!ENTITY") {
        return Err(unsupported(path, "the SVG declares XML entities"));
    }
    let doc = roxmltree::Document::parse_with_options(text, xml_options())
        .map_err(|e| unsupported(path, &format!("malformed XML: {e}")))?;
    let (width, height) = root_size(doc.root_element()).map_err(|why| unsupported(path, &why))?;
    drop(doc);
    let facts = sanitise(text).map_err(|mut e| {
        e.details["path"] = json!(absolute(path).to_string_lossy());
        e
    })?;
    debug_assert_eq!((facts.size.width, facts.size.height), (width, height));
    Ok(Probe {
        image: Some(ImageInfo { width, height }),
        ..Probe::of(AssetKind::Svg)
    })
}
