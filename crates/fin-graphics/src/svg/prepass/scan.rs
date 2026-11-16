//! The pre-pass's streaming bounds (6D Task 14 review of 34c18953, owner decision 2026-11-15:
//! "the check must be lighter"): **one pass over the bytes, before roxmltree, simplecss or the
//! reference graph allocate anything**, that refuses `SVG_UNSAFE` what would make them blow up,
//! in milliseconds and with memory only for a stack of [`MAX_DEPTH`] and one counter per id.
//!
//! **It is an early refusal, not the bound** (re-review of fd583fd4, S5): what it misjudges
//! still meets the check worker's caps (its time limit and address space), which are. It reads
//! the bytes as the parsers will: character and predefined entity references are decoded as
//! roxmltree decodes them (`scan/refs.rs`; `&#58;` is a `:` to simplecss, `&#97;` the id `a`),
//! and an internal DTD subset is refused (entities are, so it has no use left, and a quote in
//! one of its comments could make the scan skip the document). The costs it bounds are inside
//! the parsers themselves, so they are bounded by what the text shows on its face (an
//! over-approximation: strings and comments in CSS are not told apart):
//! - **roxmltree's reservations**: a node per `<` and an attribute per `=` in the whole text
//!   ([`MAX_MARKUP`], [`MAX_EQUALS`]), whatever they are, before it reads a byte;
//! - **roxmltree's attributes**: each new attribute is compared with every earlier one of its
//!   element, so an element of `a` attributes costs `a²/2` ([`MAX_ATTRIBUTES`] per element,
//!   [`MAX_ATTRIBUTE_PAIRS`] in all);
//! - **roxmltree's namespaces**: an element resolves its name and each prefixed attribute against
//!   every namespace in scope, and one that declares `k` copies its parent's `s` with a scan each,
//!   `k² + s·k + s²/2` ([`MAX_NAMESPACE_WORK`]);
//! - **simplecss's parse**: a selector list's declarations are cloned into a rule per selector
//!   ([`MAX_RULE_DECLARATIONS`]: Σ selectors × declarations of each block), and every error it
//!   meets builds a text position by scanning from the start of its text, so a text costs its
//!   bytes plus the offset of each error ([`MAX_CSS_SCAN`]; `scan/css.rs`: each `:`, each `{` and
//!   each value term that ends in an error, re-review of fd583fd4 S1); [`MAX_SELECTORS`],
//!   [`MAX_DECLARATIONS`] and [`MAX_STYLE_BYTES`] bound what it keeps;
//! - **the reference graph**: an id names every element that carries it, so `<use>`s and other
//!   references of a duplicated id are edges to each one ([`MAX_DUPLICATE_ID_REFERENCES`]:
//!   duplicates × references; `graph.rs` also caps the edges it builds);
//! - and, as the later rules do, more than [`NODES_LIMIT`] elements and nesting deeper than
//!   [`MAX_DEPTH`], here before the parse allocates for them.
//!
//! Each bound was set from measurements (plan 6D Decision 13): the benign exports measured stay
//! at least 3× under it, most 10× or more (2,400 Illustrator `.cls-N` rules on 20,000 paths scan
//! 3.6 × 10⁸ bytes, 1,000 four-declaration stroked classes 2.6 × 10⁸; an Inkscape document of
//! 20,000 paths with 12-declaration `style`s holds 4.2 MB of style text, 240,000 declarations,
//! scans 4.4 × 10⁷, and makes 4.8 × 10⁵ namespace lookups and 2 × 10⁵ attribute pairs; a 5,000-
//! label chart and the review corpora's accepted files touch none of them). The exception: 2,400
//! stroked classes scan 1.5 × 10⁹, accepted (the old cost model refused them).

use std::collections::HashMap;

use super::{MAX_DEPTH, NODES_LIMIT};

mod css;
mod refs;

use css::{Css, style_attribute, urls};
use refs::{decode, decode_attribute};

