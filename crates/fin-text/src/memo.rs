//! The measurer's memo (audit RENDER-4): eval measures a caption again on every frame it
//! draws, and a renderer shapes it again, with the same request each time. Answers are kept
//! by request, compared whole (the hash only finds candidates), most recently used first and
//! bounded by [`MEMO_ENTRIES`] and [`MEMO_BYTES`] ([`charge`]).
//!
//! A request alone determines its answer (the bytes are looked up by SHA-256 and verified),
//! so a kept answer is exactly what a new pass would give: the memo changes how much work a
//! request costs, never what it answers. Only layouts are kept; an `Unavailable` answer is
//! asked again, so measurement resumes once the bytes arrive.

use std::hash::{DefaultHasher, Hash, Hasher};
use std::mem::size_of;

use fin_core::layout::{Align, FaceRef, LineBox, TextLayout, TextRequest, WordBox};

use crate::shape::{Glyph, ShapedText, ShapedWord};
use crate::{MEMO_BYTES, MEMO_ENTRIES};

/// The request's hash: every field, floats by their bits. `DefaultHasher::new` has fixed
/// keys, so lookups do not depend on a random seed; the hash never leaves the process.
pub(crate) fn hash(req: &TextRequest) -> u64 {
    let mut h = DefaultHasher::new();
    req.words.hash(&mut h);
    let st = &req.style;
    (&st.family, st.weight, st.italic).hash(&mut h);
    [st.size, st.line_height, st.letter_spacing]
        .map(f64::to_bits)
        .hash(&mut h);
    let align: u8 = match st.align {
        Align::Left => 0,
        Align::Center => 1,
        Align::Right => 2,
    };
    align.hash(&mut h);
    for f in &req.faces {
        (&f.sha256, f.face, &f.family, f.weight, f.italic).hash(&mut h);
    }
    req.max_width.map(f64::to_bits).hash(&mut h);
    req.max_lines.hash(&mut h);
    h.finish()
}

fn vec_bytes<T>(v: &[T], capacity: usize) -> usize {
    capacity.max(v.len()).saturating_mul(size_of::<T>())
}

fn strings(v: &[String]) -> usize {
    v.iter()
        .map(String::capacity)
        .fold(0, usize::saturating_add)
}

/// What an entry for `req` keeps alive, in bytes, counted conservatively: the entry itself,
/// every vector and string at its capacity, every element at its size (an empty word costs
/// its `String` and its `WordBox`, a glyph its fields and its own font string).
pub(crate) fn charge(req: &TextRequest, layout: &TextLayout, shaped: Option<&ShapedText>) -> usize {
    let faces = |f: &[FaceRef]| {
        f.iter()
            .map(|f| f.sha256.capacity() + f.family.capacity())
            .fold(vec_bytes(f, f.len()), usize::saturating_add)
    };
    let request = [
        vec_bytes(&req.words, req.words.capacity()),
        strings(&req.words),
        req.style.family.capacity(),
        faces(&req.faces),
    ];
    let boxes = [
        vec_bytes::<LineBox>(&layout.lines, layout.lines.capacity()),
        vec_bytes::<WordBox>(&layout.words, layout.words.capacity()),
        vec_bytes(&layout.missing, layout.missing.capacity()),
        vec_bytes(&layout.faces, layout.faces.capacity()),
        strings(&layout.faces),
    ];
    let glyphs = shaped.map_or(0, |s| {
        s.words.iter().fold(
            vec_bytes::<ShapedWord>(&s.words, s.words.capacity()),
            |sum, w| {
                w.glyphs.iter().fold(
                    sum.saturating_add(vec_bytes::<Glyph>(&w.glyphs, w.glyphs.capacity())),
                    |sum, g| sum.saturating_add(g.font.capacity()),
                )
            },
        )
    });
    request
        .into_iter()
        .chain(boxes)
        .fold(size_of::<Entry>() + glyphs, usize::saturating_add)
}

struct Entry {
    hash: u64,
    req: TextRequest,
    layout: TextLayout,
    /// Kept once `shape` has run for the request (`measure` keeps no glyphs).
    shaped: Option<ShapedText>,
    /// [`charge`] of the entry as kept.
    bytes: usize,
}

/// Most recently used first.
#[derive(Default)]
pub(crate) struct Memo {
    entries: Vec<Entry>,
    bytes: usize,
}

impl Memo {
    /// What the kept entries are charged, summed.
    #[cfg(test)]
    pub(crate) fn charged(&self) -> usize {
        self.bytes
    }

    /// The entry for `req`, moved to the front.
    fn find(&mut self, hash: u64, req: &TextRequest) -> Option<&mut Entry> {
        let i = self
            .entries
            .iter()
            .position(|e| e.hash == hash && e.req == *req)?;
        let e = self.entries.remove(i);
        self.entries.insert(0, e);
        self.entries.first_mut()
    }

    pub(crate) fn layout(&mut self, hash: u64, req: &TextRequest) -> Option<TextLayout> {
        self.find(hash, req).map(|e| e.layout.clone())
    }

    pub(crate) fn shaped(&mut self, hash: u64, req: &TextRequest) -> Option<ShapedText> {
        self.find(hash, req).and_then(|e| e.shaped.clone())
    }

    /// Keeps `req`'s answer (its glyphs too when `shaped`), then drops the least recently
    /// used entries past the bounds. An answer charged past [`MEMO_BYTES`] alone is not
    /// kept; glyphs that would take an entry past it are dropped and its layout kept.
    pub(crate) fn put(
        &mut self,
        hash: u64,
        req: &TextRequest,
        layout: TextLayout,
        shaped: Option<ShapedText>,
    ) {
        let grew = if let Some(e) = self.find(hash, req) {
            let Some(shaped) = shaped.filter(|_| e.shaped.is_none()) else {
                return;
            };
            let bytes = charge(&e.req, &e.layout, Some(&shaped));
            if bytes > MEMO_BYTES {
                return;
            }
            let old = std::mem::replace(&mut e.bytes, bytes);
            e.shaped = Some(shaped);
            bytes - old
        } else {
            let req = req.clone();
            let with = charge(&req, &layout, shaped.as_ref());
            let (shaped, bytes) = if with <= MEMO_BYTES {
                (shaped, with)
            } else {
                (None, charge(&req, &layout, None))
            };
            if bytes > MEMO_BYTES {
                return;
            }
            let entry = Entry {
                hash,
                req,
                layout,
                shaped,
                bytes,
            };
            self.entries.insert(0, entry);
            bytes
        };
        self.bytes += grew;
        // The front entry (this one) fits alone, so eviction stops before it.
        while self.entries.len() > MEMO_ENTRIES || self.bytes > MEMO_BYTES {
            let Some(old) = self.entries.pop() else { break };
            self.bytes -= old.bytes;
        }
    }
}
