//! Glyph-level shaping (6D Decision 18, spec §11.4): [`Measurer::shape`] runs the same pass
//! as `measure` ([`crate::measure::pass`]) and keeps the glyphs `measure` drops, so each
//! [`ShapedWord::word_box`] is bit-for-bit the box `measure` gives that word, and a renderer
//! draws exactly the glyphs whose ink made it.

use fin_core::CoreError;
use fin_core::layout::{TextRequest, WordBox};

use crate::Measurer;
use crate::measure::{self, Pass};
use crate::memo;
use crate::system::System;

/// One placed glyph. Positions are in layout px (the space of [`WordBox`] / 64): `x` is the
/// glyph's origin (pen position, letter spacing and the shaping's offset applied), `y` its
/// baseline counted down from the layout's top (the line's `LineBox::baseline` / 64, less the
/// shaping's vertical offset). Unrounded, as shaped.
#[derive(Debug, Clone, PartialEq)]
pub struct Glyph {
    /// The SHA-256 of the font file the glyph comes from (a fallback face names its own).
    pub font: String,
    /// The face index inside that file.
    pub face: u32,
    /// The glyph id in that face.
    pub id: u16,
    pub x: f32,
    pub y: f32,
    /// The size the glyph is shaped at, in px per em.
    pub size: f32,
    /// The weight it is shaped and inked at: the request's, on every face (fallbacks
    /// included). A renderer sets a variable face's `wght` to it, clamped to the axis (as
    /// cosmic-text's own renderer does); a static face ignores it. `wght` is the only
    /// variation axis a request drives.
    pub weight: u16,
}

/// One request word: its glyphs (left to right) and its box, equal to `measure`'s.
#[derive(Debug, Clone, PartialEq)]
pub struct ShapedWord {
    pub glyphs: Vec<Glyph>,
    pub word_box: WordBox,
}

/// The request's words in request order (as `TextLayout::words`).
#[derive(Debug, Clone, PartialEq)]
pub struct ShapedText {
    pub words: Vec<ShapedWord>,
}

/// What [`Measurer::shape`] answers, as `Measured` does for `measure`.
#[derive(Debug, Clone, PartialEq)]
pub enum Shaped {
    Text(ShapedText),
    /// Exactly `measure`'s `Measured::Unavailable`, with the same list: nothing to draw. No
    /// error code of its own; the caller names it (`CAPTIONS_UNMEASURED`, `PLAN_MISMATCH`).
    Unavailable {
        missing: Vec<String>,
    },
}

fn named(sys: &System, pass: Pass) -> ShapedText {
    let words = pass
        .layout
        .words
        .into_iter()
        .zip(pass.glyphs)
        .map(|(word_box, placed)| ShapedWord {
            glyphs: placed
                .into_iter()
                .map(|p| {
                    let face = &sys.faces[p.face];
                    Glyph {
                        font: face.sha256.clone(),
                        face: face.index,
                        id: p.id,
                        x: p.x,
                        y: p.y,
                        size: p.size,
                        weight: p.weight,
                    }
                })
                .collect(),
            word_box,
        })
        .collect();
    ShapedText { words }
}

impl Measurer {
    /// The glyphs and word boxes of `req`, from the pass `measure` runs (same validation and
    /// errors, same cached systems). `Unavailable` exactly where `measure` answers it, with
    /// the same `missing` list.
    pub fn shape(&self, req: &TextRequest) -> Result<Shaped, CoreError> {
        let hash = memo::hash(req);
        if let Some(shaped) = self.hit(self.memo().shaped(hash, req)) {
            return Ok(Shaped::Text(shaped));
        }
        Ok(
            match self.with_system(req, |sys| {
                let pass = measure::pass(sys, req, true);
                self.counted(pass.shapes);
                (pass.layout.clone(), named(sys, pass))
            })? {
                Ok((layout, shaped)) => {
                    self.memo().put(hash, req, layout, Some(shaped.clone()));
                    Shaped::Text(shaped)
                }
                Err(missing) => Shaped::Unavailable { missing },
            },
        )
    }
}
