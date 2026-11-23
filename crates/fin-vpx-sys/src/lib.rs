//! libvpx v1.17.0's VP9 decoder (6B-2 plan Task 9, spec §6.4), built from the pinned submodule
//! `third_party/libvpx` by `build.rs` with the `cc` crate (no configure, no make: the
//! configuration is committed under `config/`; nasm for the x86_64 assembly), and the
//! declarations of `shim/fin_vpx.c`, which owns every libvpx struct and the decoder's frame
//! buffers, so Rust mirrors none of their layouts.
//!
//! **Linux x86_64 only** (6B-2 OD11: no libvpx on Windows or macOS). On every other target the
//! crate is empty and `build.rs` compiles nothing, **Linux aarch64 included**: no aarch64 Linux
//! host, cross toolchain or CI job exists to build and test it, so it is gated off (6B-2 Batch C
//! review, S3) until #376 ("libvpx VP9 decode on Linux aarch64") is worked. Its
//! generated configuration stays under `config/aarch64-unknown-linux-gnu/`, so lifting the gate
//! is widening [`BUILT`]'s `cfg` here and in `build.rs`. A crate of its own with no features, so
//! the C build runs once per profile. The safe wrapper is `fin-codecs`' `vpx/ffi.rs`.

#[cfg(test)]
mod version;

/// Whether this target links libvpx: Linux x86_64 only (`build.rs` keeps the same rule).
pub const BUILT: bool = cfg!(all(target_os = "linux", target_arch = "x86_64"));

#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
mod linux {
    use std::ffi::c_char;

    /// The shim's decoder handle.
    #[repr(C)]
    pub struct FinVpx {
        _opaque: [u8; 0],
    }

    /// One decoded picture (`FinVpxImage`), borrowed from the decoder until its next
    /// [`fin_vpx_decode`], [`fin_vpx_reset`] or [`fin_vpx_close`].
    #[repr(C)]
    #[derive(Debug, Clone, Copy)]
    pub struct FinVpxImage {
        pub planes: [*const u8; 3],
        /// Bytes a row, per plane.
        pub stride: [i32; 3],
        /// The display size.
        pub width: u32,
        pub height: u32,
        /// 8, 10 or 12.
        pub bit_depth: i32,
        /// Bytes a sample: 1, or 2 for a high-bit-depth image.
        pub bytes: i32,
        pub x_chroma_shift: i32,
        pub y_chroma_shift: i32,
        /// `vpx_color_space_t` (`CS_*`).
        pub colour_space: i32,
        /// `vpx_color_range_t`: 1 full range.
        pub full_range: i32,
    }

    impl Default for FinVpxImage {
        fn default() -> Self {
            FinVpxImage {
                planes: [std::ptr::null(); 3],
                stride: [0; 3],
                width: 0,
                height: 0,
                bit_depth: 0,
                bytes: 0,
                x_chroma_shift: 0,
                y_chroma_shift: 0,
                colour_space: 0,
                full_range: 0,
            }
        }
    }

    /// `vpx_codec_err_t`.
    pub const OK: i32 = 0;
    pub const ERROR: i32 = 1;
    pub const MEM_ERROR: i32 = 2;
    pub const ABI_MISMATCH: i32 = 3;
    pub const INCAPABLE: i32 = 4;
    pub const UNSUP_BITSTREAM: i32 = 5;
    pub const UNSUP_FEATURE: i32 = 6;
    pub const CORRUPT_FRAME: i32 = 7;
    pub const INVALID_PARAM: i32 = 8;

    /// `vpx_color_space_t`.
    pub const CS_UNKNOWN: i32 = 0;
    pub const CS_BT_601: i32 = 1;
    pub const CS_BT_709: i32 = 2;
    pub const CS_SMPTE_170: i32 = 3;
    pub const CS_SMPTE_240: i32 = 4;
    pub const CS_BT_2020: i32 = 5;
    pub const CS_SRGB: i32 = 7;

