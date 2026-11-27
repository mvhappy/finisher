//! The CPU scale for software adapters (issue #113): `Compositor::scale_nv12`'s result for the
//! one shape proxies take most, computed without the rasteriser. On a CPU adapter (lavapipe,
//! WARP) the GPU path costs tens of milliseconds a 1080p frame; this path does the same maths
//! in a few. Every other shape stays on the GPU path.
//!
//! **The shape** ([`qualifies`]): 8-bit 4:2:0 (`I420` or `Nv12`, which ingest reads alike), an
//! output of exactly half the source in both axes (so `⌊L⌋ = 1` and the bilinear pass lands on
//! level 1's texel centres: the output is the 2×2 box of the ingested picture), a source the
//! ingest converts with nothing but its matrix (`Conversion::None`: SDR, Rec.709 or BT.601
//! primaries, so no gamut matrix, soft clip or tone mapping), a Y′CbCr matrix (not identity),
//! either range and any chroma siting. The rotation, pixel aspect and display size are not
//! read: `scale_nv12` (the GPU path and the reference alike) works in the coded orientation,
//! and `readable` has already refused an empty display size.
//!
//! **Why it is exact.** With `Conversion::None` every step up to NV12 is affine: the chroma
//! upsampling (bilinear at the siting), the range expansion, the matrix and the box. So the
//! 2×2 box of the ingested R′G′B′ is the matrix of the boxed codes: the mean of the four luma
//! codes, and each chroma plane through the box of its upsampling, a separable dyadic filter
//! (per axis ⅛, ¾, ⅛ over chroma samples `k − 1, k, k + 1` for a centred siting, ¾, ¼ over
//! `k, k + 1` for a co-sited one, clamped to the edge, as ingest reads them). Those filtered
//! codes are exact in `f32`; the expansion and matrix follow `fin_media::colour::convert`'s
//! formulas. The R′G′B′ is then clamped and made into NV12 exactly as [`nv12::from_rgb`] does
//! (the luma code per pixel, the chroma filter over clamped R′G′B′). Boxing the Y′CbCr planes
//! on their own is not the same: the clamp happens in R′G′B′, so out-of-gamut pixels differ.
//! The output agrees with `reference::scale::scale_nv12` within one code (rounding of the
//! `f32` steps, which run in another order), well inside T1.
//!
//! Rows are split across scoped threads by output chroma row, as `export_nv12` does: chroma
//! row `j` and output rows `2j`, `2j + 1` belong to one band and depend only on source rows
//! under them, so the bytes are the same on any number of threads.

use std::num::NonZeroUsize;
use std::sync::OnceLock;

use fin_media::colour::convert::luma_coefficients;
use fin_media::colour::tonemap::Conversion;
use fin_media::{ChromaSiting, PixelFormat, Range, Size};

use crate::nv12::{self, Nv12Frame};
use crate::source::{SourceFrame, readable};

/// The threads [`half_nv12`] takes at most: in a proxy job the scale runs beside the encoder
/// session's own thread and SVT-AV1's, and 4 already give ~1.3 ms a frame at 1080p → 540.
pub const MAX_THREADS: usize = 4;

/// Below this many output chroma rows a band is not split further.
const ROWS_PER_THREAD: usize = 16;

/// Whether `src` scaled to `out` is the shape this path computes (module docs): otherwise
/// `scale_nv12` takes the GPU path.
pub fn qualifies(src: &SourceFrame, out: Size) -> bool {
    readable(src).is_ok() && out.width >= 2 && out.height >= 2 && shape(src, out)
}

/// [`qualifies`] past what `Compositor::check_scale` has already checked (`readable`, the
/// 2 × 2 floor): the format, the exact halving and the colour.
pub(crate) fn shape(src: &SourceFrame, out: Size) -> bool {
    let tags = &src.colour;
    matches!(src.format, PixelFormat::I420 | PixelFormat::Nv12)
        && src.size.width / 2 == out.width
        && src.size.height / 2 == out.height
        && src.size.width.is_multiple_of(2)
        && src.size.height.is_multiple_of(2)
        && luma_coefficients(tags.matrix).is_some()
        && matches!(
            Conversion::for_source(tags, src.hdr.as_ref()),
            Conversion::None
        )
}

