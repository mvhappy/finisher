//! One layout from a built [`System`].
//!
//! **Lines break only between the request's words** (never inside one, whatever UAX #14
//! allows there): a greedy breaker adds words to a line while the line still fits (one at a
//! time for a line's first words, then by doubling and bisection: [`Shaper::next_line`]), and
//! each candidate line is shaped on its own with `Wrap::None`, `Shaping::Advanced`, no hinting
//! and the request's alignment inside `max_width`. A word wider than `max_width` takes a line
//! of its own and overflows. Every line is laid out, `max_lines` or not: the overflow check
//! reports the line count, and a renderer draws an overflowing caption whole.
//!
//! **Bidi.** The paragraph direction comes from the whole paragraph (UAX #9 P2–P3, first
//! strong character). A line whose own first strong character gives the other direction (or
//! none, in a right-to-left paragraph) is shaped behind a mark (LRM or RLM) forcing the
//! paragraph's, so it keeps the paragraph's order. The mark moves nothing: its advance is zero
//! (letter spacing is fin-text's, [`crate::tracking`], and never reaches it), and its own
//! glyphs are ignored. A line that needs no mark gets none, so nothing synthetic sits
//! in front of its glyphs (a leading combining mark is not positioned against it).
//!
//! **Ink.** Glyphs are placed by their advances (and shaping offsets), but every reported
//! box is ink: the union of the placed glyphs' outline extents ([`crate::ink`]), side
//! bearings, overhangs and positioned marks included. A line fits when its ink lies inside
//! `0..max_width`. A word with no ink (only empty glyphs or whitespace) gets a zero-width box
//! at its pen position.
//!
//! **Letter spacing** goes between shaping clusters only ([`crate::tracking`]).
//!
//! Every output length is rounded with `libm::roundf` to 1/64 px; sums saturate.
//!
//! **Glyphs.** The same pass records every placed glyph of every word ([`Pass::glyphs`]):
//! `measure` drops them, [`crate::Measurer::shape`] names their faces (6D Decision 18), so a
//! renderer's glyphs are exactly those whose ink made the layout's boxes. Each glyph keeps the
//! weight it was shaped and inked at (the request's, on every face): `wght` is the only
//! variation axis a request drives.

use std::cell::Cell;
use std::collections::BTreeSet;
use std::ops::Range;

use cosmic_text::fontdb::Weight;
use cosmic_text::skrifa::MetadataProvider;
use cosmic_text::{Attrs, Buffer, Family, Hinting, LayoutGlyph, Metrics, Shaping, Wrap};
use fin_core::layout::{Align, LineBox, TextLayout, TextRequest, WordBox};

use crate::ink::Ink;
use crate::system::System;
use crate::tracking::{self, LineFacts};

/// `v` px in 1/64 px, rounded half away from zero (saturating).
pub(crate) fn to_64(v: f32) -> i32 {
    libm::roundf(v * 64.0) as i32
}

fn align(a: Align) -> cosmic_text::Align {
    match a {
        Align::Left => cosmic_text::Align::Left,
        Align::Center => cosmic_text::Align::Center,
        Align::Right => cosmic_text::Align::Right,
    }
}

const LRM: &str = "\u{200E}";
const RLM: &str = "\u{200F}";

/// Horizontal extent `(lo, hi)` accumulated in px.
#[derive(Clone, Copy)]
struct Span(f32, f32);

impl Span {
    const EMPTY: Span = Span(f32::INFINITY, f32::NEG_INFINITY);
    /// Both ends of `x..x + w` (`w` may be negative: an advance with letter spacing).
    fn add(&mut self, x: f32, w: f32) {
        self.0 = self.0.min(x).min(x + w);
        self.1 = self.1.max(x).max(x + w);
    }
    fn is_empty(self) -> bool {
        self.0 > self.1
    }
    /// `(x, width)` in 1/64 px: the ink, or a zero-width box where the pen was (`(0, 0)`
    /// when there was no glyph at all).
    fn boxed(self, pen: Span) -> (i32, i32) {
        if self.is_empty() {
            return if pen.is_empty() {
                (0, 0)
            } else {
                (to_64(pen.0), 0)
            };
        }
        let (lo, hi) = (to_64(self.0), to_64(self.1));
        (lo, hi.saturating_sub(lo))
    }
}

