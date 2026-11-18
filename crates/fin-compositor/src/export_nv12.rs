//! An export frame's NV12 on the CPU (6E plan Decision 7): `Compositor::render`'s and
//! `reference::render`'s `rgba8` converted with [`nv12`]'s own BT.709
//! limited-range maths (each code over 255 is the R′G′B′ [`nv12::from_rgb`] takes), so the
//! encoder's input and the T5 oracle's are converted identically, byte for byte.
//!
//! The rows are split across scoped threads by chroma row: chroma row `j` and luma rows `2j`
//! and `2j + 1` belong to one thread, and every code depends only on the pixels it covers, so
//! the output is the same on any number of threads. A GPU NV12 pass with double-buffered
//! readback (spec §5.2) is a later performance step (Decision 7).

use std::num::NonZeroUsize;

use fin_media::Size;

use crate::nv12::{self, Nv12Frame};

/// Below this many chroma rows a frame is converted on the calling thread alone.
const ROWS_PER_THREAD: usize = 32;

/// `rgba` (`size`, 8-bit RGBA, alpha ignored) as NV12, on up to the machine's threads.
pub fn from_rgba8(rgba: &[u8], size: Size) -> Nv12Frame {
    let threads = std::thread::available_parallelism().map_or(1, NonZeroUsize::get);
    from_rgba8_threads(rgba, size, threads)
}

/// [`from_rgba8`] on at most `threads` threads (at least one); the bytes never depend on it.
pub fn from_rgba8_threads(rgba: &[u8], size: Size, threads: usize) -> Nv12Frame {
    let (w, h) = (size.width as usize, size.height as usize);
    assert_eq!(rgba.len(), w * h * 4, "an RGBA picture of {w}x{h}");
    let (cw, ch) = (w.div_ceil(2), h.div_ceil(2));
    let mut y = vec![0u8; w * h];
    let mut uv = vec![0u8; 2 * cw * ch];
    if w == 0 || h == 0 {
        return Nv12Frame { size, y, uv };
    }
    let threads = threads.clamp(1, ch.div_ceil(ROWS_PER_THREAD).max(1));
    // Chroma rows per thread; each owns the luma rows under them.
    let rows = ch.div_ceil(threads);
    let px = Pixels { rgba, w };
    let mut work = y
        .chunks_mut(2 * rows * w)
        .zip(uv.chunks_mut(2 * rows * cw))
        .enumerate();
    if threads == 1 {
        for (i, (y, uv)) in work {
            px.convert(i * rows, h, y, uv);
        }
    } else {
        std::thread::scope(|s| {
            // The first band runs here; the rest on their own threads.
            let first = work.next();
            for (i, (y, uv)) in work {
                s.spawn(move || px.convert(i * rows, h, y, uv));
            }
            if let Some((i, (y, uv))) = first {
                px.convert(i * rows, h, y, uv);
            }
        });
    }
    Nv12Frame { size, y, uv }
}

#[derive(Clone, Copy)]
struct Pixels<'a> {
    rgba: &'a [u8],
    w: usize,
}

impl Pixels<'_> {
    /// The R′G′B′ of pixel `(x, y)`: each code over 255.
    fn get(&self, x: usize, y: usize) -> [f32; 3] {
        let p = &self.rgba[(y * self.w + x) * 4..][..3];
        [0, 1, 2].map(|i| f32::from(p[i]) / 255.0)
    }

    /// Chroma rows from `j0` (as many as `uv` holds) and the luma rows under them (`y`).
    fn convert(self, j0: usize, h: usize, y: &mut [u8], uv: &mut [u8]) {
        let w = self.w;
        let cw = w.div_ceil(2);
        let y0 = 2 * j0;
        for (r, line) in y.chunks_mut(w).enumerate() {
            for (x, code) in line.iter_mut().enumerate() {
                *code = nv12::y_code(self.get(x, y0 + r));
            }
        }
        for (r, line) in uv.chunks_mut(2 * cw).enumerate() {
            for k in 0..cw {
                let rgb = nv12::chroma_rgb(|x, y| self.get(x, y), w, h, k, j0 + r);
                let (u, v) = nv12::uv_codes(rgb);
                line[2 * k] = u;
                line[2 * k + 1] = v;
            }
        }
    }
}
