//! The libvpx shim's calls (`fin-vpx-sys`), each wrapped once. This module is the only place
//! with `unsafe` in `vpx/`.

use std::ffi::CStr;
use std::ptr::NonNull;

use fin_vpx_sys as sys;

/// A libvpx error: its `vpx_codec_err_t`, the decoder's detail when it gave one, and the frame
/// buffer size the shim refused for being over `max_pixels` when that is why.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct VpxError {
    pub code: i32,
    pub detail: Option<String>,
    pub refused: Option<u64>,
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
    /// Packets given to libvpx, for tests that check one never reaches it.
    #[cfg(feature = "testing")]
    calls: u64,
}

// SAFETY: a libvpx decoder may move between threads; it is used from one thread at a time
// (`&mut self` on every call). Its worker threads synchronise among themselves.
unsafe impl Send for Decoder {}

impl Decoder {
    /// A decoder with `threads` threads (at least 1; row multithreading above 1) whose frame
    /// buffers are held to what a picture of `max_pixels` pixels needs (0: libvpx's own limit).
    pub fn open(threads: u32, max_pixels: u32) -> Result<Decoder, VpxError> {
        let mut d = std::ptr::null_mut();
        // SAFETY: `d` is valid to write; the shim fills it on success.
        let r = unsafe { sys::fin_vpx_open(threads.max(1), max_pixels, &mut d) };
        match (r, NonNull::new(d)) {
            (sys::OK, Some(d)) => Ok(Decoder {
                d,
                #[cfg(feature = "testing")]
                calls: 0,
            }),
            (code, _) => Err(VpxError {
                code: if code == sys::OK { sys::ERROR } else { code },
                detail: None,
                refused: None,
            }),
        }
    }

    /// Starts the decoder again with its configuration: every reference is gone, as in a new
    /// decoder (the frame-buffer pool's memory is kept).
    pub fn reset(&mut self) -> Result<(), VpxError> {
        // SAFETY: the decoder is open; a failed reset leaves it closed inside the shim, which
        // then refuses every decode until it is dropped.
        let r = unsafe { sys::fin_vpx_reset(self.d.as_ptr()) };
        if r == sys::OK {
            return Ok(());
        }
        Err(VpxError {
            code: r,
            detail: None,
            refused: None,
        })
    }

    /// Decodes one packet (a frame or a superframe). `data` must not be empty: libvpx takes an
    /// empty packet as the end of the stream. `high` holds, for each frame of the packet that
    /// decodes (none for a shown existing frame), in order, whether it decodes at high bit depth:
    /// its frame buffer is held to that depth's limit, and a frame past the list gets none.
    pub fn decode(&mut self, data: &[u8], high: &[bool]) -> Result<(), VpxError> {
        debug_assert!(!data.is_empty());
        #[cfg(feature = "testing")]
        {
            self.calls += 1;
        }
        let high: Vec<u8> = high.iter().map(|&h| u8::from(h)).collect();
        // SAFETY: the decoder is open; `data` and `high` are live slices of their lengths, which
        // the shim reads only during this call.
        let r = unsafe {
            sys::fin_vpx_decode(
                self.d.as_ptr(),
                data.as_ptr(),
                data.len(),
                high.as_ptr(),
                high.len(),
            )
        };
        if r == sys::OK {
            return Ok(());
        }
        // SAFETY: the decoder is open; the detail is NUL-terminated or null, and copied before
        // the next call.
        let detail = unsafe {
            let p = sys::fin_vpx_error_detail(self.d.as_ptr());
            (!p.is_null()).then(|| CStr::from_ptr(p).to_string_lossy().into_owned())
        };
        // SAFETY: the decoder is open.
        let refused = unsafe { sys::fin_vpx_refused(self.d.as_ptr()) };
        Err(VpxError {
            code: r,
            detail,
            refused: (refused > 0).then_some(refused as u64),
        })
    }

    /// Packets given to libvpx so far.
    #[cfg(feature = "testing")]
    pub fn calls(&self) -> u64 {
        self.calls
    }

