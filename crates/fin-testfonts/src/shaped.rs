//! Fonts for glyph-level shaping tests (6D Task 18): a kerned pair and an Arabic face.
//!
//! New files beside the 4C fonts, whose bytes (and so the committed layout hashes) never move.

use write_fonts::dump_table;
use write_fonts::tables::gpos::{
    Gpos, PairPos, PairSet, PairValueRecord, PositionLookup, ValueRecord,
};
use write_fonts::tables::layout::{
    CoverageTable, Feature, FeatureList, FeatureRecord, LangSys, Lookup, LookupFlag, LookupList,
    Script, ScriptList, ScriptRecord,
};
use write_fonts::types::{GlyphId16, Tag};

use crate::{SANS, Spec, assemble_with, chars_of};

/// The kerned pair of [`test_kerned`]: `A` then `V`.
pub const KERN_PAIR: (char, char) = ('A', 'V');
/// How far [`KERN_PAIR`]'s second glyph moves towards the first, in font units (the first
/// glyph's advance shrinks by this much).
pub const KERN_VALUE: i16 = -150;

/// `TestKern` Regular: `TestSans`' glyphs and advances, plus a `GPOS` `kern` feature (`DFLT`
/// and `latn`) with one pair: [`KERN_PAIR`] at [`KERN_VALUE`].
pub const KERN: Spec = Spec {
    family: "TestKern",
    ..SANS
};

const ARABIC_CHARS: &str = "ابتثجحخدذرزسشصضطظعغفقكلمنهوي 0123456789";

fn arabic_advance(c: char) -> u16 {
    match c {
        ' ' => 250,
        '0'..='9' => 550,
        _ => 600,
    }
}

/// `TestArabic` Regular: the 28 Arabic letters (600 units each, isolated forms only: there is
/// no `GSUB`, so letters never join), the space (250) and the digits (550).
pub const ARABIC: Spec = Spec {
    family: "TestArabic",
    weight: 400,
    italic: false,
    chars: ARABIC_CHARS,
    advance: arabic_advance,
    ink: None,
};

/// The glyph id `spec`'s fonts give `c` (glyphs follow [`Spec::chars`] after `.notdef`).
pub fn glyph_id(spec: &Spec, c: char) -> Option<u16> {
    let i = chars_of(spec).iter().position(|&x| x == c)?;
    Some(i as u16 + 1)
}

pub fn test_kerned() -> Vec<u8> {
    let gid = |c| GlyphId16::new(glyph_id(&KERN, c).expect("a TestSans character"));
    let pair = PairValueRecord::new(
        gid(KERN_PAIR.1),
        ValueRecord::new().with_x_advance(KERN_VALUE),
        ValueRecord::new(),
    );
    let subtable = PairPos::format_1(
        CoverageTable::from(vec![gid(KERN_PAIR.0)]),
        vec![PairSet::new(vec![pair])],
    );
    let lookup = PositionLookup::Pair(Lookup::new(LookupFlag::empty(), vec![subtable]));
    let script = || Script::new(Some(LangSys::new(vec![0])), vec![]);
    let scripts = ScriptList::new(vec![
        ScriptRecord::new(Tag::new(b"DFLT"), script()),
        ScriptRecord::new(Tag::new(b"latn"), script()),
    ]);
    let features = FeatureList::new(vec![FeatureRecord::new(
        Tag::new(b"kern"),
        Feature::new(None, vec![0]),
    )]);
    let gpos = Gpos::new(scripts, features, LookupList::new(vec![lookup]));
    let gpos = dump_table(&gpos).expect("a valid GPOS");
    assemble_with(&KERN, None, None, None, &[(b"GPOS", &gpos)])
}

pub fn test_arabic() -> Vec<u8> {
    crate::build(&ARABIC)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shaping_fonts_are_deterministic() {
        assert_eq!(test_kerned(), test_kerned());
        assert_eq!(test_arabic(), test_arabic());
        assert_eq!(glyph_id(&KERN, 'a'), Some(1));
        assert_eq!(glyph_id(&ARABIC, 'ب'), Some(2));
        assert_eq!(glyph_id(&ARABIC, '€'), None);
    }
}