/// `src` halved to `out` as NV12 on up to [`MAX_THREADS`] threads, or `None` when the shape
/// does not [qualify](qualifies).
pub fn half_nv12(src: &SourceFrame, out: Size) -> Option<Nv12Frame> {
    half_nv12_threads(src, out, threads())
}

/// The machine's threads up to [`MAX_THREADS`], looked up once (on Linux the lookup reads
/// cgroup files).
pub(crate) fn threads() -> usize {
    static THREADS: OnceLock<usize> = OnceLock::new();
    *THREADS.get_or_init(|| {
        std::thread::available_parallelism()
            .map_or(1, NonZeroUsize::get)
            .min(MAX_THREADS)
    })
}

/// [`half_nv12`] on at most `threads` threads (at least one); the bytes never depend on it.
pub fn half_nv12_threads(src: &SourceFrame, out: Size, threads: usize) -> Option<Nv12Frame> {
    qualifies(src, out).then(|| halve(src, out, threads))
}

/// `src` halved to `out` on at most `threads` threads; `src` and `out` [qualify](qualifies).
pub(crate) fn halve(src: &SourceFrame, out: Size, threads: usize) -> Nv12Frame {
    let (w, h) = (out.width as usize, out.height as usize);
    let (cw, ch) = (w.div_ceil(2), h.div_ceil(2));
    let mut y = vec![0u8; w * h];
    let mut uv = vec![0u8; 2 * cw * ch];
    let threads = threads.clamp(1, ch.div_ceil(ROWS_PER_THREAD).max(1));
    let rows = ch.div_ceil(threads);
    let half = Halver::new(src, w, h);
    let mut work = y
        .chunks_mut(2 * rows * w)
        .zip(uv.chunks_mut(2 * rows * cw))
        .enumerate();
    if threads == 1 {
        for (i, (y, uv)) in work {
            half.band(i * rows, y, uv);
        }
    } else {
        std::thread::scope(|s| {
            // The first band runs here; the rest on their own threads.
            let first = work.next();
            for (i, (y, uv)) in work {
                s.spawn(move || half.band(i * rows, y, uv));
            }
            if let Some((i, (y, uv))) = first {
                half.band(i * rows, y, uv);
            }
        });
    }
    Nv12Frame { size: out, y, uv }
}

/// One chroma plane of the source: sample `(k, j)` is byte `j · stride + k · step + offset`.
#[derive(Clone, Copy)]
struct Plane<'a> {
    data: &'a [u8],
    stride: usize,
    step: usize,
    offset: usize,
}

/// The box of the chroma upsampling along one axis: the weights of samples `k − 1, k, k + 1`.
fn taps(centred: bool) -> [f32; 3] {
    if centred {
        [0.125, 0.75, 0.125]
    } else {
        [0.0, 0.75, 0.25]
    }
}

/// `fin_media::colour::convert::expand` and `to_rgb` at 8 bits, inlined: the offsets and
/// divisors of the range, the matrix's weights.
#[derive(Clone, Copy)]
struct Decode {
    y_off: f32,
    y_div: f32,
    c_div: f32,
    kr: f32,
    kb: f32,
}

impl Decode {
    fn rgb(&self, y: f32, cb: f32, cr: f32) -> [f32; 3] {
        let l = (y - self.y_off) / self.y_div;
        let pb = (cb - 128.0) / self.c_div;
        let pr = (cr - 128.0) / self.c_div;
        let r = l + 2.0 * (1.0 - self.kr) * pr;
        let b = l + 2.0 * (1.0 - self.kb) * pb;
        let g = (l - self.kr * r - self.kb * b) / (1.0 - self.kr - self.kb);
        [r, g, b]
    }
}

/// What every band reads: the source planes, the filters and the output size.
#[derive(Clone, Copy)]
struct Halver<'a> {
    luma: &'a [u8],
    luma_stride: usize,
    cb: Plane<'a>,
    cr: Plane<'a>,
    /// Horizontal and vertical chroma taps ([`taps`]).
    th: [f32; 3],
    tv: [f32; 3],
    decode: Decode,
    /// The output size; the source chroma planes are `w × h` too.
    w: usize,
    h: usize,
}

