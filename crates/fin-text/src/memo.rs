//! The measurer's memo (audit RENDER-4): eval measures a caption again on every frame it
//! draws, and a renderer shapes it again, with the same request each time. Answers are kept
//! by request, compared whole (the hash only finds candidates), most recently used first and
//! bounded by [`MEMO_ENTRIES`] and [`MEMO_TEXT_BYTES`].
//!
//! A request alone determines its answer (the bytes are looked up by SHA-256 and verified),
//! so a kept answer is exactly what a new pass would give: the memo changes how much work a
//! request costs, never what it answers. Only layouts are kept; an `Unavailable` answer is
//! asked again, so measurement resumes once the bytes arrive.

use std::hash::{DefaultHasher, Hash, Hasher};

use fin_core::layout::{Align, TextLayout, TextRequest};

use crate::shape::ShapedText;
use crate::{MEMO_ENTRIES, MEMO_TEXT_BYTES};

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

fn text_bytes(req: &TextRequest) -> usize {
    req.words.iter().map(String::len).sum()
}

struct Entry {
    hash: u64,
    req: TextRequest,
    layout: TextLayout,
    /// Kept once `shape` has run for the request (`measure` keeps no glyphs).
    shaped: Option<ShapedText>,
}

/// Most recently used first.
#[derive(Default)]
pub(crate) struct Memo {
    entries: Vec<Entry>,
    text_bytes: usize,
}

impl Memo {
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

    /// Keeps `req`'s answer (its glyphs too when `shaped`), dropping the least recently used
    /// entries past the bounds. A request past the text budget alone is not kept.
    pub(crate) fn put(
        &mut self,
        hash: u64,
        req: &TextRequest,
        layout: TextLayout,
        shaped: Option<ShapedText>,
    ) {
        if let Some(e) = self.find(hash, req) {
            if shaped.is_some() {
                e.shaped = shaped;
            }
            return;
        }
        let bytes = text_bytes(req);
        if bytes > MEMO_TEXT_BYTES {
            return;
        }
        self.entries.insert(
            0,
            Entry {
                hash,
                req: req.clone(),
                layout,
                shaped,
            },
        );
        self.text_bytes += bytes;
        while self.entries.len() > MEMO_ENTRIES || self.text_bytes > MEMO_TEXT_BYTES {
            let Some(old) = self.entries.pop() else { break };
            self.text_bytes -= text_bytes(&old.req);
        }
    }
}
