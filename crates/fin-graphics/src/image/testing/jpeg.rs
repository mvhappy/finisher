//! The minimal JPEG writer behind [`super::jpeg`]: baseline and spectral-selection progressive,
//! 4:4:4, 4:2:2 or 4:2:0, restart markers optional, every quantiser 1, canonical 4-bit DC and
//! 8-bit AC Huffman codes; CMYK with an Adobe marker. Tests only.

use std::f64::consts::PI;

use super::Meta;

/// How [`jpeg`] lays out its scans.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum JpegMode {
    /// SOF0, one interleaved scan.
    Baseline,
    /// SOF2, spectral selection only: an interleaved DC scan, then one AC scan per component.
    Progressive,
}

/// The chroma subsampling of [`jpeg_with`] (luma sampling factors; chroma is 1×1).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Sampling {
    S444,
    /// Luma 2×1: chroma halved across.
    S422,
    /// Luma 2×2: chroma halved both ways.
    S420,
}

/// How [`jpeg_with`] writes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct JpegOptions {
    pub mode: JpegMode,
    pub sampling: Sampling,
    /// MCUs between restart markers (`DRI`, `RSTn`); 0 for none.
    pub restart: u16,
}

/// A JPEG of 8-bit RGB (YCbCr 4:4:4, every quantiser 1, JFIF), `meta` in `APP1`/`APP2`.
pub fn jpeg(width: u32, height: u32, rgb: &[u8], mode: JpegMode, meta: &Meta) -> Vec<u8> {
    let options = JpegOptions {
        mode,
        sampling: Sampling::S444,
        restart: 0,
    };
    jpeg_with(width, height, rgb, &options, meta)
}

/// A JPEG of 8-bit RGB as `options` lay it out (chroma subsampled by averaging, edges
/// replicated).
pub fn jpeg_with(width: u32, height: u32, rgb: &[u8], o: &JpegOptions, meta: &Meta) -> Vec<u8> {
    let (w, h) = (width as usize, height as usize);
    let full: Vec<Vec<f64>> = (0..3)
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
    let (hy, vy) = match o.sampling {
        Sampling::S444 => (1, 1),
        Sampling::S422 => (2, 1),
        Sampling::S420 => (2, 2),
    };
    let (cw, ch) = (w.div_ceil(hy), h.div_ceil(vy));
    let chroma = |plane: &[f64]| -> Vec<f64> {
        let mut out = Vec::with_capacity(cw * ch);
        for y in 0..ch {
            for x in 0..cw {
                let mut s = 0.0;
                for dy in 0..vy {
                    for dx in 0..hy {
                        s += plane[(y * vy + dy).min(h - 1) * w + (x * hy + dx).min(w - 1)];
                    }
                }
                out.push(s / (hy * vy) as f64);
            }
        }
        out
    };
    let planes = [
        Plane::new(full[0].clone(), width, height, hy as u8, vy as u8),
        Plane::new(chroma(&full[1]), cw as u32, ch as u32, 1, 1),
        Plane::new(chroma(&full[2]), cw as u32, ch as u32, 1, 1),
    ];
    write_jpeg(width, height, &planes, o, meta, false)
}

/// A baseline CMYK JPEG (Adobe `APP14`, transform 0) of 8-bit CMYK samples.
pub fn jpeg_cmyk(width: u32, height: u32, cmyk: &[u8]) -> Vec<u8> {
    let planes: Vec<Plane> = (0..4)
        .map(|c| {
            let samples = cmyk.chunks(4).map(|p| f64::from(p[c])).collect();
            Plane::new(samples, width, height, 1, 1)
        })
        .collect();
    let options = JpegOptions {
        mode: JpegMode::Baseline,
        sampling: Sampling::S444,
        restart: 0,
    };
    write_jpeg(width, height, &planes, &options, &Meta::default(), true)
}

/// One component: its samples (`width × height`, row-major) and sampling factors.
struct Plane {
    samples: Vec<f64>,
    width: u32,
    height: u32,
    h: u8,
    v: u8,
}