/// The most bytes of style text: every `<style>`'s content and every `style` attribute.
pub const MAX_STYLE_BYTES: u64 = 32 << 20;
/// The most declarations (each `:` in style text counts one).
pub const MAX_DECLARATIONS: u64 = 2_000_000;
/// The most selectors in style sheets (each item of a selector list counts one).
pub const MAX_SELECTORS: u64 = 50_000;
/// The most declarations simplecss copies into rules: Σ over blocks, selectors × declarations.
pub const MAX_RULE_DECLARATIONS: u64 = 500_000;
/// The most simplecss text-position work: Σ over style texts, its bytes and the offset of each
/// error it meets (each `:`, `{` and value term ending in an error; `scan/css.rs`).
pub const MAX_CSS_SCAN: u64 = 2_000_000_000;
/// The most attributes on one element.
pub const MAX_ATTRIBUTES: u64 = 1_000;
/// The most attribute comparisons roxmltree's duplicate check makes: Σ over elements `a(a−1)/2`.
pub const MAX_ATTRIBUTE_PAIRS: u64 = 20_000_000;
/// The most namespace-scope work roxmltree does (see the module doc).
pub const MAX_NAMESPACE_WORK: u64 = 20_000_000;
/// The most edges duplicated ids can make: elements whose id another element already has, times
/// references (`href`s and `url(`s).
pub const MAX_DUPLICATE_ID_REFERENCES: u64 = 10_000_000;
/// The most `<` in the text: roxmltree reserves a node for each (72 B) before it parses.
pub const MAX_MARKUP: u64 = 2_000_000;
/// The most `=` in the text: roxmltree reserves an attribute for each (72 B) before it parses.
/// 4,000,000 reserve 288 MB of address space; an Inkscape-like map of 200,000 paths with 10
/// attributes each holds 2,000,000 (follow-up review of 6b3cffbb: it was refused at 2,000,000).
pub const MAX_EQUALS: u64 = 4_000_000;

/// What the scan counted, for the measurements (and tests) that set the bounds.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct Counts {
    pub elements: u64,
    pub style_bytes: u64,
    pub declarations: u64,
    pub selectors: u64,
    pub rule_declarations: u64,
    pub css_scan: u64,
    /// Σ of simplecss's error offsets (its row counts) and of their distances back to a line's
    /// start (its column walks), the two parts of [`MAX_CSS_SCAN`]'s cost.
    pub css_rows: u64,
    pub css_cols: u64,
    pub max_attributes: u64,
    pub attribute_pairs: u64,
    pub namespace_work: u64,
    pub duplicate_ids: u64,
    pub references: u64,
}

fn local(name: &[u8]) -> &[u8] {
    name.iter()
        .rposition(|&b| b == b':')
        .map_or(name, |i| &name[i + 1..])
}

fn space(b: u8) -> bool {
    matches!(b, b' ' | b'\t' | b'\r' | b'\n')
}

/// A cheap 64-bit hash of an id (FNV-1a): a collision only over-counts duplicates.
fn hash(id: &[u8]) -> u64 {
    id.iter().fold(0xcbf2_9ce4_8422_2325, |h, &b| {
        (h ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3)
    })
}

fn find(text: &[u8], from: usize, pat: &[u8]) -> usize {
    text.get(from..)
        .and_then(|t| memchr::memmem::find(t, pat))
        .map_or(text.len(), |i| from + i + pat.len())
}

