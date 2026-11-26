//! Image fixtures written in code (feature `testing`; spec §2.8, §13.3: no fixture file): PNG
//! through `png`'s encoder, lossless WebP through `image-webp`'s, a minimal JPEG writer (baseline
//! and spectral-selection progressive, 4:4:4, every quantiser 1, CMYK with an Adobe marker) for
//! tests only, and the EXIF and ICC blocks they carry.

mod jpeg;

pub use jpeg::{JpegMode, JpegOptions, Sampling, jpeg, jpeg_cmyk, jpeg_with};

use super::icc::D50;

/// Metadata a fixture carries: an ICC profile, raw EXIF (TIFF) data and (PNG only) the `sRGB`,
/// `cICP`, `gAMA` and `cHRM` chunks.
#[derive(Debug, Clone, Default)]
pub struct Meta {
    pub icc: Option<Vec<u8>>,
    pub exif: Option<Vec<u8>>,
    pub srgb: bool,
    /// `cICP`: primaries, transfer, matrix, full-range flag.
    pub cicp: Option<[u8; 4]>,
    /// `gAMA`: the encoding exponent (0.45455 for a 2.2 display).
    pub gama: Option<f64>,
    /// `cHRM`: white, red, green and blue CIE xy.
    pub chrm: Option<[[f64; 2]; 4]>,
}

/// How [`png_custom`] codes its samples: colour type, bit depth, `PLTE` (RGB triples) and
/// `tRNS`.
#[derive(Debug, Clone)]
pub struct PngSpec {
    pub color: png::ColorType,
    pub depth: png::BitDepth,
    pub palette: Option<Vec<u8>>,
    pub trns: Option<Vec<u8>>,
}

impl PngSpec {
    fn rgba(depth: png::BitDepth) -> Self {
        PngSpec {
            color: png::ColorType::Rgba,
            depth,
            palette: None,
            trns: None,
        }
    }
}

/// A PNG of `frames`, each the packed samples of one picture as `spec` codes them; more than one
/// makes an APNG whose default image is the first frame. `meta` goes in `iCCP`, `eXIf` and
/// `sRGB` (perceptual).
pub fn png_custom(
    width: u32,
    height: u32,
    spec: &PngSpec,
    frames: &[&[u8]],
    meta: &Meta,
) -> Vec<u8> {
    let mut info = png::Info::with_size(width, height);
    info.color_type = spec.color;
    info.bit_depth = spec.depth;
    info.palette = spec.palette.clone().map(Into::into);
    info.trns = spec.trns.clone().map(Into::into);
    info.icc_profile = meta.icc.clone().map(Into::into);
    info.exif_metadata = meta.exif.clone().map(Into::into);
    info.source_gamma = meta.gama.map(|g| png::ScaledFloat::new(g as f32));
    info.source_chromaticities = meta.chrm.map(|[w, r, g, b]| {
        let f = |p: [f64; 2]| (p[0] as f32, p[1] as f32);
        png::SourceChromaticities::new(f(w), f(r), f(g), f(b))
    });
    let mut out = Vec::new();
    let mut e = png::Encoder::with_info(&mut out, info).expect("a PNG header");
    if frames.len() > 1 {
        e.set_animated(frames.len() as u32, 0).expect("an APNG");
    }
    let mut w = e.write_header().expect("a PNG header");
    for f in frames {
        w.write_image_data(f).expect("PNG data");
    }
    w.finish().expect("a PNG");
    if meta.srgb {
        // `png` writes `sRGB` or `iCCP`, never both: insert the chunk after `IHDR` by hand.
        out.splice(33..33, chunk(b"sRGB", &[0]));
    }
    if let Some(c) = meta.cicp {
        // `png` does not write `cICP`: after `IHDR` too.
        out.splice(33..33, chunk(b"cICP", &c));
    }
    out
}

/// A PNG chunk: length, type, data and CRC.
fn chunk(kind: &[u8; 4], data: &[u8]) -> Vec<u8> {
    let mut c = (data.len() as u32).to_be_bytes().to_vec();
    c.extend(kind);
    c.extend(data);
    let crc = crc32(&c[4..]);
    c.extend(crc.to_be_bytes());
    c
}

/// An 8-bit straight-alpha RGBA PNG.
pub fn png(width: u32, height: u32, rgba: &[u8], meta: &Meta) -> Vec<u8> {
    let spec = PngSpec::rgba(png::BitDepth::Eight);
    png_custom(width, height, &spec, &[rgba], meta)
}

/// A 16-bit straight-alpha RGBA PNG.
pub fn png16(width: u32, height: u32, rgba: &[u16]) -> Vec<u8> {
    let data: Vec<u8> = rgba.iter().flat_map(|v| v.to_be_bytes()).collect();
    let spec = PngSpec::rgba(png::BitDepth::Sixteen);
    png_custom(width, height, &spec, &[&data], &Meta::default())
}

