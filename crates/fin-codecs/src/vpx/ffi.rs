//! The libvpx shim's calls (`fin-vpx-sys`), each wrapped once. This module is the only place
//! with `unsafe` in `vpx/`.

use std::ffi::CStr;
use std::ptr::NonNull;

use fin_vpx_sys as sys;

/// A libvpx error: its `vpx_codec_err_t` and the decoder's detail, when it gave one.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct VpxError {
    pub code: i32,
    pub detail: Option<String>,
}

impl VpxError {
    /// libvpx's name for the code.
    pub fn name(&self) -> &'static str {
        match self.code {
            sys::ERROR => "error",
            sys::MEM_ERROR => "memError",
            sys::ABI_MISMATCH => "abiMismatch",
            sys::INCAPABLE => "incapable",
            sys::UNSUP_BITSTREAM => "unsupportedBitstream",
            sys::UNSUP_FEATURE => "unsupportedFeature",
            sys::CORRUPT_FRAME => "corruptFrame",
            sys::INVALID_PARAM => "invalidParam",
            _ => "unknown",
        }
    }
}

/// The linked libvpx's version string (`v1.17.0`).
pub(crate) fn version() -> String {
    // SAFETY: libvpx returns a static NUL-terminated string.
    unsafe { CStr::from_ptr(sys::fin_vpx_version()) }
        .to_string_lossy()
        .into_owned()
}

/// What a frame header says (`vpx_codec_peek_stream_info`): the size of a key or intra-only
/// frame, 0 × 0 for an inter frame.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Peek {
    pub width: u32,
    pub height: u32,
    pub keyframe: bool,
}

pub(crate) fn peek(data: &[u8]) -> Option<Peek> {
    let mut p = sys::FinVpxPeek::default();
    // SAFETY: `data` is a live slice of its length; `p` is valid to write.
    let r = unsafe { sys::fin_vpx_peek(data.as_ptr(), data.len(), &mut p) };
    (r == sys::OK).then_some(Peek {
        width: p.width,
        height: p.height,
        keyframe: p.is_keyframe != 0,
    })
}

/// A decoded picture's planes copied out tight (row `y` at `y × width × bytes`), with what the
/// image says about itself.
pub(crate) struct Picture {
    pub width: u32,
    pub height: u32,
    pub bit_depth: u32,
    /// Bytes a sample (1, or 2 for high bit depth, little-endian).
    pub bytes: usize,
    /// Chroma subsampling shifts.
    pub shift: (u32, u32),
    pub colour_space: i32,
    pub full_range: bool,
    /// Luma, then the two chroma planes, each `(data, width, height)` in samples.
    pub planes: [(Vec<u8>, u32, u32); 3],
}

/// A VP9 decoder; closed on drop.
pub(crate) struct Decoder {
    d: NonNull<sys::FinVpx>,
}

// SAFETY: a libvpx decoder may move between threads; it is used from one thread at a time
// (`&mut self` on every call). Its worker threads synchronise among themselves.
unsafe impl Send for Decoder {}

impl Decoder {
    /// A decoder with `threads` threads (at least 1; row multithreading above 1).
    pub fn open(threads: u32) -> Result<Decoder, VpxError> {
        let mut d = std::ptr::null_mut();
        // SAFETY: `d` is valid to write; the shim fills it on success.
        let r = unsafe { sys::fin_vpx_open(threads.max(1), &mut d) };
        match (r, NonNull::new(d)) {
            (sys::OK, Some(d)) => Ok(Decoder { d }),
            (code, _) => Err(VpxError {
                code: if code == sys::OK { sys::ERROR } else { code },
                detail: None,
            }),
        }
    }

    /// Decodes one packet (a frame or a superframe). `data` must not be empty: libvpx takes an
    /// empty packet as the end of the stream.
    pub fn decode(&mut self, data: &[u8]) -> Result<(), VpxError> {
        debug_assert!(!data.is_empty());
        // SAFETY: the decoder is open; `data` is a live slice of its length.
        let r = unsafe { sys::fin_vpx_decode(self.d.as_ptr(), data.as_ptr(), data.len()) };
        if r == sys::OK {
            return Ok(());
        }
        // SAFETY: the decoder is open; the detail is NUL-terminated or null, and copied before
        // the next call.
        let detail = unsafe {
            let p = sys::fin_vpx_error_detail(self.d.as_ptr());
            (!p.is_null()).then(|| CStr::from_ptr(p).to_string_lossy().into_owned())
        };
        Err(VpxError { code: r, detail })
    }

    /// The next picture of the last [`Decoder::decode`], copied out.
    pub fn next(&mut self) -> Option<Picture> {
        let mut img = sys::FinVpxImage::default();
        // SAFETY: the decoder is open and `img` is valid to write.
        if unsafe { sys::fin_vpx_next(self.d.as_ptr(), &mut img) } != 1 {
            return None;
        }
        Some(copy(&img))
    }
}

impl Drop for Decoder {
    fn drop(&mut self) {
        // SAFETY: the decoder came from fin_vpx_open and is closed once.
        unsafe { sys::fin_vpx_close(self.d.as_ptr()) };
    }
}

fn copy(img: &sys::FinVpxImage) -> Picture {
    let bytes = if img.bytes == 2 { 2 } else { 1 };
    let shift = (
        img.x_chroma_shift.clamp(0, 1) as u32,
        img.y_chroma_shift.clamp(0, 1) as u32,
    );
    let (w, h) = (img.width, img.height);
    let (cw, ch) = ((w + shift.0) >> shift.0, (h + shift.1) >> shift.1);
    let plane = |k: usize, pw: u32, ph: u32| {
        let row = pw as usize * bytes;
        let stride = img.stride[k] as isize;
        let mut data = vec![0u8; row * ph as usize];
        if !img.planes[k].is_null() && row > 0 {
            for y in 0..ph as usize {
                // SAFETY: libvpx's plane `k` has `ph` rows of `stride` bytes with at least `row`
                // bytes in use each; the image is the decoder's until its next call, and this
                // copy happens before it.
                let line = unsafe {
                    std::slice::from_raw_parts(img.planes[k].offset(y as isize * stride), row)
                };
                data[y * row..(y + 1) * row].copy_from_slice(line);
            }
        }
        (data, pw, ph)
    };
    Picture {
        width: w,
        height: h,
        bit_depth: img.bit_depth.max(0) as u32,
        bytes,
        shift,
        colour_space: img.colour_space,
        full_range: img.full_range == 1,
        planes: [plane(0, w, h), plane(1, cw, ch), plane(2, cw, ch)],
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_pinned_libvpx_is_linked() {
        assert_eq!(version(), "v1.17.0");
    }

    #[test]
    fn garbage_is_an_error_with_libvpx_name() {
        let mut d = Decoder::open(1).unwrap();
        let e = d.decode(&[0x00, 0x01, 0x02]).unwrap_err();
        assert_ne!(e.code, sys::OK);
        assert_ne!(e.name(), "unknown");
        assert!(d.next().is_none());
        assert_eq!(peek(&[0x00]), None);
    }
}
