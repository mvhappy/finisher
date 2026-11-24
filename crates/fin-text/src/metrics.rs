//! `face_metrics`: what a face measures text with, for telling two files of one face apart
//! (plan 7G Task 10, OD11: `fin asset update` of a pinned font says whether the moved pins'
//! glyph metrics changed). Units per em, the vertical metrics, and the advance of every mapped
//! code point, unscaled and at the default instance; two faces with equal [`FaceMetrics`] lay
//! out the same unkerned text alike.

use cosmic_text::skrifa::instance::{LocationRef, Size};
use cosmic_text::skrifa::raw::FileRef;
use cosmic_text::skrifa::{FontRef, MetadataProvider};
use fin_core::CoreError;

/// A face's measuring metrics (see the module docs). Lengths are font units, as bits.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FaceMetrics {
    pub units_per_em: u16,
    /// Ascent, descent and leading.
    pub vertical: [u32; 3],
    /// `(code point, advance)` for every mapped code point, in code point order.
    pub advances: Vec<(u32, u32)>,
}

/// The metrics of face `index` of `bytes` (a TTF, OTF or TTC): `FONT_INVALID` when it does not
/// parse or has no such face.
pub fn face_metrics(bytes: &[u8], index: u32) -> Result<FaceMetrics, CoreError> {
    let invalid = |why: String| CoreError::new("FONT_INVALID", why);
    let font: FontRef<'_> =
        match FileRef::new(bytes).map_err(|e| invalid(format!("not a font file: {e}")))? {
            FileRef::Font(f) if index == 0 => f,
            FileRef::Font(_) => return Err(invalid(format!("no face {index}"))),
            FileRef::Collection(c) => c
                .get(index)
                .map_err(|e| invalid(format!("face {index}: {e}")))?,
        };
    let m = font.metrics(Size::unscaled(), LocationRef::default());
    let glyphs = font.glyph_metrics(Size::unscaled(), LocationRef::default());
    let advances = font
        .charmap()
        .mappings()
        .map(|(c, g)| (c, glyphs.advance_width(g).unwrap_or(0.0).to_bits()))
        .collect();
    Ok(FaceMetrics {
        units_per_em: m.units_per_em,
        vertical: [m.ascent.to_bits(), m.descent.to_bits(), m.leading.to_bits()],
        advances,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_face_equals_itself_and_differs_from_another() {
        let sans = fin_testfonts::test_sans();
        let rtl = fin_testfonts::test_rtl();
        let a = face_metrics(&sans, 0).unwrap();
        assert_eq!(a, face_metrics(&sans, 0).unwrap());
        assert!(!a.advances.is_empty());
        assert_ne!(a, face_metrics(&rtl, 0).unwrap());
        assert_eq!(face_metrics(&sans, 1).unwrap_err().code, "FONT_INVALID");
        assert_eq!(face_metrics(b"nope", 0).unwrap_err().code, "FONT_INVALID");
    }
}
