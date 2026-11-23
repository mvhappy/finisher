//! The pinned faces an SVG's text is converted with ([`Faces`]), and what laying text out with
//! them costs before any of it is shaped (6D Decision 13's text bound, #130).
//!
//! `media.svgCheck` and the look build their faces the same way ([`Faces::new`]: exactly the
//! faces the pins name whose bytes are there, never a system face), bound their text with them
//! ([`super::sanitise_for`]) and convert with them ([`super::convert_with`]), so a look converts
//! nothing its check did not bound.
//!
//! **The bound.** A laid-out character is charged the larger of [`TEXT_CHAR_BYTES`] and
//! [`TEXT_POINT_BYTES`] per outline point of its glyph, and each text chunk start and each
//! element inside a text [`TEXT_CHUNK_BYTES`] more. The pre-pass sums that over the reference
//! graph (a `<use>` of a text counts it again) and refuses more than [`MAX_TEXT_MEMORY`]
//! (`SVG_UNSAFE`), before usvg sees the document. A character's points are the most any face has
//! for it (its `.notdef`'s where a face has no glyph), whichever face usvg then selects. Without
//! faces nothing is laid out and nothing is charged.
//!
//! *Measured* (usvg 0.49, the heap peak of a conversion over the same one without faces, by a
//! counting allocator: `tests/svg_text_bound.rs`, with `TestComplex` and with DejaVu Sans): a
//! plain character's peak is 954 B up to about 65 points (shaping's buffers), and about 14.5 B
//! per point past that (13.1–14.5 B for 79–1,000 points: the glyph paths, kept with their
//! growth); a positioned one (a chunk each) 2.1–2.5 KB, one in a `tspan` of its own 2.2 KB, one in
//! a `<text>` of its own 3.8–4.2 KB. Plan Decision 13's proposal (320 B + 8.5 B per point, from
//! resident sizes) charged less than those peaks (a plain `a` 360 B, a 1,000-point glyph 8.8 KB),
//! so the constants here are the measured ones rounded up; its outcomes hold: 198,000 plain `a`s
//! in DejaVu Sans pass (204 MB), 99,990 positioned ones (390 MB) and 198,000 `☃`s (2.9 GB) do not.
//!
//!
//! A character's glyph is its face's `cmap` one: a substitution while shaping (a ligature, a
//! contextual form) draws another glyph, whose points this does not see (#130's residual, with
//! colour glyphs below). Points count as usvg stores a glyph's path (`tiny-skia`'s `PathBuilder`: a move or a line 1,
//! a quadratic 2, a cubic 3). Colour (COLR), SVG-table and bitmap glyphs are converted by usvg
//! differently and are not bounded here beyond their outline (#130's residual, spec §28.6).

use std::collections::HashMap;
use std::sync::{Arc, Mutex, PoisonError};

use fin_core::FontPin;
use fin_text::FontBytes;
use skrifa::MetadataProvider;
use skrifa::instance::{LocationRef, Size};
use skrifa::outline::{DrawSettings, OutlinePen};
use usvg::fontdb;

/// The least a laid-out character is charged (bytes).
pub const TEXT_CHAR_BYTES: u64 = 1_000;
/// What a laid-out character is charged per outline point of its glyph, when that is more.
pub const TEXT_POINT_BYTES: u64 = 16;
/// What each text chunk start, and each element inside a text, costs (bytes).
pub const TEXT_CHUNK_BYTES: u64 = 2_900;
/// The most memory an SVG's text may take to lay out with its faces.
pub const MAX_TEXT_MEMORY: u64 = 256 * 1024 * 1024;

/// The faces an SVG's text is converted with: a font database holding exactly the faces the
/// pins name whose bytes there are ([`super::font_db`]), and each character's outline points.
pub struct Faces {
    db: Arc<fontdb::Database>,
    /// The `(SHA-256, face index)` pairs loaded, sorted.
    loaded: Vec<(String, u32)>,
    points: Mutex<HashMap<char, u32>>,
}

impl Faces {
    /// The faces `pins` name whose bytes `fonts` has.
    pub fn new(fonts: &dyn FontBytes, pins: &[FontPin]) -> Faces {
        Faces::of_db(super::font_db_of(
            fonts,
            pins.iter().map(|p| (p.sha256.as_str(), p.face)),
        ))
    }

    /// The faces `faces` names (`(SHA-256, face index)`) whose bytes `fonts` has: what
    /// `media.svgCheck` converts with, and the look with the ones of those the project pins.
    pub fn of<'a>(fonts: &dyn FontBytes, faces: impl IntoIterator<Item = (&'a str, u32)>) -> Faces {
        Faces::of_db(super::font_db_of(fonts, faces))
    }

    /// No faces: text lays out nothing.
    pub fn none() -> Faces {
        Faces::of_db((fontdb::Database::new(), Vec::new()))
    }

    fn of_db((db, loaded): (fontdb::Database, Vec<(String, u32)>)) -> Faces {
        Faces {
            db: Arc::new(db),
            loaded,
            points: Mutex::default(),
        }
    }

    /// How many faces there are.
    pub fn len(&self) -> usize {
        self.db.len()
    }

    pub fn is_empty(&self) -> bool {
        self.db.is_empty()
    }

    /// The `(SHA-256, face index)` pairs loaded (those whose bytes were there), sorted.
    pub fn loaded(&self) -> &[(String, u32)] {
        &self.loaded
    }

    /// The font database usvg converts with.
    pub fn db(&self) -> Arc<fontdb::Database> {
        self.db.clone()
    }

    /// The most outline points any face draws `c` with (where a face has no glyph for it, its
    /// `.notdef`'s).
    pub fn glyph_points(&self, c: char) -> u32 {
        let mut points = self.points.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(&n) = points.get(&c) {
            return n;
        }
        let n = self
            .db
            .faces()
            .filter_map(|f| {
                self.db.with_face_data(f.id, |data, index| {
                    let font = skrifa::FontRef::from_index(data, index).ok()?;
                    let glyph = font.charmap().map(c).unwrap_or(skrifa::GlyphId::NOTDEF);
                    let outline = font.outline_glyphs().get(glyph)?;
                    let mut pen = Points(0);
                    let settings = DrawSettings::unhinted(Size::unscaled(), LocationRef::default());
                    outline.draw(settings, &mut pen).ok()?;
                    Some(pen.0)
                })?
            })
            .max()
            .unwrap_or(0);
        points.insert(c, n);
        n
    }

    /// What laying `c` out is charged (bytes); `None` without faces (nothing is laid out).
    pub fn char_bytes(&self, c: char) -> Option<u64> {
        if self.is_empty() {
            return None;
        }
        let outline = u64::from(self.glyph_points(c)) * TEXT_POINT_BYTES;
        Some(TEXT_CHAR_BYTES.max(outline))
    }
}

/// Counts the points of a glyph's path as usvg's path builder keeps them.
struct Points(u32);

impl OutlinePen for Points {
    fn move_to(&mut self, _: f32, _: f32) {
        self.0 = self.0.saturating_add(1);
    }
    fn line_to(&mut self, _: f32, _: f32) {
        self.0 = self.0.saturating_add(1);
    }
    fn quad_to(&mut self, _: f32, _: f32, _: f32, _: f32) {
        self.0 = self.0.saturating_add(2);
    }
    fn curve_to(&mut self, _: f32, _: f32, _: f32, _: f32, _: f32, _: f32) {
        self.0 = self.0.saturating_add(3);
    }
    fn close(&mut self) {}
}