    /// The largest frame buffer (bytes) a frame at 8 bits (`high` false) or above may take.
    #[cfg(all(test, feature = "testing"))]
    pub fn max_buffer(&self, high: bool) -> u64 {
        // SAFETY: the decoder is open.
        unsafe { sys::fin_vpx_max_buffer(self.d.as_ptr(), i32::from(high)) as u64 }
    }

    /// The next picture of the last [`Decoder::decode`], still libvpx's (until the decoder's
    /// next call, which the borrow holds off).
    pub fn next(&mut self) -> Option<Image<'_>> {
        let mut img = sys::FinVpxImage::default();
        // SAFETY: the decoder is open and `img` is valid to write.
        if unsafe { sys::fin_vpx_next(self.d.as_ptr(), &mut img) } != 1 {
            return None;
        }
        Some(Image {
            img,
            _decoder: std::marker::PhantomData,
        })
    }
}

impl Drop for Decoder {
    fn drop(&mut self) {
        // SAFETY: the decoder came from fin_vpx_open and is closed once.
        unsafe { sys::fin_vpx_close(self.d.as_ptr()) };
    }
}

/// A decoded picture in libvpx's memory: its size, before its planes are copied out.
pub(crate) struct Image<'a> {
    img: sys::FinVpxImage,
    _decoder: std::marker::PhantomData<&'a mut Decoder>,
}

