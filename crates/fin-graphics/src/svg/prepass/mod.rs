//! The SVG sanitiser's pre-pass (6D Decision 13; spec §11.2): **one function**, [`sanitise`],
//! run only inside the cold, single-use `media.svgCheck` worker (owner decision 2026-11-15:
//! fin-node parses no SVG at all, it only sniffs a leading `<` and stages the bytes) and again by
//! the look's worker before it draws, on bytes a passing check named. It never converts: usvg's
//! conversion and the font-family scan follow it in the same worker, under its time and memory
//! limits, the safety boundary. The pre-pass makes pathological files fail early and cheaply,
//! and refuses as `SVG_UNSAFE {reason}`:
//! 1. an `<!ENTITY` declaration (before parsing), or an internal DTD subset (the scan);
//! 2. the streaming bounds (`scan.rs`, an early refusal before roxmltree, simplecss or the graph
//!    allocate, with references decoded as the parser decodes them; the worker's caps are the
//!    bound): `<` and `=` counts (roxmltree's reservations); style text, declarations,
//!    selectors, rule copies and simplecss's position scans (value terms included); attributes
//!    per element and attribute pairs; namespace-scope work; duplicated ids × references;
//! 3. more than [`NODES_LIMIT`] (500,000) nodes (element, text and comment), here and in the scan;
//! 4. elements nesting deeper than [`MAX_DEPTH`];
//! 5. `<script>`, `<handler>` and `<foreignObject>` in any namespace and case;
//! 6. an `on*` event attribute;
//! 7. an `href` that is neither a local `#id` nor (on `<image>` and `<feImage>`) a `data:` PNG,
//!    JPEG or WebP of at most [`MAX_IMAGE_BYTES`] decoded;
//! 8. a `url(…)` (in any attribute or style sheet) that is not a local `#id`;
//! 9. external CSS: `@import`, or an `xml-stylesheet` instruction;
//! 10. a style-sheet selector with more than `MAX_SELECTOR_COMBINATORS` (16) combinators
//!     (`css.rs`);
//! 11. style sheets costing more than `MAX_STYLE_MATCHES` (50,000,000) selector-matching steps,
//!     a step being one simple selector against one element, weighted by the longest value of
//!     an attribute selectors read: rules × elements first, then simplecss's worst case per rule
//!     and element, both before any selector is matched, then over the `<use>`-expanded tree;
//! 12. more than `MAX_REFERENCE_EDGES` (1,000,000) reference edges, refused as they are built;
//! 13. a reference cycle, through children, `href`, `url(#…)` (attributes, `style`, matched
//!     rules) and paint inherited from an ancestor of a referenced element (`graph.rs`);
//! 14. usvg's tree past [`MAX_ELEMENTS`] (250,000) elements (children and `<use>` copies), and
//!     references making drawing visit more than [`MAX_DRAWN_ELEMENTS`] (1,000,000) elements;
//! 15. elements and references nesting deeper than [`MAX_NESTING`] (320), an element counting 1
//!     and a reference [`REFERENCE_COST`] (4), a paint counted from the depth it is used at;
//! 16. text laying out more than `MAX_TEXT_CHARS` (200,000) weighted characters: a character
//!     counts 1, each element in a text `TEXT_SPAN_WEIGHT` (1) more and each absolutely
//!     positioned character `POSITIONED_CHAR_WEIGHT` (1) more; a `tref` counts all the text
//!     of its target, a `<use>` or reference of a text counts it again (`text.rs`);
//! 17. text taking more than `MAX_TEXT_SHAPING` (15,000,000) shaping steps
//!     (`Σ chunks chars × (spans + chars / 256)`);
//! 18. `tref` lookups visiting more than `MAX_TREF_SCAN` (20,000,000) nodes (`tref`s × nodes);
//! 19. with faces ([`sanitise_for`]: the check's and the look's), text whose layout with them
//!     would take more than `MAX_TEXT_MEMORY` (256 MiB): each character 1,000 B or 16 B per
//!     outline point of its glyph (the larger), each chunk start and each element in a text
//!     2.9 KB more, summed as the characters are (`faces.rs`, #130); a marker's text counts
//!     once per place usvg draws it (`marks.rs`: start and end once a shape, mid at each inner
//!     segment of its path; a `rect`, `circle` or `ellipse` with a text-bearing mid marker is
//!     refused), in this bound and in 16 and 17;
//! 20. a `font-variation-settings` list of more than `MAX_VARIATION_SETTINGS` (16) entries (usvg
//!     copies it into each text span and chunk).
//!
//! What does not parse, or is not an SVG with a size in px, is `SVG_INVALID {reason}`.
//!
//! **A changed rule or limit bumps `fin_media::jobs::SVG_PREPASS_VERSION`**: it is part of every
//! verdict's key, so no verdict of the old rules is reused.

