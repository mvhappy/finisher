//! Image fixtures written in code (feature `testing`; spec §2.8, §13.3: no fixture file): PNG
//! through `png`'s encoder, lossless WebP through `image-webp`'s, a minimal JPEG writer (baseline
//! and spectral-selection progressive, 4:4:4, every quantiser 1, CMYK with an Adobe marker) for
//! tests only, and the EXIF and ICC blocks they carry.

use std::f64::consts::PI;

use super::icc::D50;

/// Metadata a fixture carries: an ICC profile and raw EXIF (TIFF) data.
#[derive(Debug, Clone, Default)]
pub struct Meta {
    pub icc: Option<Vec<u8>>,
    pub exif: Option<Vec<u8>>,
}

fn png_with(width: u32, height: u32, depth: png::BitDepth, data: &[u8], meta: &Meta) -> Vec<u8> {
    let mut info = png::Info::with_size(width, height);
    info.color_type = png::ColorType::Rgba;
    info.bit_depth = depth;
    info.icc_profile = meta.icc.clone().map(Into::into);
    info.exif_metadata = meta.exif.clone().map(Into::into);
    let mut out = Vec::new();
    let mut w = png::Encoder::with_info(&mut out, info)
        .expect("a PNG header")
        .write_header()
        .expect("a PNG header");
    w.write_image_data(data).expect("PNG data");
    w.finish().expect("a PNG");
    out
}

/// An 8-bit straight-alpha RGBA PNG.
pub fn png(width: u32, height: u32, rgba: &[u8], meta: &Meta) -> Vec<u8> {
    png_with(width, height, png::BitDepth::Eight, rgba, meta)
}