/// A glyph's ink in line px, `None` when it draws nothing; `dx` shifts the glyph from where
/// cosmic-text placed it.
fn glyph_ink(
    sys: &mut System,
    face: Option<usize>,
    g: &LayoutGlyph,
    dx: f32,
) -> Option<(f32, f32)> {
    let x = g.x + dx;
    let advance = Some((x.min(x + g.w), x.max(x + g.w)));
    let Some(f) = face.map(|i| &mut sys.faces[i]) else {
        return advance;
    };
    let Some(ink) = f.ink.as_mut() else {
        return advance;
    };
    match ink.glyph(&f.bytes, f.index, g.glyph_id) {
        Ink::None => None,
        Ink::Advance => advance,
        Ink::Outline(lo, hi) => {
            let origin = x + g.font_size * g.x_offset;
            let scale = g.font_size / ink.upem;
            Some((origin + lo * scale, origin + hi * scale))
        }
    }
}

/// One glyph as the pass placed it, its face an index into [`System::faces`].
#[derive(Clone, Copy, Debug)]
pub(crate) struct Placed {
    pub(crate) face: usize,
    pub(crate) id: u16,
    /// The glyph's origin in line px: where its ink was measured from (pen, letter spacing
    /// and the shaping's horizontal offset).
    pub(crate) x: f32,
    /// Downwards from the baseline, in px (the shaping's vertical offset); then, in
    /// [`Pass::glyphs`], from the layout's top.
    pub(crate) y: f32,
    pub(crate) size: f32,
    /// The weight cosmic-text shaped the glyph at (its `wght`).
    pub(crate) weight: u16,
}

/// One shaped line: its words `first..end`, ink box, word boxes, glyphs and glyph facts.
struct Line {
    words: Range<usize>,
    x: i32,
    width: i32,
    baseline: i32,
    boxes: Vec<(i32, i32)>,
    /// Per word of the line, in visual order.
    glyphs: Vec<Vec<Placed>>,
    used: Vec<bool>,
    missing: BTreeSet<u32>,
}

/// How far `line`'s ink reaches outside `0..max` (both sides summed), in 1/64 px.
fn excess(line: &Line, max: Option<i32>) -> i64 {
    let Some(m) = max else { return 0 };
    let (lo, hi) = (i64::from(line.x), i64::from(line.x) + i64::from(line.width));
    (-lo).max(0) + (hi - i64::from(m)).max(0)
}

fn fits(line: &Line, max: Option<i32>) -> bool {
    excess(line, max) == 0
}

fn mapped(sys: &System, c: char) -> bool {
    sys.faces.iter().any(|f| {
        cosmic_text::skrifa::FontRef::from_index(&f.bytes, f.index)
            .is_ok_and(|font| font.charmap().map(c).is_some())
    })
}

/// The paragraph is right-to-left when its first strong character is (UAX #9 P2–P3).
fn paragraph_rtl(words: &[String]) -> bool {
    let text = words.join(" ");
    let bidi = unicode_bidi::BidiInfo::new(&text, None);
    bidi.paragraphs.first().is_some_and(|p| p.level.is_rtl())
}

struct Shaper<'a> {
    req: &'a TextRequest,
    /// The paragraph's direction.
    rtl: bool,
    metrics: Metrics,
    max: Option<i32>,
    /// Whether lines keep their glyphs (`shape`), or only their boxes (`measure`).
    glyphs: bool,
    /// Candidate lines shaped so far ([`Pass::shapes`]).
    shapes: Cell<u64>,
}

