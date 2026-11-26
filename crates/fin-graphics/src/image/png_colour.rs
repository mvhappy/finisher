//! A PNG's colour chunks (#128), taken in the PNG specification's order of precedence (third
//! edition, §4.3): `cICP`, then `iCCP`, then `sRGB`, then `gAMA` and `cHRM`. The first present
//! decides, and the rest are ignored.
//!
//! Like an ICC profile ([`super::icc`]), each is classified into what the compositors can
//! draw, never interpreted further: sRGB or Display P3 primaries with a D65 white and a display
//! curve. Anything else is drawn as sRGB with `COLOUR_PROFILE_UNSUPPORTED {reason, chunk}`.
//!
//! - **`cICP`** (ITU-T H.273 code points): primaries 1 (BT.709, sRGB's) or 12 (P3 D65); a
//!   display transfer, 13 (sRGB) or BT.709's curve (1, 6, 14, 15), which the compositors' working
//!   encoding draws as it draws an sRGB image (as an ICC display curve of gamma 1.5 to 3 is);
//!   full range. Other primaries are `primaries`, PQ, HLG, linear and the rest `trc`, narrow
//!   range `range`. Matrix coefficients other than 0 (RGB) are `matrix`, and a range flag above
//!   1 `range`: `png` 0.18 refuses the whole file for either ([`refused_cicp`]), so the decode
//!   leaves that chunk out.
//! - **`iCCP`**: the profile, classified as before.
//! - **`sRGB`**: sRGB.
//! - **`gAMA` and `cHRM`**, either or both: `gAMA` must be a display curve (a decoding
//!   exponent `1 / gamma` of 1.5 to 3, as for an ICC `TRC`; else `trc`), and `cHRM`'s white must
//!   be D65 (`whitePoint`) and its primaries sRGB's or Display P3's within [`TOLERANCE`]
//!   (`primaries`). Without `cHRM` the primaries are sRGB's; without `gAMA` the curve is a
//!   display one.

use super::ImageColour;
use super::icc::{D65_XY, DISPLAY_P3, SRGB, TOLERANCE};

/// What a PNG's colour chunks decide.
pub(super) enum Chosen {
    /// No colour chunk: sRGB.
    None,
    /// The `iCCP` profile, classified by [`super::icc::classify`].
    Icc(Vec<u8>),
    /// Another chunk's answer: the colour, or why it is not one Finisher draws, with the chunk.
    Chunk(Result<ImageColour, (&'static str, &'static str)>),
}

pub(super) fn choose(info: &png::Info<'_>) -> Chosen {
    if let Some(c) = info.coding_independent_code_points {
        let full = c.is_video_full_range_image;
        return Chosen::Chunk(
            cicp(c.color_primaries, c.transfer_function, full).map_err(|r| (r, "cICP")),
        );
    }
    if let Some(p) = &info.icc_profile {
        return Chosen::Icc(p.to_vec());
    }
    if info.srgb.is_some() {
        return Chosen::Chunk(Ok(ImageColour::Srgb));
    }
    if info.gama_chunk.is_none() && info.chrm_chunk.is_none() {
        return Chosen::None;
    }
    let gamma = info.gama_chunk.map(|g| f64::from(g.into_value()));
    let xy = |p: (png::ScaledFloat, png::ScaledFloat)| {
        [f64::from(p.0.into_value()), f64::from(p.1.into_value())]
    };
    let chrm = info
        .chrm_chunk
        .map(|c| [xy(c.white), xy(c.red), xy(c.green), xy(c.blue)]);
    Chosen::Chunk(gama_chrm(gamma, chrm))
}

/// `cICP`'s answer (module docs).
fn cicp(primaries: u8, transfer: u8, full_range: bool) -> Result<ImageColour, &'static str> {
    if !full_range {
        return Err("range");
    }
    if !matches!(transfer, 1 | 6 | 13 | 14 | 15) {
        return Err("trc");
    }
    match primaries {
        1 => Ok(ImageColour::Srgb),
        12 => Ok(ImageColour::DisplayP3),
        _ => Err("primaries"),
    }
}

/// `gAMA` (the encoding exponent) and `cHRM` (white, red, green, blue CIE xy)'s answer.
fn gama_chrm(
    gamma: Option<f64>,
    chrm: Option<[[f64; 2]; 4]>,
) -> Result<ImageColour, (&'static str, &'static str)> {
    if let Some(g) = gamma
        && !(g > 0.0 && (1.5..=3.0).contains(&(1.0 / g)))
    {
        return Err(("trc", "gAMA"));
    }
    let Some([white, r, g, b]) = chrm else {
        return Ok(ImageColour::Srgb);
    };
    let near = |a: [f64; 2], b: [f64; 2]| {
        (a[0] - b[0]).abs() <= TOLERANCE && (a[1] - b[1]).abs() <= TOLERANCE
    };
    if !near(white, D65_XY) {
        return Err(("whitePoint", "cHRM"));
    }
    let is = |p: [[f64; 2]; 3]| near(r, p[0]) && near(g, p[1]) && near(b, p[2]);
    if is(SRGB) {
        Ok(ImageColour::Srgb)
    } else if is(DISPLAY_P3) {
        Ok(ImageColour::DisplayP3)
    } else {
        Err(("primaries", "cHRM"))
    }
}

/// A `cICP` chunk `png` 0.18 refuses as a whole-file error: a range flag above 1 or matrix
/// coefficients other than 0 make its `parse_cicp` answer `IoError(InvalidData)` (checked in
/// that order), which, unlike the format errors it skips in other ancillary chunks, fails the
/// decode. Its byte range (the whole chunk) and why (`range`, `matrix`), found before `PLTE`
/// and `IDAT` (where a `cICP` must be; one after them `png` skips as a format error), and only
/// when its CRC holds (`png` skips an ancillary chunk whose CRC fails, so that one is never
/// read). The caller decodes without the chunk and draws the image as sRGB with the warning
/// (#128 review).
pub(super) fn refused_cicp(bytes: &[u8]) -> Option<(std::ops::Range<usize>, &'static str)> {
    let mut at: usize = 8;
    while let Some(head) = bytes.get(at..at.checked_add(8)?) {
        let len = u32::from_be_bytes([head[0], head[1], head[2], head[3]]) as usize;
        let data = at.checked_add(8)?;
        let crc_at = data.checked_add(len)?;
        let end = crc_at.checked_add(4)?;
        match &head[4..8] {
            b"PLTE" | b"IDAT" => return None,
            b"cICP" if len == 4 => {
                let crc = bytes.get(crc_at..end)?;
                let crc = u32::from_be_bytes([crc[0], crc[1], crc[2], crc[3]]);
                if crc32fast::hash(bytes.get(at.checked_add(4)?..crc_at)?) != crc {
                    return None;
                }
                let d = bytes.get(data..crc_at)?;
                return match (d[2], d[3]) {
                    (_, 2..) => Some((at..end, "range")),
                    (0, _) => None,
                    _ => Some((at..end, "matrix")),
                };
            }
            _ => at = end,
        }
    }
    None
}
