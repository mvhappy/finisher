//! EXIF orientation (6D Decision 12): the `Orientation` tag of the primary image, read by
//! `kamadak-exif` from raw TIFF data (a leading `Exif\0\0`, as some WebP writers keep it, is
//! skipped), and applied to the pixels. A tag that is absent, out of 1–8 or in EXIF that does
//! not parse is 1 (as stored).

/// The orientation (1–8) in `exif`, 1 when there is none.
pub fn orientation(exif: &[u8]) -> u8 {
    let tiff = exif.strip_prefix(b"Exif\0\0").unwrap_or(exif);
    let Ok(parsed) = ::exif::Reader::new().read_raw(tiff.to_vec()) else {
        return 1;
    };
    parsed
        .get_field(::exif::Tag::Orientation, ::exif::In::PRIMARY)
        .and_then(|f| f.value.get_uint(0))
        .and_then(|v| u8::try_from(v).ok())
        .filter(|v| (1..=8).contains(v))
        .unwrap_or(1)
}

/// `rgba` (4 bytes a pixel, `width × height`, stored orientation) turned to display orientation
/// for `orientation`: `(width, height, pixels)`. Displayed `(x, y)` takes the stored pixel at
/// (`W`, `H` the stored size):
///
/// | tag | meaning | stored pixel |
/// |---|---|---|
/// | 1 | as stored | `(x, y)` |
/// | 2 | mirrored horizontally | `(W−1−x, y)` |
/// | 3 | rotated 180° | `(W−1−x, H−1−y)` |
/// | 4 | mirrored vertically | `(x, H−1−y)` |
/// | 5 | transposed | `(y, x)` |
/// | 6 | rotated 90° clockwise | `(y, H−1−x)` |
/// | 7 | transversed | `(W−1−y, H−1−x)` |
/// | 8 | rotated 90° counter-clockwise | `(W−1−y, x)` |
pub fn apply(orientation: u8, width: u32, height: u32, rgba: Vec<u8>) -> (u32, u32, Vec<u8>) {
    if !(2..=8).contains(&orientation) {
        return (width, height, rgba);
    }
    let (w, h) = (width as usize, height as usize);
    let (ow, oh) = if orientation >= 5 { (h, w) } else { (w, h) };
    let mut out = vec![0u8; rgba.len()];
    for y in 0..oh {
        for x in 0..ow {
            let (sx, sy) = match orientation {
                2 => (w - 1 - x, y),
                3 => (w - 1 - x, h - 1 - y),
                4 => (x, h - 1 - y),
                5 => (y, x),
                6 => (y, h - 1 - x),
                7 => (w - 1 - y, h - 1 - x),
                _ => (w - 1 - y, x),
            };
            let (s, d) = (4 * (sy * w + sx), 4 * (y * ow + x));
            out[d..d + 4].copy_from_slice(&rgba[s..s + 4]);
        }
    }
    (ow as u32, oh as u32, out)
}
