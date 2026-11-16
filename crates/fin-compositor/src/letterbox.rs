//! The export's frame fit (6E plan Decision 7): the plan is rendered at the viewport's size by
//! the unchanged compositors (so every T0 hash holds) and then placed in the template's frame
//! on black bars by this module.
//!
//! - [`frame_nv12`]: **the export's frame**, the one function the encoder's input (the GPU
//!   render) and the T5 oracle (the reference render) both go through: the picture padded in
//!   RGBA ([`pad_rgba`], opaque black bars), then converted to NV12 by
//!   `export_nv12::from_rgba8` (Decision 7). Equal RGBA in, equal bytes out, so the oracle's
//!   frame is the encoder's by construction.
//! - [`pad_rgba`]: the picture centred in the frame on opaque black. The viewport's offsets
//!   and sizes are even (`fit_inside`), so chroma sites never move.
//! - [`pad_nv12`]: an already converted picture centred on BT.709 limited-range black (Y 16,
//!   U and V 128), its rows copied unchanged. Not the export's frame: in a pillarbox the
//!   three-tap left-sited chroma filter reaches across the picture's left and right edges, so
//!   two chroma columns differ from `frame_nv12`'s (for a letterbox, `x = 0`, they agree).

use fin_media::Size;
use fin_media::export::fit::Viewport;

use crate::nv12::Nv12Frame;

/// BT.709 limited-range black.
const Y_BLACK: u8 = 16;
const UV_BLACK: u8 = 128;

/// Panics unless `picture` is the viewport's size and the viewport is even and inside its frame
/// (a programming error: `fit_inside` makes every viewport).
fn check(picture: Size, vp: &Viewport) {
    assert_eq!(picture, vp.picture(), "the picture is the viewport's size");
    assert!(
        [
            vp.x,
            vp.y,
            vp.width,
            vp.height,
            vp.frame.width,
            vp.frame.height
        ]
        .iter()
        .all(|v| v % 2 == 0),
        "a viewport's offsets and sizes are even: {vp:?}"
    );
    assert!(
        vp.x + vp.width <= vp.frame.width && vp.y + vp.height <= vp.frame.height,
        "the viewport lies inside its frame: {vp:?}"
    );
}

/// `frame` (the picture, `vp.picture()`) centred in `vp.frame` on black (module docs).
pub fn pad_nv12(frame: &Nv12Frame, vp: &Viewport) -> Nv12Frame {
    check(frame.size, vp);
    if !vp.has_bars() {
        return frame.clone();
    }
    let (fw, fh) = (vp.frame.width as usize, vp.frame.height as usize);
    let (x, y, w) = (vp.x as usize, vp.y as usize, vp.width as usize);
    let mut luma = vec![Y_BLACK; fw * fh];
    for (r, row) in frame.y.chunks_exact(w).enumerate() {
        let at = (y + r) * fw + x;
        luma[at..at + w].copy_from_slice(row);
    }
    // Even sizes: `fw / 2` pairs a frame row, `w / 2` a picture row, each pair two bytes.
    let mut uv = vec![UV_BLACK; fw * (fh / 2)];
    for (r, row) in frame.uv.chunks_exact(w).enumerate() {
        let at = (y / 2 + r) * fw + x;
        uv[at..at + w].copy_from_slice(row);
    }
    Nv12Frame {
        size: vp.frame,
        y: luma,
        uv,
    }
}

/// `rgba` (`size`, the viewport's) centred in `vp.frame` on opaque black (module docs).
pub fn pad_rgba(rgba: &[u8], size: Size, vp: &Viewport) -> Vec<u8> {
    check(size, vp);
    let (fw, fh) = (vp.frame.width as usize, vp.frame.height as usize);
    let (x, y, w) = (vp.x as usize, vp.y as usize, vp.width as usize);
    assert_eq!(rgba.len(), w * vp.height as usize * 4, "an RGBA picture");
    if !vp.has_bars() {
        return rgba.to_vec();
    }
    let mut out: Vec<u8> = [0, 0, 0, 255].repeat(fw * fh);
    for (r, row) in rgba.chunks_exact(w * 4).enumerate() {
        let at = ((y + r) * fw + x) * 4;
        out[at..at + w * 4].copy_from_slice(row);
    }
    out
}

/// The export's NV12 frame of `rgba8` (`picture`, the viewport's size): padded, then
/// converted (module docs).
pub fn frame_nv12(rgba8: &[u8], picture: Size, vp: &Viewport) -> Nv12Frame {
    crate::export_nv12::from_rgba8(&pad_rgba(rgba8, picture, vp), vp.frame)
}