impl Image<'_> {
    /// Width and height in pixels.
    pub fn size(&self) -> (u32, u32) {
        (self.img.width, self.img.height)
    }

    /// The planes copied out.
    pub fn copy(self) -> Picture {
        copy(&self.img)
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

    /// A committed vector's first packet (its keyframe).
    #[cfg(feature = "testing")]
    fn first_packet(name: &str) -> Vec<u8> {
        let path = format!("{}/tests/data/vp9/{name}", env!("CARGO_MANIFEST_DIR"));
        let bytes = std::io::Cursor::new(std::fs::read(path).unwrap());
        let mut d = fin_container::Demuxer::open(bytes, &fin_container::Limits::default()).unwrap();
        let track = d.video().unwrap().track;
        let mut buf = Vec::new();
        d.read_sample(track, 0, &mut buf).unwrap();
        buf
    }

    #[test]
    fn garbage_is_an_error_with_libvpx_name() {
        let mut d = Decoder::open(1, 0).unwrap();
        let e = d.decode(&[0x00, 0x01, 0x02], &[]).unwrap_err();
        assert_ne!(e.code, sys::OK);
        assert_ne!(e.name(), "unknown");
        assert_eq!(e.refused, None);
        assert!(d.next().is_none());
    }

    /// The frame-buffer limit by itself, with no header check before libvpx: libvpx's own
    /// allocation for an intra-only frame, and for the second frame of a superframe (which its
    /// peek never reads), is refused when the picture is over `max_pixels`.
    #[cfg(feature = "testing")]
    #[test]
    fn the_pool_refuses_buffers_over_max_pixels() {
        use crate::testing::vp9;
        let max = 640 * 480;
        // The limit is a memory bound over every shape up to 16384 a side, so a picture well
        // over it (the header check, `header.rs`, refuses one just over it exactly).
        for frame in [
            vp9::intra_only(0, 8, 4096, 4096),
            vp9::intra_only(2, 10, 4096, 4096),
            vp9::keyframe(0, 8, 16384, 512),
        ] {
            let mut d = Decoder::open(1, max).unwrap();
            let e = d.decode(&frame, &[frame[0] & 0x10 != 0]).unwrap_err();
            assert_eq!(e.code, sys::MEM_ERROR, "{e:?}");
            assert!(e.refused.is_some_and(|b| b > u64::from(max)), "{e:?}");
        }
        // Within the limit the buffer is taken; libvpx fails later, on the missing rest.
        let mut d = Decoder::open(1, max).unwrap();
        let e = d
            .decode(&vp9::intra_only(0, 8, 640, 480), &[false])
            .unwrap_err();
        assert_eq!(e.refused, None, "{e:?}");
        // The second frame of a superframe, after a keyframe libvpx decodes.
        let key = first_packet("vp90-2-03-deltaq.webm");
        let big = vp9::intra_only(0, 8, 4096, 4096);
        let mut d = Decoder::open(1, max).unwrap();
        d.decode(&key, &[false]).unwrap();
        assert!(d.next().is_some());
        let e = d
            .decode(&vp9::superframe(&[&key, &big]), &[false, false])
            .unwrap_err();
        assert!(e.refused.is_some(), "{e:?}");
        // After a reset the decoder takes a packet again.
        d.reset().unwrap();
        let e = d.decode(&big, &[false]).unwrap_err();
        assert!(e.refused.is_some(), "{e:?}");
    }

    /// libvpx's `vpx_realloc_frame_buffer` for a 4:2:0 `w` × `h` frame (as `fin-vpx-sys`'s
    /// tests have it).
    #[cfg(feature = "testing")]
    fn need(w: u64, h: u64, high: u64) -> u64 {
        let (aw, ah) = ((w + 7) & !7, (h + 7) & !7);
        let ys = (aw + 64 + 31) & !31;
        (1 + high) * ((ah + 64) * ys + 2 * ((ah / 2 + 32) * (ys / 2))) + 31
    }

    /// Each buffer is held to the limit of its own frame's bit depth, as the header check
    /// gives it (#412, #418), never to the first frame's profile bit.
    #[cfg(feature = "testing")]
    #[test]
    fn each_buffer_is_held_to_its_own_frames_depth() {
        use crate::testing::vp9;
        let key = first_packet("vp90-2-03-deltaq.webm"); // 8-bit, 352×240
        // #412: an 8-bit keyframe, then a 10-bit one of `max_pixels`: both buffers fit.
        let max = 1920 * 1080;
        let ten = vp9::keyframe(2, 10, 1920, 1080);
        let mut d = Decoder::open(1, max).unwrap();
        assert!(
            need(1920, 1080, 1) > d.max_buffer(false),
            "the 8-bit cap is short of it"
        );
        let e = d
            .decode(&vp9::superframe(&[&key, &ten]), &[false, true])
            .unwrap_err();
        assert_eq!(e.refused, None, "{e:?}");
        // #418: an inter frame on the 8-bit stream that sets the profile-2 bit is held to the
        // 8-bit cap. Its width is 16 times the reference's, as far as libvpx's scaling allows,
        // and its height the least whose 8-bit buffer is over the 8-bit cap.
        let max = 352 * 240;
        let mut d = Decoder::open(1, max).unwrap();
        let (low, high) = (d.max_buffer(false), d.max_buffer(true));
        let w = 16 * 352;
        let h = (120..=16 * 240)
            .step_by(8)
            .find(|&h| need(w, h, 0) > low)
            .unwrap();
        assert!(need(w, h, 0) <= high, "{w}x{h} must fit the high cap");
        let spoofed = vp9::inter(2, 1, [0, 0, 0], vp9::InterSize::Coded(w as u32, h as u32));
        d.decode(&key, &[false]).unwrap();
        while d.next().is_some() {}
        let e = d.decode(&spoofed, &[false]).unwrap_err();
        assert_eq!(e.code, sys::MEM_ERROR, "{e:?}");
        assert_eq!(e.refused, Some(need(w, h, 0)), "{e:?}");
        // At high depth the same request fits (the flag, not the byte, picks the cap).
        let mut d = Decoder::open(1, max).unwrap();
        d.decode(&key, &[false]).unwrap();
        while d.next().is_some() {}
        let e = d.decode(&spoofed, &[true]).unwrap_err();
        assert_eq!(e.refused, None, "{e:?}");
        // A frame the header check did not list gets no buffer.
        let mut d = Decoder::open(1, max).unwrap();
        let e = d.decode(&key, &[]).unwrap_err();
        assert_eq!(e.code, sys::MEM_ERROR, "{e:?}");
        assert_eq!(e.refused, None, "{e:?}");
        assert!(e.detail.is_some_and(|s| s.contains("header check")));
    }
}
