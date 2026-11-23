//! `TestEmoji`: a bitmap colour-emoji test font (6D Task 21). `TestSans`-like metrics (1000
//! units per em) with `a`, `b`, `c`, the space and U+1F600, whose glyph has a rectangle outline
//! **and** one `CBLC`/`CBDT` strike (index format 1, image format 17: small metrics and a PNG).
//! The caller supplies the PNG bytes (any bytes: a test of a malformed strike passes garbage), so
//! the font carries no image data of its own.

use super::{Spec, assemble_with};

/// The code point whose glyph carries the bitmap.
pub const EMOJI: char = '\u{1F600}';

/// One strike of [`test_emoji_strikes`]: `ppem_x` and `ppem_y` pixels per em, and the glyph's
/// `SmallGlyphMetrics` (the bitmap's size, its left bearing, and its top above the baseline,
/// in strike pixels).
#[derive(Clone, Copy, Debug)]
pub struct EmojiStrike {
    pub ppem_x: u8,
    pub ppem_y: u8,
    pub width: u8,
    pub height: u8,
    pub bearing_x: i8,
    pub bearing_y: i8,
}

fn advance(c: char) -> u16 {
    if c == EMOJI { 1000 } else { 500 }
}

const SPEC: Spec = Spec {
    family: "TestEmoji",
    weight: 400,
    italic: false,
    chars: "abc \u{1F600}",
    advance,
    ink: None,
};

/// The glyph id of [`EMOJI`] in [`test_emoji`].
pub fn emoji_glyph_id() -> u16 {
    super::glyph_id(&SPEC, EMOJI).expect("the emoji is mapped")
}

/// The font with one strike: `png` is the emoji glyph's bitmap at `strike`.
pub fn test_emoji(png: &[u8], strike: EmojiStrike) -> Vec<u8> {
    test_emoji_strikes(&[(png, strike)])
}

/// The font with one strike per `(png, strike)`, in the order given.
pub fn test_emoji_strikes(strikes: &[(&[u8], EmojiStrike)]) -> Vec<u8> {
    fn put16(out: &mut Vec<u8>, vs: &[u16]) {
        vs.iter().for_each(|v| out.extend(v.to_be_bytes()));
    }
    fn put32(out: &mut Vec<u8>, vs: &[u32]) {
        vs.iter().for_each(|v| out.extend(v.to_be_bytes()));
    }
    let gid = emoji_glyph_id();

    // CBDT: version 3.0, then each strike's glyph: SmallGlyphMetrics, the data length, the PNG.
    let mut cbdt = Vec::new();
    put16(&mut cbdt, &[3, 0]);
    let mut records = Vec::new();
    for (png, st) in strikes {
        let at = cbdt.len() as u32;
        cbdt.extend([
            st.height,
            st.width,
            st.bearing_x as u8,
            st.bearing_y as u8,
            st.width,
        ]);
        put32(&mut cbdt, &[png.len() as u32]);
        cbdt.extend(*png);
        records.push((at, cbdt.len() as u32 - at));
    }

    // CBLC: version 3.0, the BitmapSize records, then each strike's index subtable array and
    // one format 1 subtable (24 bytes).
    let mut cblc = Vec::new();
    put16(&mut cblc, &[3, 0]);
    put32(&mut cblc, &[strikes.len() as u32]);
    let arrays_at = 8 + 48 * strikes.len() as u32;
    for (i, (_, st)) in strikes.iter().enumerate() {
        put32(&mut cblc, &[arrays_at + 24 * i as u32, 24, 1, 0]);
        // Horizontal then vertical SbitLineMetrics (12 bytes each).
        let line = [st.bearing_y as u8, 0, st.width, 0, 0, 0, 0, 0, 0, 0, 0, 0];
        cblc.extend(line);
        cblc.extend(line);
        put16(&mut cblc, &[gid, gid]);
        // ppemX, ppemY, bit depth (32: colour), flags (horizontal).
        cblc.extend([st.ppem_x, st.ppem_y, 32, 1]);
    }
    for &(at, len) in &records {
        // IndexSubTableArray: first and last glyph, the subtable's offset from the array.
        put16(&mut cblc, &[gid, gid]);
        put32(&mut cblc, &[8]);
        // IndexSubTable 1: format, image format 17, the image data's offset in `CBDT`, offsets.
        put16(&mut cblc, &[1, 17]);
        put32(&mut cblc, &[at, 0, len]);
    }

    assemble_with(
        &SPEC,
        None,
        None,
        None,
        &[(b"CBLC", &cblc), (b"CBDT", &cbdt)],
    )
}