/// A 16-bit straight-alpha RGBA PNG.
pub fn png16(width: u32, height: u32, rgba: &[u16]) -> Vec<u8> {
    let data: Vec<u8> = rgba.iter().flat_map(|v| v.to_be_bytes()).collect();
    png_with(
        width,
        height,
        png::BitDepth::Sixteen,
        &data,
        &Meta::default(),
    )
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

/// A lossless WebP of straight-alpha RGBA.
pub fn webp_lossless(width: u32, height: u32, rgba: &[u8], meta: &Meta) -> Vec<u8> {
    let mut out = Vec::new();
    let mut e = image_webp::WebPEncoder::new(&mut out);
    if let Some(icc) = &meta.icc {
        e.set_icc_profile(icc.clone());
    }
    if let Some(exif) = &meta.exif {
        e.set_exif_metadata(exif.clone());
    }
    e.encode(rgba, width, height, image_webp::ColorType::Rgba8)
        .expect("a WebP");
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

/// A matrix/TRC RGB display profile (ICC v4 layout): `colorants` are the D50-adapted XYZ of
/// red, green and blue (`rXYZ`, `gXYZ`, `bXYZ`), `white` the media white (`wtpt`), and each
/// channel's curve a pure `gamma` (`curv` with one entry).
pub fn icc_rgb(colorants: [[f64; 3]; 3], white: [f64; 3], gamma: f64) -> Vec<u8> {
    let xyz = |v: [f64; 3]| -> Vec<u8> {
        let mut d = b"XYZ \0\0\0\0".to_vec();
        for c in v {
            d.extend(s15(c));
        }
        d
    };
    let mut curv = b"curv\0\0\0\0".to_vec();
    curv.extend(1u32.to_be_bytes());
    curv.extend(((gamma * 256.0).round() as u16).to_be_bytes());
    curv.extend([0, 0]);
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

/// How [`jpeg`] lays out its scans.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum JpegMode {
    /// SOF0, one interleaved scan.
    Baseline,
    /// SOF2, spectral selection only: an interleaved DC scan, then one AC scan per component.
    Progressive,
}

/// A JPEG of 8-bit RGB (YCbCr 4:4:4, every quantiser 1, JFIF), `meta` in `APP1`/`APP2`.
pub fn jpeg(width: u32, height: u32, rgb: &[u8], mode: JpegMode, meta: &Meta) -> Vec<u8> {
    let planes: Vec<Vec<f64>> = (0..3)
        .map(|c| {
            rgb.chunks(3)
                .map(|p| {
                    let (r, g, b) = (f64::from(p[0]), f64::from(p[1]), f64::from(p[2]));
                    match c {
                        0 => 0.299 * r + 0.587 * g + 0.114 * b,
                        1 => -0.168_736 * r - 0.331_264 * g + 0.5 * b + 128.0,
                        _ => 0.5 * r - 0.418_688 * g - 0.081_312 * b + 128.0,
                    }
                })
                .collect()
        })
        .collect();
    write_jpeg(width, height, &planes, mode, meta, false)
}

/// A baseline CMYK JPEG (Adobe `APP14`, transform 0) of 8-bit CMYK samples.
pub fn jpeg_cmyk(width: u32, height: u32, cmyk: &[u8]) -> Vec<u8> {
    let planes: Vec<Vec<f64>> = (0..4)
        .map(|c| cmyk.chunks(4).map(|p| f64::from(p[c])).collect())
        .collect();
    write_jpeg(
        width,
        height,
        &planes,
        JpegMode::Baseline,
        &Meta::default(),
        true,
    )
}

fn segment(out: &mut Vec<u8>, marker: u8, data: &[u8]) {
    out.extend([0xff, marker]);
    out.extend(((data.len() + 2) as u16).to_be_bytes());
    out.extend(data);
}

/// Zig-zag position k → natural (row-major) index.
fn zigzag() -> [usize; 64] {
    let mut z = [0; 64];
    let mut k = 0;
    for s in 0..15usize {
        let rows: Vec<usize> = (s.saturating_sub(7)..=s.min(7)).collect();
        let rows: Vec<usize> = if s % 2 == 0 {
            rows.into_iter().rev().collect()
        } else {
            rows
        };
        for row in rows {
            z[k] = row * 8 + (s - row);
            k += 1;
        }
    }
    z
}

/// The DC symbols (categories 0–11) at 4 bits and the 162 AC symbols at 8 bits: canonical
/// codes that never use the all-ones code. Returns (`BITS`, `HUFFVAL`, symbol → (code, len)).
fn table(dc: bool) -> ([u8; 16], Vec<u8>, Vec<(u16, u8)>) {
    let vals: Vec<u8> = if dc {
        (0..12).collect()
    } else {
        let mut v = vec![0x00, 0xf0];
        for run in 0..16u8 {
            for size in 1..=10u8 {
                v.push(run << 4 | size);
            }
        }
        v
    };
    let len: u8 = if dc { 4 } else { 8 };
    let mut bits = [0u8; 16];
    bits[usize::from(len) - 1] = vals.len() as u8;
    let mut codes = vec![(0u16, 0u8); 256];
    for (i, &v) in vals.iter().enumerate() {
        codes[usize::from(v)] = (i as u16, len);
    }
    (bits, vals, codes)
}

struct Bits {
    out: Vec<u8>,
    acc: u32,
    n: u8,
}

impl Bits {
    fn put(&mut self, code: u32, len: u8) {
        for i in (0..len).rev() {
            self.acc = self.acc << 1 | (code >> i) & 1;
            self.n += 1;
            if self.n == 8 {
                let b = self.acc as u8;
                self.out.push(b);
                if b == 0xff {
                    self.out.push(0);
                }
                self.acc = 0;
                self.n = 0;
            }
        }
    }

    fn finish(mut self) -> Vec<u8> {
        while self.n != 0 {
            self.put(1, 1);
        }
        self.out
    }
}

/// The category and the bits of a coefficient value.
fn magnitude(v: i32) -> (u8, u32) {
    let size = (32 - v.unsigned_abs().leading_zeros()) as u8;
    let bits = if v >= 0 { v } else { v + (1 << size) - 1 };
    (size, bits as u32)
}

struct Tables {
    dc: Vec<(u16, u8)>,
    ac: Vec<(u16, u8)>,
}

impl Tables {
    fn symbol(&self, w: &mut Bits, dc: bool, s: u8) {
        let (code, len) = if dc { &self.dc } else { &self.ac }[usize::from(s)];
        w.put(u32::from(code), len);
    }

    fn dc(&self, w: &mut Bits, diff: i32) {
        let (size, bits) = magnitude(diff);
        self.symbol(w, true, size);
        w.put(bits, size);
    }

    fn ac(&self, w: &mut Bits, block: &[i32; 64]) {
        let mut run = 0;
        for &v in &block[1..] {
            if v == 0 {
                run += 1;
                continue;
            }
            while run > 15 {
                self.symbol(w, false, 0xf0);
                run -= 16;
            }
            let (size, bits) = magnitude(v);
            self.symbol(w, false, (run << 4) | size);
            w.put(bits, size);
            run = 0;
        }
        if run > 0 {
            self.symbol(w, false, 0x00);
        }
    }
}

/// The quantised (by 1) coefficients of every 8×8 block of a plane, in zig-zag order, row by
/// row; edges replicated past the picture.
fn blocks(width: u32, height: u32, plane: &[f64]) -> Vec<[i32; 64]> {
    let (w, h) = (width as usize, height as usize);
    let z = zigzag();
    let c = |u: usize| if u == 0 { 1.0 / 2f64.sqrt() } else { 1.0 };
    let mut out = Vec::new();
    for by in 0..h.div_ceil(8) {
        for bx in 0..w.div_ceil(8) {
            let f = |x: usize, y: usize| {
                plane[(by * 8 + y).min(h - 1) * w + (bx * 8 + x).min(w - 1)] - 128.0
            };
            let mut natural = [0i32; 64];
            for v in 0..8 {
                for u in 0..8 {
                    let mut s = 0.0;
                    for y in 0..8 {
                        for x in 0..8 {
                            s += f(x, y)
                                * ((2 * x + 1) as f64 * u as f64 * PI / 16.0).cos()
                                * ((2 * y + 1) as f64 * v as f64 * PI / 16.0).cos();
                        }
                    }
                    natural[v * 8 + u] = (0.25 * c(u) * c(v) * s).round() as i32;
                }
            }
            let mut block = [0; 64];
            for (k, &n) in z.iter().enumerate() {
                block[k] = natural[n];
            }
            out.push(block);
        }
    }
    out
}

fn write_jpeg(
    width: u32,
    height: u32,
    planes: &[Vec<f64>],
    mode: JpegMode,
    meta: &Meta,
    adobe: bool,
) -> Vec<u8> {
    let n = planes.len();
    let mut out = vec![0xff, 0xd8];
    if adobe {
        segment(&mut out, 0xee, b"Adobe\x00\x64\x00\x00\x00\x00\x00");
    } else {
        segment(
            &mut out,
            0xe0,
            b"JFIF\x00\x01\x01\x00\x00\x01\x00\x01\x00\x00",
        );
    }
    if let Some(exif) = &meta.exif {
        segment(&mut out, 0xe1, &[b"Exif\0\0", &exif[..]].concat());
    }
    if let Some(icc) = &meta.icc {
        segment(
            &mut out,
            0xe2,
            &[b"ICC_PROFILE\0\x01\x01", &icc[..]].concat(),
        );
    }
    let mut dqt = vec![0u8];
    dqt.extend([1u8; 64]);
    segment(&mut out, 0xdb, &dqt);
    let mut sof = vec![8];
    sof.extend((height as u16).to_be_bytes());
    sof.extend((width as u16).to_be_bytes());
    sof.push(n as u8);
    for i in 0..n {
        sof.extend([i as u8 + 1, 0x11, 0]);
    }
    let sof_marker = if mode == JpegMode::Baseline {
        0xc0
    } else {
        0xc2
    };
    segment(&mut out, sof_marker, &sof);
    let (dc_bits, dc_vals, dc) = table(true);
    let (ac_bits, ac_vals, ac) = table(false);
    let mut dht = vec![0x00];
    dht.extend(dc_bits);
    dht.extend(&dc_vals);
    dht.push(0x10);
    dht.extend(ac_bits);
    dht.extend(&ac_vals);
    segment(&mut out, 0xc4, &dht);
    let t = Tables { dc, ac };
    let coeffs: Vec<Vec<[i32; 64]>> = planes.iter().map(|p| blocks(width, height, p)).collect();
    let scan = |out: &mut Vec<u8>, comps: &[usize], ss: u8, se: u8| {
        let mut sos = vec![comps.len() as u8];
        for &c in comps {
            sos.extend([c as u8 + 1, 0x00]);
        }
        sos.extend([ss, se, 0]);
        segment(out, 0xda, &sos);
        let mut w = Bits {
            out: Vec::new(),
            acc: 0,
            n: 0,
        };
        let mut pred = vec![0; n];
        #[allow(
            clippy::needless_range_loop,
            reason = "block `b` of each scanned component, in turn"
        )]
        for b in 0..coeffs[0].len() {
            for &c in comps {
                let block = &coeffs[c][b];
                if ss == 0 {
                    t.dc(&mut w, block[0] - pred[c]);
                    pred[c] = block[0];
                }
                if se > 0 {
                    t.ac(&mut w, block);
                }
            }
        }
        out.extend(w.finish());
    };
    let all: Vec<usize> = (0..n).collect();
    match mode {
        JpegMode::Baseline => scan(&mut out, &all, 0, 63),
        JpegMode::Progressive => {
            scan(&mut out, &all, 0, 0);
            for c in 0..n {
                scan(&mut out, &[c], 1, 63);
            }
        }
    }
    out.extend([0xff, 0xd9]);
    out
}