/// A PNG whose header claims `width × height` (8-bit RGBA) and that has no pixel data.
pub fn png_header_only(width: u32, height: u32) -> Vec<u8> {
    let mut out = b"\x89PNG\r\n\x1a\n".to_vec();
    let mut ihdr = Vec::new();
    ihdr.extend(width.to_be_bytes());
    ihdr.extend(height.to_be_bytes());
    ihdr.extend([8, 6, 0, 0, 0]);
    for (kind, data) in [(b"IHDR", &ihdr[..]), (b"IDAT", &[][..]), (b"IEND", &[][..])] {
        out.extend((data.len() as u32).to_be_bytes());
        let start = out.len();
        out.extend(kind);
        out.extend(data);
        let crc = crc32(&out[start..]);
        out.extend(crc.to_be_bytes());
    }
    out
}

/// An 8-bit RGBA PNG interlaced with Adam7 (`png`'s encoder does not interlace): each pass's
/// rows unfiltered, in a zlib stream of stored (uncompressed) blocks.
pub fn png_interlaced(width: u32, height: u32, rgba: &[u8]) -> Vec<u8> {
    let (w, h) = (width as usize, height as usize);
    let mut raw = Vec::new();
    for (x0, dx, y0, dy) in [
        (0, 8, 0, 8),
        (4, 8, 0, 8),
        (0, 4, 4, 8),
        (2, 4, 0, 4),
        (0, 2, 2, 4),
        (1, 2, 0, 2),
        (0, 1, 1, 2),
    ] {
        if x0 >= w || y0 >= h {
            continue;
        }
        for y in (y0..h).step_by(dy) {
            raw.push(0); // filter: none
            for x in (x0..w).step_by(dx) {
                raw.extend(&rgba[4 * (y * w + x)..4 * (y * w + x) + 4]);
            }
        }
    }
    let mut z = vec![0x78, 0x01];
    let blocks: Vec<&[u8]> = raw.chunks(65_535).collect();
    for (i, b) in blocks.iter().enumerate() {
        z.push(u8::from(i + 1 == blocks.len()));
        z.extend((b.len() as u16).to_le_bytes());
        z.extend((!(b.len() as u16)).to_le_bytes());
        z.extend(*b);
    }
    let (mut a, mut b) = (1u32, 0u32);
    for &v in &raw {
        a = (a + u32::from(v)) % 65_521;
        b = (b + a) % 65_521;
    }
    z.extend((b << 16 | a).to_be_bytes());
    let mut ihdr = Vec::new();
    ihdr.extend(width.to_be_bytes());
    ihdr.extend(height.to_be_bytes());
    ihdr.extend([8, 6, 0, 0, 1]);
    let mut out = b"\x89PNG\r\n\x1a\n".to_vec();
    for (kind, data) in [(b"IHDR", &ihdr[..]), (b"IDAT", &z[..]), (b"IEND", &[][..])] {
        out.extend((data.len() as u32).to_be_bytes());
        let start = out.len();
        out.extend(kind);
        out.extend(data);
        let crc = crc32(&out[start..]);
        out.extend(crc.to_be_bytes());
    }
    out
}

fn crc32(bytes: &[u8]) -> u32 {
    let mut c = 0xffff_ffffu32;
    for &b in bytes {
        c ^= u32::from(b);
        for _ in 0..8 {
            c = if c & 1 == 1 {
                0xedb8_8320 ^ (c >> 1)
            } else {
                c >> 1
            };
        }
    }
    !c
}

/// A lossless WebP of straight-alpha RGBA (coded as RGB, without alpha, when it is opaque).
pub fn webp_lossless(width: u32, height: u32, rgba: &[u8], meta: &Meta) -> Vec<u8> {
    let mut out = Vec::new();
    let mut e = image_webp::WebPEncoder::new(&mut out);
    if let Some(icc) = &meta.icc {
        e.set_icc_profile(icc.clone());
    }
    if let Some(exif) = &meta.exif {
        e.set_exif_metadata(exif.clone());
    }
    if rgba.chunks(4).all(|p| p[3] == 255) {
        let rgb: Vec<u8> = rgba.chunks(4).flat_map(|p| [p[0], p[1], p[2]]).collect();
        e.encode(&rgb, width, height, image_webp::ColorType::Rgb8)
    } else {
        e.encode(rgba, width, height, image_webp::ColorType::Rgba8)
    }
    .expect("a WebP");
    out
}

/// An animated WebP (`VP8X`, `ANIM`, one `ANMF` a frame): each frame a lossless picture of the
/// whole canvas, drawn without blending, 100 ms.
pub fn webp_animated(width: u32, height: u32, frames: &[&[u8]]) -> Vec<u8> {
    fn chunk(out: &mut Vec<u8>, fourcc: &[u8; 4], data: &[u8]) {
        out.extend(fourcc);
        out.extend((data.len() as u32).to_le_bytes());
        out.extend(data);
        if data.len() % 2 == 1 {
            out.push(0);
        }
    }
    let le24 = |v: u32| v.to_le_bytes()[..3].to_vec();
    let mut body = b"WEBP".to_vec();
    let vp8x = [vec![0x12, 0, 0, 0], le24(width - 1), le24(height - 1)].concat();
    chunk(&mut body, b"VP8X", &vp8x);
    chunk(&mut body, b"ANIM", &[0, 0, 0, 0, 0, 0]);
    for f in frames {
        let still = webp_lossless(width, height, f, &Meta::default());
        let mut anmf = [
            le24(0),
            le24(0),
            le24(width - 1),
            le24(height - 1),
            le24(100),
        ]
        .concat();
        anmf.push(0b10); // no blending, no disposal
        anmf.extend(&still[12..]); // its `VP8L` chunk
        chunk(&mut body, b"ANMF", &anmf);
    }
    let mut out = b"RIFF".to_vec();
    out.extend((body.len() as u32).to_le_bytes());
    out.extend(body);
    out
}