use fin_core::CoreError;
use fin_media::Size;
use serde_json::json;

mod css;
mod graph;
mod marks;
pub mod scan;
mod size;
mod text;

pub use css::{MAX_SELECTOR_COMBINATORS, MAX_STYLE_MATCHES};
pub use graph::MAX_REFERENCE_EDGES;
pub use text::{
    MAX_TEXT_CHARS, MAX_TEXT_SHAPING, MAX_TREF_SCAN, MAX_VARIATION_SETTINGS,
    POSITIONED_CHAR_WEIGHT, TEXT_SPAN_WEIGHT,
};

pub(crate) const SVG_NS: &str = "http://www.w3.org/2000/svg";
/// The largest side of an SVG's size in px (as an image's).
pub(crate) const MAX_DIMENSION: u32 = fin_core::MAX_IMAGE_DIMENSION;

/// The most nodes (elements, text, comments) a parse takes. Measured with the conversion and the
/// 4096² raster (plan 6D Decision 13): 480,000 nodes (240,000 pretty-printed paths) peaked at
/// 254 MB, 900,000 at 362 MB, past what the check's 512 MiB keeps a 1.5× margin for.
pub const NODES_LIMIT: u32 = 500_000;
/// The most elements usvg's tree may hold: the document's and each `<use>`'s copy of its target
/// (usvg copies a `<use>` target; paint servers, masks, patterns and the like are converted once
/// and shared). 250,000 `<use>` copies peaked at 349 MB, 100,000 at 143 MB.
pub const MAX_ELEMENTS: u64 = 250_000;
/// The most elements drawing may visit: every reference (a `<use>`, pattern, mask, marker,
/// filter image) counting its target again, since resvg draws a pattern or mask per element that
/// uses it (a "billion laughs" without entities).
pub const MAX_DRAWN_ELEMENTS: u64 = 1_000_000;
/// The deepest element nesting accepted.
pub const MAX_DEPTH: usize = 256;
pub use super::convert::MAX_IMAGE_BYTES;

/// What a sanitised SVG is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SvgFacts {
    /// The root's size in px (as the probe's `image`).
    pub size: Size,
    /// What the text bound charged all text with the faces ([`sanitise_for`]; 0 without).
    pub text_bytes: u64,
}

/// The parse options of every SVG parse: DTDs allowed (entities are refused before parsing),
/// at most [`NODES_LIMIT`] nodes.
pub fn xml_options<'input>() -> usvg::roxmltree::ParsingOptions<'input> {
    usvg::roxmltree::ParsingOptions {
        allow_dtd: true,
        nodes_limit: NODES_LIMIT,
        ..usvg::roxmltree::ParsingOptions::default()
    }
}

fn refusal(code: &'static str, why: &str, reason: &str, fix: &str) -> CoreError {
    let reason = &*super::short_reason(reason);
    CoreError::new(code, format!("{why}: {reason}"))
        .with_details(json!({ "reason": reason }))
        .with_fix(fix)
}