/// Every bound of the module doc over `text` (the document, its byte-order mark stripped); `Err`
/// is the `SVG_UNSAFE` reason. Not a parser: what is not well-formed is left to roxmltree.
pub fn check(text: &str) -> Result<Counts, String> {
    let t = text.as_bytes();
    let mut c = Counts::default();
    // roxmltree's reservations, before it reads a byte.
    let markup = memchr::memchr_iter(b'<', t).count() as u64;
    if markup > MAX_MARKUP {
        return Err(format!(
            "more than {MAX_MARKUP} `<` (the parser reserves a node for each)"
        ));
    }
    let equals = memchr::memchr_iter(b'=', t).count() as u64;
    if equals > MAX_EQUALS {
        return Err(format!(
            "more than {MAX_EQUALS} `=` (the parser reserves an attribute for each)"
        ));
    }
    // The open elements' namespace scopes.
    let mut stack: Vec<u64> = Vec::new();
    let mut ids: HashMap<u64, u32> = HashMap::new();
    let mut style: Option<(usize, Css)> = None;
    let mut i = 0;
    while i < t.len() {
        let Some(lt) = memchr::memchr(b'<', &t[i..]) else {
            if let Some((_, css)) = style.as_mut() {
                css.feed(&decode(&t[i..]), &mut c);
            }
            break;
        };
        if let Some((_, css)) = style.as_mut() {
            css.feed(&decode(&t[i..i + lt]), &mut c);
        }
        i += lt;
        let rest = &t[i..];
        if rest.starts_with(b"<!--") {
            i = find(t, i + 4, b"-->");
        } else if rest.starts_with(b"<![CDATA[") {
            let end = find(t, i + 9, b"]]>");
            if let Some((_, css)) = style.as_mut() {
                css.feed(&t[i + 9..end.saturating_sub(3).max(i + 9)], &mut c);
            }
            i = end;
        } else if rest.starts_with(b"<?") {
            i = find(t, i + 2, b"?>");
        } else if rest.starts_with(b"<!") {
            i = doctype(t, i + 2)?;
        } else if rest.starts_with(b"</") {
            let end = find(t, i + 2, b">");
            stack.pop();
            if style.as_ref().is_some_and(|(d, _)| *d > stack.len())
                && let Some((_, css)) = style.take()
            {
                css.end(&mut c);
            }
            i = end;
        } else {
            i = element(t, i + 1, &mut c, &mut stack, &mut ids, &mut style)?;
        }
    }
    if let Some((_, css)) = style {
        css.end(&mut c);
    }
    c.duplicate_ids = ids.values().map(|&n| u64::from(n) - 1).sum();
    let over = |v: u64, max: u64| v > max;
    if over(c.style_bytes, MAX_STYLE_BYTES) {
        return Err(format!("more than {MAX_STYLE_BYTES} bytes of style text"));
    }
    if over(c.declarations, MAX_DECLARATIONS) {
        return Err(format!("more than {MAX_DECLARATIONS} style declarations"));
    }
    if over(c.selectors, MAX_SELECTORS) {
        return Err(format!("more than {MAX_SELECTORS} style selectors"));
    }
    if over(c.rule_declarations, MAX_RULE_DECLARATIONS) {
        return Err(format!(
            "style rules hold more than {MAX_RULE_DECLARATIONS} declarations (a selector list's \
             declarations count once per selector)"
        ));
    }
    if over(c.css_scan, MAX_CSS_SCAN) {
        return Err(format!(
            "style text too long for its declarations and terms (more than {MAX_CSS_SCAN} \
             bytes scanned: the offset of each error in its style sheet or attribute)"
        ));
    }
    if over(c.attribute_pairs, MAX_ATTRIBUTE_PAIRS) {
        return Err(format!(
            "elements have too many attributes (more than {MAX_ATTRIBUTE_PAIRS} pairs to compare)"
        ));
    }
    if over(c.namespace_work, MAX_NAMESPACE_WORK) {
        return Err(format!(
            "too many namespace declarations in scope (more than {MAX_NAMESPACE_WORK} lookups)"
        ));
    }
    let edges = c.duplicate_ids.saturating_mul(c.references);
    if over(edges, MAX_DUPLICATE_ID_REFERENCES) {
        return Err(format!(
            "{} elements repeat an id and {} references may name them (at most \
             {MAX_DUPLICATE_ID_REFERENCES} such pairs)",
            c.duplicate_ids, c.references
        ));
    }
    Ok(c)
}

/// Past a `<!DOCTYPE …>` (from after `<!`), its quoted identifiers skipped. An internal subset
/// (`[…]`) is refused: entities are, so it has no use left, and its comments and instructions
/// could hide the document from this scan (6D Task 14 re-review of fd583fd4, S5).
fn doctype(t: &[u8], mut i: usize) -> Result<usize, String> {
    let mut quote = None;
    while i < t.len() {
        let b = t[i];
        i += 1;
        match (quote, b) {
            (Some(q), b) if b == q => quote = None,
            (Some(_), _) => {}
            (None, b'"' | b'\'') => quote = Some(b),
            (None, b'[') => return Err("an internal DTD subset".into()),
            (None, b'>') => break,
            _ => {}
        }
    }
    Ok(i)
}