impl Shaper<'_> {
    /// The mark forcing the paragraph's direction on a line of `words`, or `""` when the
    /// line's own first strong character already gives it.
    fn mark(&self, words: &[String]) -> &'static str {
        match (self.rtl, paragraph_rtl(words)) {
            (false, false) | (true, true) => "",
            (false, true) => LRM,
            (true, false) => RLM,
        }
    }

    fn shape(&self, sys: &mut System, words: Range<usize>) -> Line {
        self.shapes.set(self.shapes.get() + 1);
        let mark = self.mark(&self.req.words[words.clone()]);
        let mut text = String::from(mark);
        let mut ranges = Vec::with_capacity(words.len());
        for (k, w) in self.req.words[words.clone()].iter().enumerate() {
            if k > 0 {
                text.push(' ');
            }
            let start = text.len();
            text.push_str(w);
            ranges.push(start..text.len());
        }
        let st = &self.req.style;
        let mut buffer = Buffer::new_empty(self.metrics);
        buffer.set_wrap(Wrap::None);
        buffer.set_hinting(Hinting::Disabled);
        buffer.set_size(self.req.max_width.map(|w| w as f32), None);
        // No letter spacing here: tracking::shifts applies it between clusters.
        let attrs = Attrs::new()
            .family(Family::Name(sys.primary))
            .weight(Weight(st.weight));
        buffer.set_text(&text, &attrs, Shaping::Advanced, Some(align(st.align)));
        buffer.shape_until_scroll(&mut sys.fs, false);

        let mut line = Line {
            words: words.clone(),
            x: 0,
            width: 0,
            baseline: 0,
            boxes: vec![(0, 0); words.len()],
            glyphs: vec![Vec::new(); words.len()],
            used: vec![false; sys.faces.len()],
            missing: BTreeSet::new(),
        };
        let (mut ink, mut pen) = (Span::EMPTY, Span::EMPTY);
        let mut spans = vec![(Span::EMPTY, Span::EMPTY); words.len()];
        let lead = mark.len();
        let spacing = (st.letter_spacing * st.size) as f32;
        let (mut runs, mut rtl) = (0, false);
        for run in buffer.layout_runs() {
            runs += 1;
            rtl = run.rtl;
            line.baseline = to_64(run.line_y);
            let facts = LineFacts {
                max: self.req.max_width,
                align: st.align,
                rtl: run.rtl,
                w: run.line_w,
                spacing,
            };
            let shifts = tracking::shifts(run.glyphs, lead, &facts);
            for (g, &dx) in run.glyphs.iter().zip(&shifts) {
                if g.end <= lead {
                    continue; // the direction mark
                }
                let face = sys.faces.iter().position(|f| f.id == g.font_id);
                // The system's database holds only the request's faces.
                debug_assert!(face.is_some(), "a glyph from outside the system: {g:?}");
                if let Some(face) = face {
                    line.used[face] = true;
                }
                let cluster = &text[g.start.max(lead)..g.end];
                if g.glyph_id == 0 {
                    let unmapped = cluster.chars().filter(|&c| !mapped(sys, c));
                    line.missing.extend(unmapped.map(u32::from));
                }
                // Whitespace draws nothing but still marks the pen.
                let drawn = if cluster.chars().all(char::is_whitespace) {
                    None
                } else {
                    glyph_ink(sys, face, g, dx)
                };
                pen.add(g.x + dx, 0.0);
                if let Some((lo, hi)) = drawn {
                    ink.add(lo, hi - lo);
                }
                let at = g.start.max(lead);
                let k = ranges.partition_point(|r| r.end <= at);
                if ranges.get(k).is_some_and(|r| r.start <= at) {
                    let (word_ink, word_pen) = &mut spans[k];
                    word_pen.add(g.x + dx, 0.0);
                    if let Some((lo, hi)) = drawn {
                        word_ink.add(lo, hi - lo);
                    }
                    if let Some(face) = face.filter(|_| self.glyphs) {
                        line.glyphs[k].push(Placed {
                            face,
                            id: g.glyph_id,
                            x: g.x + dx + g.font_size * g.x_offset,
                            y: g.y - g.font_size * g.y_offset,
                            size: g.font_size,
                            weight: g.font_weight.0,
                        });
                    }
                }
            }
        }
        // `Wrap::None`: one line, so at most one run.
        debug_assert!(runs <= 1, "{runs} layout runs on one line");
        if rtl {
            // A right-to-left line lists its glyphs from the right.
            line.glyphs.iter_mut().for_each(|g| g.reverse());
        }
        (line.x, line.width) = ink.boxed(pen);
        line.boxes = spans.into_iter().map(|(i, p)| i.boxed(p)).collect();
        line
    }

    /// Greedy: the longest run of words from `first` that fits, at least one word. When the
    /// first word alone already reaches outside the box (an overhang at the line's start), a
    /// longer run is taken while it reaches out no further.
    ///
    /// The run grows one word at a time up to [`STEPWISE`] words, each candidate shaped on
    /// its own; past that its end is found by doubling the step and then bisecting, so a
    /// line of `k` words costs about `STEPWISE + 2·log2(k)` shapes, not `k`. Past
    /// [`STEPWISE`] words the search takes a longer run to reach out at least as far as a
    /// shorter one. That holds for a left-aligned run of non-negative advances; a centred or
    /// right-aligned line (its ink against its advance) or negative letter spacing can in
    /// principle fit again after it stopped fitting, and there the search may end the line
    /// elsewhere than growing it one word at a time would.
    fn next_line(&self, sys: &mut System, first: usize) -> Line {
        let n = self.req.words.len();
        if self.max.is_none() {
            return self.shape(sys, first..n);
        }
        let mut best = self.shape(sys, first..first + 1);
        let allowed = excess(&best, self.max);
        // `best` holds `first..end`, which fits.
        let mut end = first + 1;
        while end < n && end - first < STEPWISE {
            let candidate = self.shape(sys, first..end + 1);
            if excess(&candidate, self.max) > allowed {
                return best;
            }
            (best, end) = (candidate, end + 1);
        }
        // Doubling: `first..end` fits, `first..over` does not (or `over` is past the text).
        let mut step = 1;
        let mut over = n + 1;
        while end < n {
            step *= 2;
            let probe = (end + step).min(n);
            let candidate = self.shape(sys, first..probe);
            if excess(&candidate, self.max) > allowed {
                over = probe;
                break;
            }
            (best, end) = (candidate, probe);
        }
        // Bisection between the longest run known to fit and the shortest known not to.
        while over <= n && over - end > 1 {
            let mid = end + (over - end) / 2;
            let candidate = self.shape(sys, first..mid);
            if excess(&candidate, self.max) > allowed {
                over = mid;
            } else {
                (best, end) = (candidate, mid);
            }
        }
        best
    }
}