    unsafe extern "C" {
        pub fn fin_vpx_version() -> *const c_char;
        pub fn fin_vpx_build_config() -> *const c_char;
        /// Frame buffers come from the shim's pool, which refuses one larger than any 4:2:0
        /// picture of at most `max_pixels` pixels needs (0: libvpx's own limit only).
        pub fn fin_vpx_open(threads: u32, max_pixels: u32, out: *mut *mut FinVpx) -> i32;
        /// `high[k]` (`frames` of them) is non-zero when the packet's k-th frame that asks for
        /// a frame buffer decodes at high bit depth: its buffer is held to that depth's limit; a
        /// frame past the list gets none.
        pub fn fin_vpx_decode(
            d: *mut FinVpx,
            data: *const u8,
            len: usize,
            high: *const u8,
            frames: usize,
        ) -> i32;
        pub fn fin_vpx_next(d: *mut FinVpx, out: *mut FinVpxImage) -> i32;
        pub fn fin_vpx_error_detail(d: *mut FinVpx) -> *const c_char;
        /// The buffer size the last decode was refused for being over `max_pixels`, or 0.
        pub fn fin_vpx_refused(d: *mut FinVpx) -> usize;
        /// The largest buffer a decode may take, at 8 bits (`high` 0) or above.
        pub fn fin_vpx_max_buffer(d: *mut FinVpx, high: i32) -> usize;
        /// Starts the decoder again with the same configuration, every reference dropped.
        pub fn fin_vpx_reset(d: *mut FinVpx) -> i32;
        pub fn fin_vpx_close(d: *mut FinVpx);
    }

    #[cfg(test)]
    mod tests {
        use super::*;
        use std::ffi::CStr;

        fn open(threads: u32, max_pixels: u32) -> *mut FinVpx {
            let mut d = std::ptr::null_mut();
            // SAFETY: `d` is valid to write.
            assert_eq!(unsafe { fin_vpx_open(threads, max_pixels, &mut d) }, OK);
            assert!(!d.is_null());
            d
        }

        #[test]
        fn the_pinned_libvpx_is_linked_with_the_committed_configuration() {
            // SAFETY: static NUL-terminated strings.
            let v = unsafe { CStr::from_ptr(fin_vpx_version()) };
            assert_eq!(v.to_str().unwrap(), "v1.17.0");
            // SAFETY: as above.
            let cfg = unsafe { CStr::from_ptr(fin_vpx_build_config()) };
            let cfg = cfg.to_str().unwrap();
            for opt in [
                "--disable-vp8",
                "--disable-vp9-encoder",
                "--enable-vp9-highbitdepth",
                "--size-limit=16384x16384",
            ] {
                assert!(cfg.contains(opt), "{cfg}");
            }
        }

        #[test]
        fn open_decode_garbage_reset_and_close() {
            let d = open(2, 0);
            let junk = [0x00u8, 0x01, 0x02];
            // SAFETY: the decoder is open; `junk` is a live slice.
            let r = unsafe { fin_vpx_decode(d, junk.as_ptr(), junk.len(), std::ptr::null(), 0) };
            assert_ne!(r, OK);
            let mut img = FinVpxImage::default();
            // SAFETY: as above; `img` is valid to write.
            assert_eq!(unsafe { fin_vpx_next(d, &mut img) }, 0);
            // SAFETY: the decoder is open; a reset keeps it usable.
            assert_eq!(unsafe { fin_vpx_reset(d) }, OK);
            // SAFETY: as above.
            assert_ne!(
                unsafe { fin_vpx_decode(d, junk.as_ptr(), junk.len(), std::ptr::null(), 0) },
                OK
            );
            // SAFETY: as above.
            assert_eq!(unsafe { fin_vpx_refused(d) }, 0);
            // SAFETY: closed once.
            unsafe { fin_vpx_close(d) };
        }

