//! The PNG encoding of a frame the worker writes (`out/*.png`: looks, thumbnails, filmstrip
//! sprites). Fixed settings, so the same pixels are always the same bytes: 8-bit, `Fast`
//! compression (it falls back to stored blocks on data it cannot compress, which bounds the
//! size), `Adaptive` filters. A frame whose every alpha is 255 is written as RGB (colour type
//! 2), any other as RGBA (colour type 6), so one job's files may mix the two (#362): an opaque
//! frame is then at most 3 bytes a pixel plus a filter byte a row and the framing, whatever it
//! shows.

use std::io::Write;

/// Whether every pixel of an 8-bit RGBA buffer has alpha 255.
pub fn opaque(rgba: &[u8]) -> bool {
    rgba.as_chunks::<4>().0.iter().all(|p| p[3] == 255)
}

/// Encodes `rgba` (8-bit RGBA, `width * height * 4` bytes) as a PNG into `w`.
pub fn encode<W: Write>(
    w: W,
    width: u32,
    height: u32,
    rgba: &[u8],
) -> Result<(), png::EncodingError> {
    let rgb;
    let (colour, data) = if opaque(rgba) {
        rgb = rgba
            .as_chunks::<4>()
            .0
            .iter()
            .flat_map(|p| [p[0], p[1], p[2]])
            .collect::<Vec<u8>>();
        (png::ColorType::Rgb, rgb.as_slice())
    } else {
        (png::ColorType::Rgba, rgba)
    };
    let mut enc = png::Encoder::new(w, width, height);
    enc.set_color(colour);
    enc.set_depth(png::BitDepth::Eight);
    enc.set_compression(png::Compression::Fast);
    enc.set_filter(png::Filter::Adaptive);
    let mut png = enc.write_header()?;
    png.write_image_data(data)?;
    png.finish()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The built-in loop's per-image byte cap (`IMAGE_LIMITS.bytes`, 3.75 MiB).
    const BYTE_CAP: usize = 3_932_160;
    /// `fin`'s default-frame pixel cap (`DEFAULT_FRAME_MAX_PIXELS`).
    const MAX_PIXELS: usize = 1_266_000;

    /// Grain: every channel from a seeded xorshift, alpha 255 (incompressible, the worst case).
    fn noise(width: u32, height: u32, seed: u64) -> Vec<u8> {
        let mut s = seed | 1;
        let mut out = Vec::with_capacity(width as usize * height as usize * 4);
        for _ in 0..width as usize * height as usize {
            s ^= s << 13;
            s ^= s >> 7;
            s ^= s << 17;
            let b = s.to_le_bytes();
            out.extend_from_slice(&[b[0], b[1], b[2], 255]);
        }
        out
    }

    fn png_of(width: u32, height: u32, rgba: &[u8]) -> Vec<u8> {
        let mut out = Vec::new();
        encode(&mut out, width, height, rgba).unwrap();
        out
    }

    /// The colour type and the pixels, expanded to RGBA.
    fn decode(bytes: &[u8]) -> (png::ColorType, Vec<u8>) {
        let mut r = png::Decoder::new(std::io::Cursor::new(bytes))
            .read_info()
            .unwrap();
        let mut buf = vec![0; r.output_buffer_size().unwrap()];
        let info = r.next_frame(&mut buf).unwrap();
        buf.truncate(info.buffer_size());
        let rgba = match info.color_type {
            png::ColorType::Rgb => buf
                .as_chunks::<3>()
                .0
                .iter()
                .flat_map(|p| [p[0], p[1], p[2], 255])
                .collect(),
            png::ColorType::Rgba => buf,
            other => panic!("colour type {other:?}"),
        };
        (info.color_type, rgba)
    }

    #[test]
    fn a_grainy_default_frame_is_rgb_and_under_the_byte_cap() {
        // 16:9, its portrait, and the most rows a default frame can have (633x2000).
        for (w, h) in [(1500, 844), (844, 1500), (633, 2000)] {
            assert!(w as usize * h as usize <= MAX_PIXELS);
            let rgba = noise(w, h, 0x362);
            let bytes = png_of(w, h, &rgba);
            let (colour, back) = decode(&bytes);
            assert_eq!(colour, png::ColorType::Rgb, "{w}x{h}");
            assert_eq!(back, rgba, "{w}x{h}");
            // Stored: 3 B/px plus a filter byte a row, plus framing under 4 KiB.
            let stored = 3 * w as usize * h as usize + h as usize;
            assert!(
                bytes.len() <= stored + 4096,
                "{w}x{h}: {} bytes",
                bytes.len()
            );
            assert!(bytes.len() < BYTE_CAP, "{w}x{h}: {} bytes", bytes.len());
        }
    }

    #[test]
    fn one_transparent_pixel_keeps_rgba() {
        let mut rgba = noise(64, 36, 7);
        rgba[4 * 100 + 3] = 254;
        let (colour, back) = decode(&png_of(64, 36, &rgba));
        assert_eq!(colour, png::ColorType::Rgba);
        assert_eq!(back, rgba);
    }

    #[test]
    fn the_same_pixels_are_the_same_bytes() {
        let rgba = noise(320, 180, 11);
        assert_eq!(png_of(320, 180, &rgba), png_of(320, 180, &rgba));
        let mut clear = rgba.clone();
        clear[3] = 0;
        assert_eq!(png_of(320, 180, &clear), png_of(320, 180, &clear));
    }

    #[test]
    fn opacity_is_every_alpha_at_255() {
        assert!(opaque(&[]));
        assert!(opaque(&[1, 2, 3, 255, 0, 0, 0, 255]));
        assert!(!opaque(&[1, 2, 3, 255, 0, 0, 0, 0]));
    }
}
