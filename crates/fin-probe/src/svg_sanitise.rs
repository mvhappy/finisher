//! The SVG sanitiser (6D Decision 13; spec §11.2): **one function**, [`sanitise`], run at
//! `asset.add` (through the probe, in-process in `fin-node`) and again by the worker before it
//! rasterises, since a file can change after add. The asset file is never changed.
//!
//! Two passes over one `roxmltree` parse:
//! 1. **A pre-pass** that refuses, as `SVG_UNSAFE {reason}`: `<!ENTITY` (before parsing),
//!    more than [`NODES_LIMIT`] nodes or nesting deeper than [`MAX_DEPTH`], `<script>`,
//!    `<handler>` and `<foreignObject>` in any namespace, `on*` event attributes, any `href` that
//!    is neither a local `#id` nor (on `<image>` and `<feImage>`) a `data:` PNG, JPEG or WebP of
//!    at most [`MAX_IMAGE_BYTES`], any `url(…)` that is not local, `@import` and the
//!    `xml-stylesheet` instruction (external CSS), and references (`<use>`, `url(#…)`, `href`)
//!    that cycle, expand the document past [`NODES_LIMIT`] (a "billion laughs" without
//!    entities) or nest past [`MAX_NESTING`] (usvg converts and resvg renders recursively).
//! 2. **A `usvg` conversion**, on a thread of [`CONVERT_STACK`], with a resolver that refuses every external reference again and
//!    takes `data:` images only when their bytes are a PNG, JPEG or WebP of at most
//!    [`MAX_IMAGE_PIXELS`] (6D Decision 12's limit). What usvg cannot convert, or what is not
//!    an SVG with a size in px, is `SVG_INVALID {reason}`.
//!
//! The answer is the root's size and the font families usvg asks for when it lays the text out
//! (`svgFonts`, recorded by its font resolver, which selects nothing): the probe reports them and `asset.probe` with a project refuses an SVG whose families are not all
//! pinned (`FONT_UNPINNED`); the worker draws text with pinned faces only.
//!
//! usvg is built with its `text` feature (no system fonts: the database is empty) so the
//! families come from its own resolution, after `<use>`, inheritance, style sheets and
//! `inherit`; text in `fin-node` is never shaped, since no face is ever selected.

use std::collections::{BTreeSet, HashMap};
use std::sync::{Arc, Mutex, PoisonError};
use std::thread;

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
/// The most pixels an embedded image may have (6D Decision 12's `ImageLimits::max_pixels`).
pub const MAX_IMAGE_PIXELS: u64 = 64_000_000;
/// The family usvg gives text that names none (its `Options::font_family`; generic, so nothing
/// pins it). `fin-graphics` sets the same.
pub const DEFAULT_FAMILY: &str = "serif";

const GENERIC: [&str; 5] = ["serif", "sans-serif", "monospace", "cursive", "fantasy"];
/// The stack of the thread usvg converts on: recursion within [`MAX_NESTING`] needs under
/// 2 MiB in a debug build (measured, 6D Task 14 review B1), but the calling thread's stack is
/// not ours to know (1 MiB on a Windows main thread), so the conversion never runs on it.
pub const CONVERT_STACK: usize = 16 * 1024 * 1024;

/// What a sanitised SVG is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SvgFacts {
    /// The root's size in px (as the probe's `image`).
    pub size: Size,
    /// The font families its text names, sorted, as written (as usvg resolved them: [`sanitise`]); empty
    /// when it has no text.
    pub fonts: Vec<String>,
}