fn unsafe_svg(reason: &str) -> CoreError {
    refusal(
        "SVG_UNSAFE",
        "the SVG holds something Finisher does not draw",
        reason,
        "remove scripts, event attributes, foreignObject and external references (links, \
         external CSS) from the SVG; embed images as data: PNG, JPEG or WebP",
    )
}

fn invalid_svg(reason: &str) -> CoreError {
    refusal(
        "SVG_INVALID",
        "the SVG cannot be read",
        reason,
        "export the SVG again from its editor (plain SVG, sizes in px)",
    )
}

/// The pre-pass over `text` (6D Decision 13): `SVG_UNSAFE {reason}` for what it refuses,
/// `SVG_INVALID {reason}` for what does not parse. A leading byte-order mark is ignored. It never
/// converts the document (`media.svgCheck` does, after it, in the same throwaway process).
pub fn sanitise(text: &str) -> Result<SvgFacts, CoreError> {
    sanitise_with(text, None)
}

/// [`sanitise`] with the text bound of `faces` too (6D Decision 13, #130): text whose layout with
/// these faces would take more than [`MAX_TEXT_MEMORY`](super::MAX_TEXT_MEMORY) is refused
/// (`SVG_UNSAFE`) before anything is shaped. What `media.svgCheck` and the look run, with the
/// faces they convert with.
pub fn sanitise_for(text: &str, faces: &super::Faces) -> Result<SvgFacts, CoreError> {
    sanitise_with(text, Some(faces))
}

fn sanitise_with(text: &str, faces: Option<&super::Faces>) -> Result<SvgFacts, CoreError> {
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    if text.contains("<!ENTITY") {
        return Err(unsafe_svg("the SVG declares XML entities"));
    }
    scan::check(text).map_err(|why| unsafe_svg(&why))?;
    let doc =
        usvg::roxmltree::Document::parse_with_options(text, xml_options()).map_err(
            |e| match e {
                usvg::roxmltree::Error::NodesLimitReached => {
                    unsafe_svg(&format!("the SVG has more than {NODES_LIMIT} nodes"))
                }
                e => invalid_svg(&format!("malformed XML: {e}")),
            },
        )?;
    let (width, height) = size::root_size(doc.root_element()).map_err(|why| invalid_svg(&why))?;
    prepass(&doc).map_err(|why| unsafe_svg(&why))?;
    let cost = faces
        .filter(|f| !f.is_empty())
        .map(|f| move |c: char| f.char_bytes(c).unwrap_or(0));
    let cost = cost.as_ref().map(|c| c as &dyn Fn(char) -> u64);
    let text_bytes = graph::check(&doc, cost).map_err(|why| unsafe_svg(&why))?;
    Ok(SvgFacts {
        size: Size::new(width, height),
        text_bytes,
    })
}

/// The pre-pass: every node once, in document order.
fn prepass(doc: &usvg::roxmltree::Document) -> Result<(), String> {
    let mut depth = vec![0usize; doc.descendants().count() + 1];
    for node in doc.descendants() {
        if let Some(pi) = node.pi()
            && pi.target.eq_ignore_ascii_case("xml-stylesheet")
        {
            return Err("external CSS (an xml-stylesheet instruction)".into());
        }
        if !node.is_element() {
            continue;
        }
        let d = node.parent().map_or(0, |p| depth[p.id().get_usize()]) + 1;
        depth[node.id().get_usize()] = d;
        if d > MAX_DEPTH {
            return Err(format!("elements nest deeper than {MAX_DEPTH}"));
        }
        let name = node.tag_name().name();
        for refused in ["script", "handler", "foreignObject"] {
            if name.eq_ignore_ascii_case(refused) {
                return Err(format!("a <{refused}> element"));
            }
        }
        if name == "style" {
            let css: String = node.children().filter_map(|c| c.text()).collect();
            check_css(&css)?;
        }
        for a in node.attributes() {
            let local = a.name();
            if local.len() > 2 && local.get(..2).is_some_and(|p| p.eq_ignore_ascii_case("on")) {
                return Err(format!("an event attribute ({local})"));
            }
            if local == "href" {
                check_href(name, a.value())?;
            }
            check_urls(a.value())?;
        }
    }
    Ok(())
}

