//! The pre-pass's streaming bounds (6D Task 14 review of 34c18953, owner decision 2026-11-15:
//! "the check must be lighter"): **one pass over the bytes, before roxmltree, simplecss or the
//! reference graph allocate anything**, that refuses `SVG_UNSAFE` what would make them blow up,
//! in milliseconds and with memory only for a stack of [`MAX_DEPTH`] and one counter per id.
//!
//! The costs it bounds are inside the parsers themselves, so they are bounded by what the text
//! shows on its face (an over-approximation: strings and comments in CSS are not told apart):
//! - **roxmltree's attributes**: each new attribute is compared with every earlier one of its
//!   element, so an element of `a` attributes costs `a²/2` ([`MAX_ATTRIBUTES`] per element,
//!   [`MAX_ATTRIBUTE_PAIRS`] in all);
//! - **roxmltree's namespaces**: an element resolves its name and each prefixed attribute against
//!   every namespace in scope, and one that declares `k` copies its parent's `s` with a scan each,
//!   `k² + s·k + s²/2` ([`MAX_NAMESPACE_WORK`]);
//! - **simplecss's parse**: a selector list's declarations are cloned into a rule per selector
//!   ([`MAX_RULE_DECLARATIONS`]: Σ selectors × declarations of each block), and every declaration
//!   ends with an error whose text position is a scan from the start of its text, so a text of
//!   `d` declarations and `n` bytes costs `d · n` ([`MAX_CSS_SCAN`], with each `{` counted as a
//!   declaration too); [`MAX_SELECTORS`], [`MAX_DECLARATIONS`] and [`MAX_STYLE_BYTES`] bound what
//!   it keeps;
//! - **the reference graph**: an id names every element that carries it, so `<use>`s and other
//!   references of a duplicated id are edges to each one ([`MAX_DUPLICATE_ID_REFERENCES`]:
//!   duplicates × references; `graph.rs` also caps the edges it builds);
//! - and, as the later rules do, more than [`NODES_LIMIT`] elements and nesting deeper than
//!   [`MAX_DEPTH`], here before the parse allocates for them.
//!
//! Each bound was set from measurements (plan 6D Decision 13): the benign exports measured stay
//! at least 3× under it, most 10× or more (2,400 Illustrator `.cls-N` rules on 20,000 paths scan
//! 6 × 10⁸ bytes; an Inkscape document of 20,000 paths with 12-declaration `style`s holds 4.2 MB
//! of style text, 240,000 declarations, 4.8 × 10⁵ namespace lookups and 2 × 10⁵ attribute pairs;
//! a 5,000-label chart and the review corpora's accepted files touch none of them).

use std::collections::HashMap;

use super::{MAX_DEPTH, NODES_LIMIT};

/// The most bytes of style text: every `<style>`'s content and every `style` attribute.
pub const MAX_STYLE_BYTES: u64 = 32 << 20;
/// The most declarations (each `:` in style text counts one).
pub const MAX_DECLARATIONS: u64 = 2_000_000;
/// The most selectors in style sheets (each item of a selector list counts one).
pub const MAX_SELECTORS: u64 = 50_000;
/// The most declarations simplecss copies into rules: Σ over blocks, selectors × declarations.
pub const MAX_RULE_DECLARATIONS: u64 = 500_000;
/// The most simplecss text-position work: Σ over style texts, (declarations + blocks) × bytes.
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

/// What the scan counted, for the measurements (and tests) that set the bounds.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct Counts {
    pub elements: u64,
    pub style_bytes: u64,
    pub declarations: u64,
    pub selectors: u64,
    pub rule_declarations: u64,
    pub css_scan: u64,
    pub max_attributes: u64,
    pub attribute_pairs: u64,
    pub namespace_work: u64,
    pub duplicate_ids: u64,
    pub references: u64,
}

/// One style text being read (a `<style>`'s content, possibly in several parts).
#[derive(Default)]
struct Css {
    bytes: u64,
    tokens: u64,
    depth: u64,
    items: u64,
    block: u64,
}

impl Css {
    fn sheet() -> Css {
        Css {
            items: 1,
            ..Css::default()
        }
    }

    /// `text` as (part of) a style sheet.
    fn feed(&mut self, text: &[u8], c: &mut Counts) {
        self.bytes += text.len() as u64;
        c.references = c.references.saturating_add(urls(text));
        for &b in text {
            match b {
                b':' => {
                    self.tokens += 1;
                    if self.depth > 0 {
                        self.block += 1;
                    }
                }
                b',' if self.depth == 0 => self.items += 1,
                b'{' => {
                    self.tokens += 1;
                    self.depth += 1;
                }
                b'}' if self.depth > 0 => {
                    self.depth -= 1;
                    if self.depth == 0 {
                        self.close(c);
                    }
                }
                _ => {}
            }
        }
    }