/// Whether `family` is a CSS generic family (never pinned).
pub fn is_generic_family(family: &str) -> bool {
    GENERIC.iter().any(|g| g.eq_ignore_ascii_case(family))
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

/// Sanitises `text` (6D Decision 13): `SVG_UNSAFE {reason}` for what it refuses, `SVG_INVALID
/// {reason}` for what does not parse or convert. A leading byte-order mark is ignored.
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
    expansion(&doc).map_err(|why| unsafe_svg(&why))?;
    let fonts = convert(&doc)?;
    Ok(SvgFacts {
        size: Size::new(width, height),
        fonts,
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
fn local_urls(value: &str) -> Vec<&str> {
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

/// The local `#id`s a node references: `href`s and `url(#…)`s in its attributes (its `style`
/// included).
fn references<'a>(node: roxmltree::Node<'a, '_>) -> impl Iterator<Item = &'a str> {
    let link = node.tag_name().name() == "a";
    node.attributes().flat_map(move |a| {
        let v = a.value();
        // An `<a>`'s link is navigation, which nothing draws.
        let href = (a.name() == "href" && !link)
            .then(|| v.trim().strip_prefix('#'))
            .flatten();
        href.into_iter().chain(local_urls(v))
    })
}

/// The deepest weighted path through elements and references usvg's recursive conversion and
/// resvg's render may take: an element counts 1, a reference [`REFERENCE_COST`]. Measured in a
/// debug build on a 2 MiB stack (6D Task 14 review B1): plain nesting overflows past ~640
/// elements and each pattern, mask or `<use>` hop costs about 3.5 elements more, so the
/// bound keeps a 2× margin there (and more in release, and on the 16 MiB conversion thread).
pub const MAX_NESTING: u64 = 320;
/// What one reference hop counts towards [`MAX_NESTING`].
pub const REFERENCE_COST: u64 = 4;

/// Refuses references that cycle, expand the document past [`NODES_LIMIT`] elements (an
/// element counts once, plus its children, plus what it references each time it is
/// referenced), or nest deeper than [`MAX_NESTING`] (the longest weighted path through
/// children and references; a `<style>` sheet's `url(#…)` targets are not tied to elements
/// here, so each distinct one is assumed to lengthen the longest path by itself).
/// Iterative, so no input can exhaust the stack.
fn expansion(doc: &roxmltree::Document) -> Result<(), String> {
    let n = doc.descendants().count() + 1;
    let mut ids: HashMap<&str, roxmltree::Node> = HashMap::new();
    for e in doc.descendants().filter(roxmltree::Node::is_element) {
        if let Some(id) = e.attribute("id") {
            ids.entry(id).or_insert(e);
        }
    }
    let edges = |node: roxmltree::Node<'_, '_>| -> Vec<(usize, bool)> {
        let children = node
            .children()
            .filter(roxmltree::Node::is_element)
            .map(|c| (c.id().get_usize(), false));
        let refs = references(node)
            .filter_map(|id| ids.get(id))
            .map(|t| (t.id().get_usize(), true));
        children.chain(refs).collect()
    };
    let index: HashMap<usize, roxmltree::Node> =
        doc.descendants().map(|n| (n.id().get_usize(), n)).collect();
    let limit = u64::from(NODES_LIMIT);
    let (mut mark, mut cost, mut depth) = (vec![0u8; n], vec![0u64; n], vec![0u64; n]);
    let root = doc.root_element().id().get_usize();
    let mut stack = vec![(root, false)];
    while let Some((i, exit)) = stack.pop() {
        let node = index[&i];
        if exit {
            let (mut total, mut deepest) = (1u64, 1u64);
            for (e, is_ref) in edges(node) {
                total = total.saturating_add(cost[e]);
                let hop = if is_ref { REFERENCE_COST } else { 1 };
                deepest = deepest.max(depth[e].saturating_add(hop));
            }
            if total > limit {
                return Err(format!(
                    "the SVG expands to more than {NODES_LIMIT} elements through references"
                ));
            }
            (cost[i], depth[i], mark[i]) = (total, deepest, 2);
            continue;
        }
        if mark[i] != 0 {
            continue;
        }
        mark[i] = 1;
        stack.push((i, true));
        for (e, _) in edges(node) {
            match mark[e] {
                1 => return Err("references form a cycle".into()),
                2 => {}
                _ => stack.push((e, false)),
            }
        }
    }
    // A style sheet's `url(#…)` may apply anywhere: a path may hop to each distinct target it
    // names once (a second visit would be a cycle, which usvg breaks), and go on as deep as
    // that target goes.
    let mut sheet_refs: Vec<usize> = doc
        .descendants()
        .filter(|n| n.is_element() && n.tag_name().name() == "style")
        .flat_map(|n| n.children().filter_map(|c| c.text()))
        .flat_map(local_urls)
        .filter_map(|id| ids.get(id).map(|t| t.id().get_usize()))
        .collect();
    sheet_refs.sort_unstable();
    sheet_refs.dedup();
    let worst = sheet_refs.iter().fold(depth[root], |w, &t| {
        w.saturating_add(REFERENCE_COST).saturating_add(depth[t])
    });
    if worst > MAX_NESTING {
        return Err(format!(
            "elements and references nest deeper than {MAX_NESTING} (an element counts 1, a \
             reference {REFERENCE_COST})"
        ));
    }
    Ok(())
}

/// `f` on a thread of [`CONVERT_STACK`]: `None` when it panicked (or no thread could start).
pub fn on_convert_stack<T: Send>(f: impl FnOnce() -> T + Send) -> Option<T> {
    thread::scope(|s| {
        thread::Builder::new()
            .name("svg-convert".into())
            .stack_size(CONVERT_STACK)
            .spawn_scoped(s, f)
            .ok()?
            .join()
            .ok()
    })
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

/// The usvg conversion, on its own stack, refusing every external reference and every embedded
/// image that is not a PNG, JPEG or WebP within the limits. Answers the font families usvg asks
/// for: its font resolver records each span's families and selects nothing (no fonts are loaded
/// here), so the list is exactly what text that is drawn uses.
fn convert(doc: &roxmltree::Document) -> Result<Vec<String>, CoreError> {
    on_convert_stack(|| {
        let refused: Arc<Mutex<Option<String>>> = Arc::default();
        let asked: Arc<Mutex<BTreeSet<String>>> = Arc::default();
        let record = asked.clone();
        let opts = usvg::Options {
            font_family: DEFAULT_FAMILY.into(),
            image_href_resolver: refusing_resolver(refused.clone()),
            font_resolver: usvg::FontResolver {
                select_font: Box::new(move |font, _| {
                    record
                        .lock()
                        .unwrap_or_else(PoisonError::into_inner)
                        .extend(span_families(font));
                    None
                }),
                select_fallback: Box::new(|_, _, _| None),
            },
            ..usvg::Options::default()
        };
        let converted = usvg::Tree::from_xmltree(doc, &opts);
        if let Some(why) = refused
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .take()
        {
            return Err(unsafe_svg(&why));
        }
        converted.map_err(|e| invalid_svg(&e.to_string()))?;
        let fonts = std::mem::take(&mut *asked.lock().unwrap_or_else(PoisonError::into_inner));
        Ok(fonts.into_iter().collect())
    })
    .unwrap_or_else(|| Err(invalid_svg("the SVG could not be converted (usvg failed)")))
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

/// usvg's `<image>` resolver for every SVG Finisher reads: `data:` images through
/// [`embedded_image`], nothing else; the first refusal is kept in `refused`.
fn refusing_resolver(refused: Arc<Mutex<Option<String>>>) -> usvg::ImageHrefResolver<'static> {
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