/// Raw EXIF (little-endian TIFF) holding only `Orientation = tag`.
pub fn exif_orientation(tag: u16) -> Vec<u8> {
    let mut t = b"II\x2a\x00".to_vec();
    t.extend(8u32.to_le_bytes());
    t.extend(1u16.to_le_bytes());
    t.extend(0x0112u16.to_le_bytes()); // Orientation
    t.extend(3u16.to_le_bytes()); // SHORT
    t.extend(1u32.to_le_bytes());
    t.extend(tag.to_le_bytes());
    t.extend([0, 0]);
    t.extend(0u32.to_le_bytes()); // no next IFD
    t
}

fn s15(v: f64) -> [u8; 4] {
    ((v * 65_536.0).round() as i32).to_be_bytes()
}

/// A channel curve (`rTRC`, `gTRC`, `bTRC`) as [`icc_rgb_curve`] writes it.
#[derive(Debug, Clone, PartialEq)]
pub enum Curve {
    /// `curv` with one entry: a pure gamma (u8Fixed8).
    Gamma(f64),
    /// `curv` with a table of entries.
    Table(Vec<u16>),
    /// `para` of a function type (0 to 4) and its parameters, gamma first.
    Para(u16, Vec<f64>),
}

/// A matrix/TRC RGB display profile (ICC v4 layout): `colorants` are the D50-adapted XYZ of
/// red, green and blue (`rXYZ`, `gXYZ`, `bXYZ`), `white` the media white (`wtpt`), and each
/// channel's curve a pure `gamma` (`curv` with one entry).
pub fn icc_rgb(colorants: [[f64; 3]; 3], white: [f64; 3], gamma: f64) -> Vec<u8> {
    icc_rgb_curve(colorants, white, &Curve::Gamma(gamma))
}

/// [`icc_rgb`] with each channel's curve `curve`.
pub fn icc_rgb_curve(colorants: [[f64; 3]; 3], white: [f64; 3], curve: &Curve) -> Vec<u8> {
    let xyz = |v: [f64; 3]| -> Vec<u8> {
        let mut d = b"XYZ \0\0\0\0".to_vec();
        for c in v {
            d.extend(s15(c));
        }
        d
    };
    let curv = match curve {
        Curve::Gamma(g) => {
            let mut d = b"curv\0\0\0\0".to_vec();
            d.extend(1u32.to_be_bytes());
            d.extend(((g * 256.0).round() as u16).to_be_bytes());
            d
        }
        Curve::Table(t) => {
            let mut d = b"curv\0\0\0\0".to_vec();
            d.extend((t.len() as u32).to_be_bytes());
            d.extend(t.iter().flat_map(|v| v.to_be_bytes()));
            d
        }
        Curve::Para(kind, params) => {
            let mut d = b"para\0\0\0\0".to_vec();
            d.extend(kind.to_be_bytes());
            d.extend([0, 0]);
            d.extend(params.iter().flat_map(|&v| s15(v)));
            d
        }
    };
    let datas = [
        (b"rXYZ", xyz(colorants[0])),
        (b"gXYZ", xyz(colorants[1])),
        (b"bXYZ", xyz(colorants[2])),
        (b"wtpt", xyz(white)),
        (b"rTRC", curv.clone()),
        (b"gTRC", curv.clone()),
        (b"bTRC", curv),
    ];
    let mut header = vec![0u8; 128];
    header[8..12].copy_from_slice(&[4, 0x30, 0, 0]);
    header[12..16].copy_from_slice(b"mntr");
    header[16..20].copy_from_slice(b"RGB ");
    header[20..24].copy_from_slice(b"XYZ ");
    header[36..40].copy_from_slice(b"acsp");
    for (i, c) in D50.iter().enumerate() {
        header[68 + 4 * i..72 + 4 * i].copy_from_slice(&s15(*c));
    }
    let mut table = (datas.len() as u32).to_be_bytes().to_vec();
    let mut body = Vec::new();
    let base = 128 + 4 + 12 * datas.len();
    for (sig, d) in &datas {
        table.extend(*sig);
        table.extend(((base + body.len()) as u32).to_be_bytes());
        table.extend((d.len() as u32).to_be_bytes());
        body.extend(d);
        while body.len() % 4 != 0 {
            body.push(0);
        }
    }
    let mut out = header;
    out.extend(table);
    out.extend(body);
    let size = (out.len() as u32).to_be_bytes();
    out[..4].copy_from_slice(&size);
    out
}