fn check_css(css: &str) -> Result<(), String> {
    if css.to_ascii_lowercase().contains("@import") {
        return Err("external CSS (@import)".into());
    }
    check_urls(css)
}

/// Every `url(…)` in `value` names a local `#id`.
fn check_urls(value: &str) -> Result<(), String> {
    let lower = value.to_ascii_lowercase();
    let mut at = 0;
    while let Some(i) = lower[at..].find("url(") {
        let start = at + i + 4;
        let end = lower[start..].find(')').map_or(lower.len(), |j| start + j);
        let target = value[start..end].trim().trim_matches(['"', '\'']).trim();
        if !target.starts_with('#') {
            return Err(format!("an external reference (url({target}))"));
        }
        at = end;
    }
    Ok(())
}

/// The mime type of a `data:` URL and its decoded size (at most).
fn data_url(url: &str) -> Option<(String, usize)> {
    let rest = url.trim().get(5..)?;
    let (head, payload) = rest.split_once(',')?;
    let mut parts = head.split(';');
    let mime = parts.next().unwrap_or("").trim().to_ascii_lowercase();
    let base64 = parts.any(|p| p.trim().eq_ignore_ascii_case("base64"));
    let len = payload.bytes().filter(|b| !b.is_ascii_whitespace()).count();
    Some((mime, if base64 { len / 4 * 3 } else { len }))
}

fn allowed_mime(mime: &str) -> bool {
    matches!(
        mime,
        "image/png" | "image/jpeg" | "image/jpg" | "image/webp"
    )
}

fn check_href(element: &str, href: &str) -> Result<(), String> {
    let v = href.trim();
    if v.is_empty() || v.starts_with('#') {
        return Ok(());
    }
    let is_data = v.get(..5).is_some_and(|p| p.eq_ignore_ascii_case("data:"));
    if !is_data || !matches!(element, "image" | "feImage") {
        let shown: String = v.chars().take(80).collect();
        return Err(format!("an external href ({shown})"));
    }
    let (mime, bytes) = data_url(v).ok_or("an embedded image's data: URL is malformed")?;
    if !allowed_mime(&mime) {
        return Err(format!(
            "an embedded image must be PNG, JPEG or WebP (it is {mime:?})"
        ));
    }
    if bytes > MAX_IMAGE_BYTES {
        return Err("an embedded image is over 16 MiB".into());
    }
    Ok(())
}

/// The `#id`s of every `url(#…)` in `value`, `url(` in any case.
pub(crate) fn local_urls(value: &str) -> Vec<&str> {
    let lower = value.to_ascii_lowercase();
    let mut out = Vec::new();
    let mut at = 0;
    while let Some(i) = lower[at..].find("url(") {
        let start = at + i + 4;
        let end = lower[start..].find(')').map_or(lower.len(), |j| start + j);
        let t = value[start..end].trim().trim_matches(['"', '\'']).trim();
        if let Some(id) = t.strip_prefix('#') {
            out.push(id);
        }
        at = end;
    }
    out
}

/// The deepest weighted path through elements and references usvg's recursive conversion and
/// resvg's render may take: an element counts 1, a reference [`REFERENCE_COST`]. Measured in a
/// debug build on a 2 MiB stack (6D Task 14 review B1): plain nesting overflows past ~640
/// elements and each pattern, mask or `<use>` hop costs about 3.5 elements more, so the
/// bound keeps a 2× margin there (and more in release, and on the 16 MiB conversion thread).
pub const MAX_NESTING: u64 = 320;
/// What one reference hop counts towards [`MAX_NESTING`].
pub const REFERENCE_COST: u64 = 4;