impl<'a> Halver<'a> {
    fn new(src: &SourceFrame<'a>, w: usize, h: usize) -> Halver<'a> {
        let plane = |k: usize, step, offset| Plane {
            data: src.planes[k],
            stride: src.strides[k],
            step,
            offset,
        };
        let (cb, cr) = match src.format {
            PixelFormat::Nv12 => (plane(1, 2, 0), plane(1, 2, 1)),
            _ => (plane(1, 1, 0), plane(2, 1, 0)),
        };
        // Chroma sample k sits at luma coordinate 2k + offset (as ingest reads it): an offset
        // of ½ is centred between two luma samples.
        let (cx, cy) = match src.colour.siting {
            ChromaSiting::Center => (true, true),
            ChromaSiting::TopLeft => (false, false),
            ChromaSiting::Left | ChromaSiting::Unknown => (false, true),
        };
        let (y_off, y_div, c_div) = match src.colour.range {
            Range::Limited => (16.0, 219.0, 224.0),
            Range::Full => (0.0, 255.0, 255.0),
        };
        let (kr, kb) = luma_coefficients(src.colour.matrix).expect("qualifies checked it");
        Halver {
            luma: src.planes[0],
            luma_stride: src.strides[0],
            cb,
            cr,
            th: taps(cx),
            tv: taps(cy),
            decode: Decode {
                y_off,
                y_div,
                c_div,
                kr,
                kb,
            },
            w,
            h,
        }
    }

    /// Output chroma rows from `j0` (as many as `uv` holds) and the output rows under them.
    fn band(self, j0: usize, y: &mut [u8], uv: &mut [u8]) {
        let (w, h) = (self.w, self.h);
        let cw = w.div_ceil(2);
        let mut rows = [Row::new(w), Row::new(w)];
        let mut filtered = [vec![0f32; w + 2], vec![0f32; w + 2]];
        for (r, line) in uv.chunks_mut(2 * cw).enumerate() {
            let j = j0 + r;
            let (y0, y1) = (2 * j, (2 * j + 1).min(h - 1));
            for (k, oy) in [y0, y1].into_iter().enumerate() {
                if k == 1 && oy == y0 {
                    // The odd last row is averaged with itself.
                    let (a, b) = rows.split_at_mut(1);
                    b[0].clone_from(&a[0]);
                    continue;
                }
                self.row(oy, &mut filtered, &mut rows[k]);
                let at = (oy - 2 * j0) * w;
                rows[k].luma_codes(&mut y[at..at + w]);
            }
            chroma_codes(&rows[0], &rows[1], &mut line[..2 * cw]);
        }
    }

    /// Output row `oy`'s R′G′B′, clamped to 0…1, into `out`; `filtered` is scratch for the
    /// vertically filtered Cb and Cr rows (padded as [`Row`] is).
    fn row(&self, oy: usize, filtered: &mut [Vec<f32>; 2], out: &mut Row) {
        let (w, h) = (self.w, self.h);
        // Source chroma rows oy − 1, oy, oy + 1, clamped (the source chroma plane is h rows).
        let rows = [oy.saturating_sub(1), oy, (oy + 1).min(h - 1)];
        for (plane, buf) in [self.cb, self.cr].iter().zip(filtered.iter_mut()) {
            match plane.step {
                1 => vertical::<1>(plane, rows, self.tv, &mut buf[1..=w]),
                _ => vertical::<2>(plane, rows, self.tv, &mut buf[1..=w]),
            }
            buf[0] = buf[1];
            buf[w + 1] = buf[w];
        }
        let [fcb, fcr] = filtered;
        let (fcb, fcr) = (&fcb[..w + 2], &fcr[..w + 2]);
        let th = self.th;
        let s = self.luma_stride;
        let l0 = &self.luma[2 * oy * s..][..2 * w];
        let l1 = &self.luma[(2 * oy + 1) * s..][..2 * w];
        let [r, g, b] = &mut out.c;
        let (r, g, b) = (&mut r[1..=w], &mut g[1..=w], &mut b[1..=w]);
        for x in 0..w {
            let cb = th[0] * fcb[x] + th[1] * fcb[x + 1] + th[2] * fcb[x + 2];
            let cr = th[0] * fcr[x] + th[1] * fcr[x + 1] + th[2] * fcr[x + 2];
            let sum = u16::from(l0[2 * x])
                + u16::from(l0[2 * x + 1])
                + u16::from(l1[2 * x])
                + u16::from(l1[2 * x + 1]);
            let [pr, pg, pb] = self.decode.rgb(f32::from(sum) * 0.25, cb, cr);
            r[x] = pr.clamp(0.0, 1.0);
            g[x] = pg.clamp(0.0, 1.0);
            b[x] = pb.clamp(0.0, 1.0);
        }
        out.pad();
    }
}

/// The vertical chroma filter of one row: `out[x]` from column `x` of source chroma rows
/// `rows` with weights `tv` (`STEP` bytes a sample: 1 planar, 2 interleaved).
fn vertical<const STEP: usize>(plane: &Plane, rows: [usize; 3], tv: [f32; 3], out: &mut [f32]) {
    let n = out.len() * STEP;
    let [a, b, c] = rows.map(|r| &plane.data[r * plane.stride + plane.offset..][..n - STEP + 1]);
    for (x, v) in out.iter_mut().enumerate() {
        let i = x * STEP;
        *v = tv[0] * f32::from(a[i]) + tv[1] * f32::from(b[i]) + tv[2] * f32::from(c[i]);
    }
}

/// One output row's clamped R′G′B′, a slice a channel, with one pad sample at each end holding
/// the edge's value: sample `x` is at `x + 1` (the edge clamp of `nv12`'s chroma filter).
#[derive(Clone)]
struct Row {
    c: [Vec<f32>; 3],
}

impl Row {
    fn new(w: usize) -> Row {
        Row {
            c: [vec![0.0; w + 2], vec![0.0; w + 2], vec![0.0; w + 2]],
        }
    }