/// How many words a line grows one at a time before [`Shaper::next_line`] searches.
const STEPWISE: usize = 16;

/// What one pass over a request produces: the layout `measure` returns, and each word's
/// glyphs (request order; within a word, left to right) placed in layout px, `y` on its
/// line's baseline (`LineBox::baseline`).
pub(crate) struct Pass {
    pub(crate) layout: TextLayout,
    pub(crate) glyphs: Vec<Vec<Placed>>,
    /// How many candidate lines the pass shaped (the work [`crate::Work::shapes`] counts).
    pub(crate) shapes: u64,
}

/// The one pass behind both `measure` and `shape`; [`Pass::glyphs`] stays empty unless
/// `keep_glyphs` (the boxes do not depend on it).
pub(crate) fn pass(sys: &mut System, req: &TextRequest, keep_glyphs: bool) -> Pass {
    let n = req.words.len();
    let mut out = TextLayout {
        lines: Vec::new(),
        words: vec![
            WordBox {
                line: 0,
                x: 0,
                width: 0
            };
            n
        ],
        width: 0,
        height: 0,
        overflow: false,
        missing: Vec::new(),
        faces: Vec::new(),
    };
    let mut glyphs = vec![Vec::new(); n];
    if n == 0 {
        return Pass {
            layout: out,
            glyphs,
            shapes: 0,
        };
    }
    let st = &req.style;
    let line_px = (st.size * st.line_height) as f32;
    let rtl = paragraph_rtl(&req.words);
    let shaper = Shaper {
        req,
        rtl,
        metrics: Metrics::new(st.size as f32, line_px),
        max: req.max_width.map(|w| to_64(w as f32)),
        glyphs: keep_glyphs,
        shapes: Cell::new(0),
    };
    let height = to_64(line_px);
    let mut used = vec![false; sys.faces.len()];
    let mut missing = BTreeSet::new();
    let mut first = 0;
    while first < n {
        let line = shaper.next_line(sys, first);
        let index = out.lines.len() as u32;
        let top = (index as i32).saturating_mul(height);
        out.overflow |= !fits(&line, shaper.max);
        let baseline = top.saturating_add(line.baseline);
        for ((k, (x, width)), mut placed) in line.words.clone().zip(line.boxes).zip(line.glyphs) {
            out.words[k] = WordBox {
                line: index,
                x,
                width,
            };
            for g in &mut placed {
                g.y += baseline as f32 / 64.0;
            }
            glyphs[k] = placed;
        }
        for (u, l) in used.iter_mut().zip(&line.used) {
            *u |= *l;
        }
        missing.extend(line.missing);
        out.width = out.width.max(line.width);
        out.lines.push(LineBox {
            x: line.x,
            top,
            width: line.width,
            height,
            baseline,
            rtl,
            first_word: line.words.start as u32,
            end_word: line.words.end as u32,
        });
        first = line.words.end;
    }
    out.height = (out.lines.len() as i32).saturating_mul(height);
    if req.max_lines.is_some_and(|m| out.lines.len() > m as usize) {
        out.overflow = true;
    }
    out.missing = missing.into_iter().collect();
    for (face, _) in sys.faces.iter().zip(used).filter(|(_, u)| *u) {
        if !out.faces.contains(&face.sha256) {
            out.faces.push(face.sha256.clone());
        }
    }
    Pass {
        layout: out,
        glyphs,
        shapes: shaper.shapes.get(),
    }
}