/// A start tag from after its `<`: its attributes counted, the element pushed unless it is
/// empty (`/>`). Answers the index after its `>`.
fn element(
    t: &[u8],
    mut i: usize,
    c: &mut Counts,
    stack: &mut Vec<u64>,
    ids: &mut HashMap<u64, u32>,
    style: &mut Option<(usize, Css)>,
) -> Result<usize, String> {
    let start = i;
    while i < t.len() && !space(t[i]) && t[i] != b'/' && t[i] != b'>' {
        i += 1;
    }
    let name = &t[start..i];
    c.elements += 1;
    if c.elements > u64::from(NODES_LIMIT) {
        return Err(format!("the SVG has more than {NODES_LIMIT} nodes"));
    }
    let scope = stack.last().copied().unwrap_or(0);
    let (mut attrs, mut declared, mut prefixed) = (0u64, 0u64, u64::from(name.contains(&b':')));
    let mut own_ids: Vec<u64> = Vec::new();
    let mut closed = false;
    loop {
        while i < t.len() && space(t[i]) {
            i += 1;
        }
        match t.get(i) {
            None => break,
            Some(b'>') => {
                i += 1;
                break;
            }
            Some(b'/') => {
                closed = true;
                i += 1;
                continue;
            }
            Some(_) => {}
        }
        let a = i;
        while i < t.len() && !space(t[i]) && !matches!(t[i], b'=' | b'>' | b'/') {
            i += 1;
        }
        let attr = &t[a..i];
        while i < t.len() && space(t[i]) {
            i += 1;
        }
        if t.get(i) != Some(&b'=') {
            // Not well-formed: roxmltree refuses it.
            i = (i + 1).max(a + 1);
            continue;
        }
        i += 1;
        while i < t.len() && space(t[i]) {
            i += 1;
        }
        let Some(&q) = t.get(i).filter(|&&q| q == b'"' || q == b'\'') else {
            continue;
        };
        let v0 = i + 1;
        let v1 = memchr::memchr(q, &t[v0..]).map_or(t.len(), |e| v0 + e);
        // As the parser will read it: normalised, character references decoded (S5; follow-up
        // review of 455bb558, 1: a raw line break is a space, so it starts no line for simplecss).
        let value = decode_attribute(&t[v0..v1]);
        let value = &value[..];
        i = (v1 + 1).min(t.len());
        attrs += 1;
        if attr == b"xmlns" || attr.starts_with(b"xmlns:") {
            declared += 1;
        } else if attr.contains(&b':') {
            prefixed += 1;
        }
        let l = local(attr);
        // usvg names an element by an `id` in the SVG, xlink, xml or no namespace, and its links
        // by the first attribute whose local name is `id` (follow-up review of 6b3cffbb, 2):
        // every prefix counts here, each distinct id once per element.
        if l == b"id" {
            let id = hash(value.trim_ascii());
            if !own_ids.contains(&id) {
                own_ids.push(id);
            }
        }
        if l == b"href" {
            c.references += 1;
        }
        c.references = c.references.saturating_add(urls(value));
        // usvg splits the first attribute whose local name is `style`, whatever its prefix
        // (roxmltree's `attribute("style")`); every one counts here.
        if l == b"style" {
            style_attribute(value, c);
        }
    }
    for id in own_ids {
        *ids.entry(id).or_insert(0) += 1;
    }
    if attrs > MAX_ATTRIBUTES {
        return Err(format!(
            "an element has more than {MAX_ATTRIBUTES} attributes"
        ));
    }
    c.max_attributes = c.max_attributes.max(attrs);
    c.attribute_pairs = c
        .attribute_pairs
        .saturating_add(attrs * attrs.saturating_sub(1) / 2);
    let own = scope + declared;
    let mut work = own.saturating_mul(1 + prefixed);
    if declared > 0 {
        work = work
            .saturating_add(declared * declared)
            .saturating_add(scope.saturating_mul(declared))
            .saturating_add(scope.saturating_mul(scope) / 2);
    }
    c.namespace_work = c.namespace_work.saturating_add(work);
    if !closed {
        stack.push(own);
        if stack.len() > MAX_DEPTH {
            return Err(format!("elements nest deeper than {MAX_DEPTH}"));
        }
        if style.is_none() && local(name) == b"style" {
            *style = Some((stack.len(), Css::sheet()));
        }
    }
    Ok(i)
}
