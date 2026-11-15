//! The SVG sanitiser's pre-pass (6D Decision 13; spec §11.2): **one function**, [`sanitise`],
//! run at `asset.probe` (in-process in `fin-node`) and again by the worker, in `media.svgCheck`
//! and before every look's raster, since a file can change after add. The asset file is never
//! changed. It never converts: **usvg's conversion and the font-family scan run only in the
//! cold, single-use `media.svgCheck` worker** (owner decision 2026-11-15), the safety boundary;
//! this pre-pass is defence in depth, cheap and iterative, and refuses as `SVG_UNSAFE {reason}`:
//! 1. an `<!ENTITY` declaration (before parsing);
//! 2. more than [`NODES_LIMIT`] nodes (element, text and attribute);
//! 3. elements nesting deeper than [`MAX_DEPTH`];
//! 4. `<script>`, `<handler>` and `<foreignObject>` in any namespace and case;
//! 5. an `on*` event attribute;
//! 6. an `href` that is neither a local `#id` nor (on `<image>` and `<feImage>`) a `data:` PNG,
//!    JPEG or WebP of at most [`MAX_IMAGE_BYTES`] decoded;
//! 7. a `url(…)` (in any attribute or style sheet) that is not a local `#id`;
//! 8. external CSS: `@import`, or an `xml-stylesheet` instruction;
//! 9. a style-sheet selector with more than `MAX_SELECTOR_COMBINATORS` (16) combinators
//!    (`svg_css.rs`);
//! 10. style sheets costing more than `MAX_STYLE_MATCHES` (50,000,000) selector-matching steps:
//!     rules × elements first, then simplecss's worst case per rule and element, both before
//!     any selector is matched, then over the `<use>`-expanded tree;
//! 11. a reference cycle, through children, `href`, `url(#…)` (attributes, `style`, matched
//!     rules) and paint inherited from an ancestor of a referenced element (`svg_graph.rs`);
//! 12. references expanding the document past [`NODES_LIMIT`] elements;
//! 13. elements and references nesting deeper than [`MAX_NESTING`] (320), an element counting 1
//!     and a reference [`REFERENCE_COST`] (4), a paint counted from the depth it is used at;
//! 14. text laying out more than `MAX_TEXT_CHARS` (40,000) weighted characters: a character
//!     counts 1, each element in a text `TEXT_SPAN_WEIGHT` (1) more and each absolutely
//!     positioned character `POSITIONED_CHAR_WEIGHT` (1) more; a `tref` counts all the text
//!     of its target, a `<use>` or reference of a text counts it again (`svg_text.rs`);
//! 15. text taking more than `MAX_TEXT_SHAPING` (15,000,000) shaping steps
//!     (`Σ chunks chars × (spans + chars / 256)`);
//! 16. `tref` lookups visiting more than `MAX_TREF_SCAN` (20,000,000) nodes (`tref`s × nodes).
//!
//! What does not parse, or is not an SVG with a size in px, is `SVG_INVALID {reason}`.

use fin_core::CoreError;
use fin_media::Size;
use serde_json::json;

/// Element, text and attribute nodes a parse takes at most, and the most elements references
/// may expand the document to.
pub const NODES_LIMIT: u32 = 1_000_000;
/// The deepest element nesting accepted.
pub const MAX_DEPTH: usize = 256;
/// The largest embedded (`data:`) image, decoded.
pub const MAX_IMAGE_BYTES: usize = 16 * 1024 * 1024;

/// What a sanitised SVG is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SvgFacts {
    /// The root's size in px (as the probe's `image`).
    pub size: Size,
}

/// The parse options of every SVG parse: DTDs allowed (entities are refused before parsing),
/// at most [`NODES_LIMIT`] nodes.
pub fn xml_options<'input>() -> roxmltree::ParsingOptions<'input> {
    roxmltree::ParsingOptions {
        allow_dtd: true,
        nodes_limit: NODES_LIMIT,
        ..roxmltree::ParsingOptions::default()
    }
}

fn refusal(code: &'static str, why: &str, reason: &str, fix: &str) -> CoreError {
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
/// converts the document (`media.svgCheck` does, in its own process).
pub fn sanitise(text: &str) -> Result<SvgFacts, CoreError> {
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    if text.contains("<!ENTITY") {
        return Err(unsafe_svg("the SVG declares XML entities"));
    }
    let doc =
        roxmltree::Document::parse_with_options(text, xml_options()).map_err(|e| match e {
            roxmltree::Error::NodesLimitReached => {
                unsafe_svg(&format!("the SVG has more than {NODES_LIMIT} nodes"))
            }
            e => invalid_svg(&format!("malformed XML: {e}")),
        })?;
    let (width, height) =
        crate::svg::root_size(doc.root_element()).map_err(|why| invalid_svg(&why))?;
    prepass(&doc).map_err(|why| unsafe_svg(&why))?;
    crate::svg_graph::check(&doc).map_err(|why| unsafe_svg(&why))?;
    Ok(SvgFacts {
        size: Size::new(width, height),
    })
}

/// The pre-pass: every node once, in document order.
fn prepass(doc: &roxmltree::Document) -> Result<(), String> {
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