    /// A top-level block ends: its selectors get a copy of its declarations each.
    fn close(&mut self, c: &mut Counts) {
        c.selectors = c.selectors.saturating_add(self.items);
        c.declarations = c.declarations.saturating_add(self.block);
        c.rule_declarations = c
            .rule_declarations
            .saturating_add(self.items.saturating_mul(self.block.max(1)));
        (self.items, self.block) = (1, 0);
    }

    /// The text is complete.
    fn end(mut self, c: &mut Counts) {
        if self.depth > 0 {
            self.close(c);
        }
        c.style_bytes = c.style_bytes.saturating_add(self.bytes);
        let work = (self.tokens + 1).saturating_mul(self.bytes);
        c.css_scan = c.css_scan.saturating_add(work);
    }
}

/// A `style` attribute's declarations (a `DeclarationTokenizer` over its value).
fn style_attribute(v: &[u8], c: &mut Counts) {
    let colons = v.iter().filter(|&&b| b == b':').count() as u64;
    c.declarations = c.declarations.saturating_add(colons);
    c.style_bytes = c.style_bytes.saturating_add(v.len() as u64);
    let work = (colons + 1).saturating_mul(v.len() as u64);
    c.css_scan = c.css_scan.saturating_add(work);
}

/// How many `url(`s (any case) `v` holds.
fn urls(v: &[u8]) -> u64 {
    let mut n = 0;
    let mut at = 0;
    while let Some(i) = v[at..].iter().position(|&b| b == b'(') {
        let end = at + i;
        if end >= 3 && v[end - 3..end].eq_ignore_ascii_case(b"url") {
            n += 1;
        }
        at = end + 1;
    }
    n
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
        .and_then(|t| t.windows(pat.len()).position(|w| w == pat))
        .map_or(text.len(), |i| from + i + pat.len())
}

/// Every bound of the module doc over `text` (the document, its byte-order mark stripped); `Err`
/// is the `SVG_UNSAFE` reason. Not a parser: what is not well-formed is left to roxmltree.
pub fn check(text: &str) -> Result<Counts, String> {
    let t = text.as_bytes();
    let mut c = Counts::default();
    // The open elements' namespace scopes.
    let mut stack: Vec<u64> = Vec::new();
    let mut ids: HashMap<u64, u32> = HashMap::new();
    let mut style: Option<(usize, Css)> = None;
    let mut i = 0;
    while i < t.len() {
        let Some(lt) = t[i..].iter().position(|&b| b == b'<') else {
            if let Some((_, css)) = style.as_mut() {
                css.feed(&t[i..], &mut c);
            }
            break;
        };
        if let Some((_, css)) = style.as_mut() {
            css.feed(&t[i..i + lt], &mut c);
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
            i = doctype(t, i + 2);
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
            "style text too long for its declarations (more than {MAX_CSS_SCAN} bytes scanned: \
             declarations × bytes of each style sheet or attribute)"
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

/// Past a `<!DOCTYPE …>` (from after `<!`): its internal subset in `[…]`, quoted strings.
fn doctype(t: &[u8], mut i: usize) -> usize {
    let (mut depth, mut quote) = (0u32, None);
    while i < t.len() {
        let b = t[i];
        i += 1;
        match (quote, b) {
            (Some(q), b) if b == q => quote = None,
            (Some(_), _) => {}
            (None, b'"' | b'\'') => quote = Some(b),
            (None, b'[') => depth += 1,
            (None, b']') => depth = depth.saturating_sub(1),
            (None, b'>') if depth == 0 => break,
            _ => {}
        }
    }
    i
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
        let v1 = t[v0..]
            .iter()
            .position(|&b| b == q)
            .map_or(t.len(), |e| v0 + e);
        let value = &t[v0..v1];
        i = (v1 + 1).min(t.len());
        attrs += 1;
        if attr == b"xmlns" || attr.starts_with(b"xmlns:") {
            declared += 1;
        } else if attr.contains(&b':') {
            prefixed += 1;
        }
        let l = local(attr);
        if attr == b"id" || attr == b"xml:id" {
            let id = value.trim_ascii();
            *ids.entry(hash(id)).or_insert(0) += 1;
        }
        if l == b"href" {
            c.references += 1;
        }
        c.references = c.references.saturating_add(urls(value));
        if attr == b"style" {
            style_attribute(value, c);
        }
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