    fn pad(&mut self) {
        for c in &mut self.c {
            let n = c.len();
            c[0] = c[1];
            c[n - 1] = c[n - 2];
        }
    }

    /// `nv12::y_code` of each pixel (its R′G′B′ already clamped).
    fn luma_codes(&self, y: &mut [u8]) {
        let w = y.len();
        let [r, g, b] = &self.c;
        let (r, g, b) = (&r[1..=w], &g[1..=w], &b[1..=w]);
        for x in 0..w {
            let l = nv12::KR * r[x] + nv12::KG * g[x] + nv12::KB * b[x];
            y[x] = code(16.0 + 219.0 * l);
        }
    }
}

/// One NV12 chroma row from output rows `a` and `b` (the same row for an odd last one):
/// `nv12::chroma_rgb` then `nv12::uv_codes`, in their order of operations.
fn chroma_codes(a: &Row, b: &Row, uv: &mut [u8]) {
    let row = |c: &[f32], k: usize| 0.25 * c[2 * k] + 0.5 * c[2 * k + 1] + 0.25 * c[2 * k + 2];
    let ([ar, ag, ab], [br, bg, bb]) = (&a.c, &b.c);
    for (k, pair) in uv.as_chunks_mut::<2>().0.iter_mut().enumerate() {
        let r = (row(ar, k) + row(br, k)) * 0.5;
        let g = (row(ag, k) + row(bg, k)) * 0.5;
        let b = (row(ab, k) + row(bb, k)) * 0.5;
        let y = nv12::KR * r + nv12::KG * g + nv12::KB * b;
        let pb = (b - y) / (2.0 * (1.0 - nv12::KB));
        let pr = (r - y) / (2.0 * (1.0 - nv12::KR));
        pair[0] = code(128.0 + 224.0 * pb);
        pair[1] = code(128.0 + 224.0 * pr);
    }
}

/// `nv12`'s code: clamped to 0…255 and rounded half to even. Adding and taking away 2²³ rounds
/// to the nearest integer, ties to even (IEEE 754's default rounding; every `f32` there is a
/// whole number), with no call to `rintf` on targets without a rounding instruction, so the
/// loops vectorise.
fn code(v: f32) -> u8 {
    const BIG: f32 = 8_388_608.0;
    ((v.clamp(0.0, 255.0) + BIG) - BIG) as u8
}

#[cfg(test)]
mod tests {
    use super::*;

    /// [`code`] is `nv12`'s rounding: every quarter step, the halves and their neighbours.
    #[test]
    fn code_rounds_half_to_even() {
        let want = |v: f32| v.clamp(0.0, 255.0).round_ties_even() as u8;
        for i in -40..=1100 {
            let v = i as f32 * 0.25;
            for v in [v, v.next_down(), v.next_up()] {
                assert_eq!(code(v), want(v), "{v}");
            }
        }
        assert_eq!(
            (code(0.5), code(1.5), code(2.5), code(254.5)),
            (0, 2, 2, 254)
        );
    }
}
