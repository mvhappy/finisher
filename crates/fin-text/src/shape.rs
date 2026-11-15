//! Glyph-level shaping (6D Decision 18, spec §11.4): [`Measurer::shape`] runs the same pass
//! as `measure` ([`crate::measure::pass`]) and keeps the glyphs `measure` drops, so each
//! [`ShapedWord::word_box`] is bit-for-bit the box `measure` gives that word, and a renderer
//! draws exactly the glyphs whose ink made it.

use fin_core::CoreError;
use fin_core::layout::{TextRequest, WordBox};
use serde_json::json;

use crate::Measurer;
use crate::measure::{self, Pass};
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
                    }
                })
                .collect(),
            word_box,
        })
        .collect();
    ShapedText { words }
}

impl Measurer {
    /// The glyphs and word boxes of `req`, from the pass `measure` runs (same validation,
    /// same cached systems). Where `measure` answers `Unavailable`, this fails `FONT_MISSING`
    /// with `details.missing` (the same SHA-256 list): there is nothing to draw.
    pub fn shape(&self, req: &TextRequest) -> Result<ShapedText, CoreError> {
        match self.with_system(req, |sys| {
            let pass = measure::pass(sys, req);
            named(sys, pass)
        })? {
            Ok(shaped) => Ok(shaped),
            Err(missing) => Err(CoreError::new(
                "FONT_MISSING",
                "the text's font files are not all available",
            )
            .with_details(json!({ "missing": missing }))
            .with_fix("fetch the project's fonts (fin fonts fetch)")),
        }
    }
}
