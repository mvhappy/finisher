//! The SVG sanitiser's text costs (6D Task 14 re-reviews B1c, N4, S1, S2): what laying out each
//! `<text>` costs usvg, bounded per text element and summed over the reference graph
//! (`svg_graph.rs`), so a `<use>` of a text counts it again.
//!
//! - **Memory**, in weighted characters ([`MAX_TEXT_CHARS`]): each character counts 1, each
//!   element inside a text (`text`, `tspan`, `tref`, `textPath`, `a`) [`TEXT_SPAN_WEIGHT`]
//!   more, and each absolutely positioned character (one an `x` or `y` list covers, which
//!   starts a text chunk of its own) [`POSITIONED_CHAR_WEIGHT`] more. The glyph outlines
//!   dominate: measured on usvg 0.49 with a pinned DejaVu Sans, a plain `a` costs about 1.2 KB,
//!   a positioned one 3.4 KB, one in a `tspan` of its own 3.7 KB and one in a `<text>` of its own
//!   4.9 KB, but a plain `☃` (a many-point glyph, as CJK ones are) 8.6 KB. The cap keeps the
//!   worst of those under 400 MB (a font with bigger glyphs still has the worker's memory
//!   limit).
//! - **Shaping**: usvg shapes a text chunk's whole text once per span (a text node in it) and
//!   is quadratic in a chunk's length besides: `Σ chunks chars × (spans + chars / 256)` is
//!   bounded by [`MAX_TEXT_SHAPING`] (10,000 one-character `tspan`s in one chunk took 19 s).
//! - A `tref` lays out **all** the text inside the element it references (a `<g>` holding a
//!   `<title>` included), so that is its text; and each `tref` is a scan of the document for
//!   its target, so `tref`s × nodes is bounded by [`MAX_TREF_SCAN`].
//!
//! - **Memory with faces** (`faces.rs`, #130: only `media.svgCheck` and the look have faces):
//!   each character what its glyph costs, and each chunk start and each element inside a text
//!   `TEXT_CHUNK_BYTES`, bounded by `MAX_TEXT_MEMORY`.
//!
//! Counts are of the raw text, before usvg collapses white space: never fewer characters, and
//! no more chunk starts, than usvg's.

use super::super::faces::TEXT_CHUNK_BYTES;

/// The most weighted characters (see the module doc) all text may lay out.
pub const MAX_TEXT_CHARS: u64 = 200_000;
/// What each element inside a text adds to [`MAX_TEXT_CHARS`].
pub const TEXT_SPAN_WEIGHT: u64 = 1;
/// What each absolutely positioned character adds to [`MAX_TEXT_CHARS`].
pub const POSITIONED_CHAR_WEIGHT: u64 = 1;
/// The most shaping work (`Σ chunks chars × (spans + chars / 256)`) all text may cost.
pub const MAX_TEXT_SHAPING: u64 = 15_000_000;
/// The most node visits usvg's `tref` lookups may make (`tref`s × document nodes).
pub const MAX_TREF_SCAN: u64 = 20_000_000;

pub(crate) const TEXT_ELEMENTS: [&str; 5] = ["text", "tspan", "textPath", "tref", "a"];

/// How many numbers a coordinate list holds, at least as many as svgtypes reads (a sign, a
/// digit run with one `.` and an exponent each start one; anything else counts one too).
pub(crate) fn numbers(list: &str) -> u64 {
    let b = list.as_bytes();
    let (mut n, mut i) = (0u64, 0usize);
    let digits = |i: &mut usize| {
        while *i < b.len() && b[*i].is_ascii_digit() {
            *i += 1;
        }
    };
    while i < b.len() {
        if matches!(b[i], b' ' | b'\t' | b'\n' | b'\r' | b',') {
            i += 1;
            continue;
        }
        let start = i;
        if matches!(b[i], b'+' | b'-') {
            i += 1;
        }
        digits(&mut i);
        if i < b.len() && b[i] == b'.' {
            i += 1;
            digits(&mut i);
        }
        if i < b.len() && matches!(b[i], b'e' | b'E') {
            let at = i;
            i += 1;
            if i < b.len() && matches!(b[i], b'+' | b'-') {
                i += 1;
            }
            let before = i;
            digits(&mut i);
            if i == before {
                i = at;
            }
        }
        if i == start {
            i += 1;
        }
        n += 1;
    }
    n
}

/// The cost of one `<text>`: weighted characters, shaping work and (with faces) memory.
#[derive(Default, Clone, Copy)]
pub(crate) struct TextCost {
    pub chars: u64,
    pub shaping: u64,
    pub memory: u64,
}

/// What laying text out takes with the faces: `text[i]` the bytes of the characters inside node
/// `i`, `tref(node)` a `tref`'s.
pub(crate) struct Memory<'a> {
    pub text: &'a [u64],
    pub tref: &'a dyn Fn(usvg::roxmltree::Node) -> u64,
}

/// One chunk's shaping work.
fn work(chars: u64, spans: u64) -> u64 {
    chars
        .saturating_mul(spans)
        .saturating_add(chars.saturating_mul(chars) / 256)
}