        /// A length libvpx cannot take is refused before libvpx is called, with a detail of the
        /// shim's own (libvpx gives none for it); the next decode clears it.
        #[test]
        fn a_packet_over_4_gib_has_a_detail() {
            let d = open(1, 0);
            let one = [0x82u8];
            // SAFETY: the decoder is open; the shim refuses the length before reading anything
            // from `one` (Rust makes no slice of that length).
            let r = unsafe {
                fin_vpx_decode(
                    d,
                    one.as_ptr(),
                    (u32::MAX as usize) + 1,
                    std::ptr::null(),
                    0,
                )
            };
            assert_eq!(r, INVALID_PARAM);
            // SAFETY: the decoder is open; the detail is a static NUL-terminated string.
            let detail = unsafe { CStr::from_ptr(fin_vpx_error_detail(d)) };
            assert!(detail.to_str().unwrap().contains("4 GiB"), "{detail:?}");
            // SAFETY: the decoder is open; `one` is a live slice.
            assert_ne!(
                unsafe { fin_vpx_decode(d, one.as_ptr(), one.len(), std::ptr::null(), 0) },
                OK
            );
            // SAFETY: as above.
            let after = unsafe { fin_vpx_error_detail(d) };
            if !after.is_null() {
                // SAFETY: a non-null detail is NUL-terminated.
                let after = unsafe { CStr::from_ptr(after) };
                assert!(!after.to_str().unwrap().contains("4 GiB"), "{after:?}");
            }
            // SAFETY: closed once.
            unsafe { fin_vpx_close(d) };
        }

        /// libvpx's `vpx_realloc_frame_buffer` for a 4:2:0 `w` × `h` frame: border 32, no byte
        /// alignment, plus the 31 bytes an external buffer gets.
        fn need(w: u64, h: u64, high: u64) -> u64 {
            let (aw, ah) = ((w + 7) & !7, (h + 7) & !7);
            let ys = (aw + 64 + 31) & !31;
            (1 + high) * ((ah + 64) * ys + 2 * ((ah / 2 + 32) * (ys / 2))) + 31
        }

        /// The pool's limit holds every picture within `max_pixels` (at either depth, any
        /// shape up to 16384 a side), doubles at high bit depth, and is none for 0.
        #[test]
        fn the_buffer_limit_covers_every_picture_within_max_pixels() {
            for max in [64u64, 352 * 288, 1920 * 1080, 8192 * 8192] {
                let d = open(1, max as u32);
                // SAFETY: the decoder is open.
                let (low, high) = unsafe { (fin_vpx_max_buffer(d, 0), fin_vpx_max_buffer(d, 1)) };
                let (low, high) = (low as u64, high as u64);
                let mut shapes = vec![(1, max.min(16384)), (max.min(16384), 1)];
                let side = max.isqrt();
                shapes.extend([
                    (side, side),
                    (8, max / 8),
                    (16384, max / 16384),
                    (9, max / 9),
                ]);
                for (w, h) in shapes {
                    if w == 0 || h == 0 || w > 16384 || h > 16384 {
                        continue;
                    }
                    assert!(w * h <= max, "{w}x{h}");
                    assert!(need(w, h, 0) <= low, "{max}: {w}x{h}");
                    assert!(need(w, h, 1) <= high, "{max}: {w}x{h}");
                }
                assert_eq!(high - 31, 2 * (low - 31), "{max}");
                // SAFETY: closed once.
                unsafe { fin_vpx_close(d) };
            }
            // A square of four times the limit's pixels needs more than the limit.
            let d = open(1, 1920 * 1080);
            // SAFETY: the decoder is open.
            assert!(need(3840, 2160, 0) > unsafe { fin_vpx_max_buffer(d, 0) } as u64);
            // SAFETY: closed once.
            unsafe { fin_vpx_close(d) };
            let d = open(1, 0);
            // SAFETY: the decoder is open.
            assert_eq!(unsafe { fin_vpx_max_buffer(d, 0) }, usize::MAX);
            // SAFETY: closed once.
            unsafe { fin_vpx_close(d) };
        }
    }
}

#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
pub use linux::*;

#[cfg(test)]
mod gate {
    /// The gate (6B-2 Batch C review, S3): libvpx is linked on Linux x86_64 and nowhere else,
    /// Linux aarch64 included.
    #[test]
    fn libvpx_is_built_on_linux_x86_64_only() {
        let want = cfg!(target_os = "linux") && cfg!(target_arch = "x86_64");
        assert_eq!(super::BUILT, want);
    }
}