impl Plane {
    fn new(samples: Vec<f64>, width: u32, height: u32, h: u8, v: u8) -> Self {
        Plane {
            samples,
            width,
            height,
            h,
            v,
        }
    }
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

#[derive(Default)]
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

/// The quantised (by 1) coefficients of a `gx × gy` grid of 8×8 blocks over a plane, in
/// zig-zag order, row by row; edges replicated past the picture.
fn blocks(p: &Plane, gx: usize, gy: usize) -> Vec<[i32; 64]> {
    let (w, h) = (p.width as usize, p.height as usize);
    let z = zigzag();
    let c = |u: usize| if u == 0 { 1.0 / 2f64.sqrt() } else { 1.0 };
    let mut out = Vec::new();
    for by in 0..gy {
        for bx in 0..gx {
            let f = |x: usize, y: usize| {
                p.samples[(by * 8 + y).min(h - 1) * w + (bx * 8 + x).min(w - 1)] - 128.0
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
    planes: &[Plane],
    o: &JpegOptions,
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
    for (i, p) in planes.iter().enumerate() {
        sof.extend([i as u8 + 1, p.h << 4 | p.v, 0]);
    }
    let sof_marker = if o.mode == JpegMode::Baseline {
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
    if o.restart > 0 {
        segment(&mut out, 0xdd, &o.restart.to_be_bytes());
    }
    let t = Tables { dc, ac };
    // Each component's blocks over the whole MCU grid (padded past the picture).
    let h_max = planes.iter().map(|p| usize::from(p.h)).max().unwrap_or(1);
    let v_max = planes.iter().map(|p| usize::from(p.v)).max().unwrap_or(1);
    let mx = (width as usize).div_ceil(8 * h_max);
    let my = (height as usize).div_ceil(8 * v_max);
    let grid: Vec<usize> = planes.iter().map(|p| mx * usize::from(p.h)).collect();
    let coeffs: Vec<Vec<[i32; 64]>> = planes
        .iter()
        .zip(&grid)
        .map(|(p, &gx)| blocks(p, gx, my * usize::from(p.v)))
        .collect();
    let scan = |out: &mut Vec<u8>, comps: &[usize], ss: u8, se: u8| {
        let mut sos = vec![comps.len() as u8];
        for &c in comps {
            sos.extend([c as u8 + 1, 0x00]);
        }
        sos.extend([ss, se, 0]);
        segment(out, 0xda, &sos);
        // The scan's MCUs, each a list of (component, block): one block of the component's own
        // grid when the scan has one component, else every component's blocks of an MCU.
        let mut mcus: Vec<Vec<(usize, usize)>> = Vec::new();
        if let [c] = comps {
            let p = &planes[*c];
            for by in 0..(p.height as usize).div_ceil(8) {
                for bx in 0..(p.width as usize).div_ceil(8) {
                    mcus.push(vec![(*c, by * grid[*c] + bx)]);
                }
            }
        } else {
            for y in 0..my {
                for x in 0..mx {
                    let mut mcu = Vec::new();
                    for &c in comps {
                        let (h, v) = (usize::from(planes[c].h), usize::from(planes[c].v));
                        for dy in 0..v {
                            for dx in 0..h {
                                mcu.push((c, (y * v + dy) * grid[c] + x * h + dx));
                            }
                        }
                    }
                    mcus.push(mcu);
                }
            }
        }
        let mut w = Bits::default();
        let mut pred = vec![0; n];
        let every = usize::from(o.restart);
        for (k, mcu) in mcus.iter().enumerate() {
            if every > 0 && k > 0 && k % every == 0 {
                out.extend(std::mem::take(&mut w).finish());
                out.extend([0xff, 0xd0 + ((k / every - 1) % 8) as u8]);
                pred.fill(0);
            }
            for &(c, b) in mcu {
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
    match o.mode {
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