/// A text's chunks as its characters arrive, in document order.
#[derive(Default)]
struct Layout {
    cost: TextCost,
    /// Characters so far.
    offset: u64,
    /// The open chunk's characters and spans.
    chunk: u64,
    spans: u64,
    /// The next character starts a chunk (it begins or follows a `textPath`).
    split: bool,
    /// What a chunk start costs (`TEXT_CHUNK_BYTES` with faces, else 0).
    chunk_bytes: u64,
}

impl Layout {
    /// `c` characters of one text node (a span), the ones before `reach` positioned, whose
    /// layout takes `memory` bytes with the faces.
    fn segment(&mut self, c: u64, reach: u64, memory: u64) {
        if c == 0 {
            return;
        }
        let positioned = c.min(reach.saturating_sub(self.offset));
        let starts = if positioned > 0 {
            positioned
        } else {
            u64::from(self.split || self.chunk == 0)
        };
        self.cost.memory = self
            .cost
            .memory
            .saturating_add(memory)
            .saturating_add(starts.saturating_mul(self.chunk_bytes));
        self.cost.chars = self
            .cost
            .chars
            .saturating_add(c)
            .saturating_add(positioned.saturating_mul(POSITIONED_CHAR_WEIGHT));
        if positioned > 0 || self.split || self.chunk == 0 {
            // Each positioned character starts a chunk; the last one takes the rest.
            let closed = work(self.chunk, self.spans)
                .saturating_add(work(1, 1).saturating_mul(positioned.saturating_sub(1)));
            self.cost.shaping = self.cost.shaping.saturating_add(closed);
            self.chunk = if positioned > 0 {
                1 + c - positioned
            } else {
                c
            };
            self.spans = 1;
            self.split = false;
        } else {
            self.chunk = self.chunk.saturating_add(c);
            self.spans += 1;
        }
        self.offset = self.offset.saturating_add(c);
    }
}

/// `node` and its descendants in document order, each opened (`true`) and closed (`false`).
fn traverse<'a, 'i>(
    node: usvg::roxmltree::Node<'a, 'i>,
) -> impl Iterator<Item = (bool, usvg::roxmltree::Node<'a, 'i>)> {
    let mut next = Some((true, node));
    std::iter::from_fn(move || {
        let item = next?;
        next = match item {
            (true, n) => match n.first_child() {
                Some(c) => Some((true, c)),
                None => Some((false, n)),
            },
            (false, n) if n == node => None,
            (false, n) => match n.next_sibling() {
                Some(s) => Some((true, s)),
                None => n.parent().map(|p| (false, p)),
            },
        };
        Some(item)
    })
}

/// What laying out `text` (a `<text>` element) costs. `sub_chars[i]` is the characters inside
/// node `i` (a `tref`'s target text included) and `tref_chars(node)` a `tref`'s text; with
/// `memory` (faces), what laying them out takes too.
pub(crate) fn text_cost(
    text: usvg::roxmltree::Node,
    sub_chars: &[u64],
    tref_chars: &dyn Fn(usvg::roxmltree::Node) -> u64,
    memory: Option<Memory>,
) -> TextCost {
    let mut l = Layout {
        chunk_bytes: memory.as_ref().map_or(0, |_| TEXT_CHUNK_BYTES),
        ..Layout::default()
    };
    let bytes_of =
        |n: usvg::roxmltree::Node| memory.as_ref().map_or(0, |m| m.text[n.id().get_usize()]);
    let tref_bytes = |n: usvg::roxmltree::Node| memory.as_ref().map_or(0, |m| (m.tref)(n));
    // The end (in characters) of the run that `x`/`y` lists cover, for each open element.
    let mut reach: Vec<u64> = Vec::new();
    for (open, n) in traverse(text) {
        let top = reach.last().copied().unwrap_or(0);
        match (open, n) {
            (true, n) if n.is_element() => {
                l.cost.chars = l.cost.chars.saturating_add(TEXT_SPAN_WEIGHT);
                l.cost.memory = l.cost.memory.saturating_add(l.chunk_bytes);
                let name = n.tag_name().name();
                let list = if matches!(name, "text" | "tspan" | "tref" | "a") {
                    let count = |a: &str| n.attribute(a).map_or(0, numbers);
                    count("x").max(count("y"))
                } else {
                    0
                };
                let mine = l
                    .offset
                    .saturating_add(list.min(sub_chars[n.id().get_usize()]));
                reach.push(top.max(mine));
                if name == "textPath" {
                    l.split = true;
                }
                if name == "tref" {
                    l.segment(tref_chars(n), top.max(mine), tref_bytes(n));
                }
            }
            (true, n) if n.is_text() => {
                let c = n.text().map_or(0, |t| t.chars().count() as u64);
                l.segment(c, top, bytes_of(n));
            }
            (false, n) if n.is_element() => {
                reach.pop();
                if n.tag_name().name() == "textPath" {
                    l.split = true;
                }
            }
            _ => {}
        }
    }
    l.cost.shaping = l.cost.shaping.saturating_add(work(l.chunk, l.spans));
    l.cost
}
