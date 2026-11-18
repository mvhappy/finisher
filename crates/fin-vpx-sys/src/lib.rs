//! libvpx v1.17.0's VP9 decoder (6B-2 plan Task 9, spec §6.4), built from the pinned submodule
//! `third_party/libvpx` by `build.rs` with the `cc` crate (no configure, no make: the
//! configuration is committed under `config/`; nasm for the x86_64 assembly), and the
//! declarations of `shim/fin_vpx.c`, which owns every libvpx struct so Rust mirrors none of
//! their layouts.
//!
//! **Linux only** (6B-2 OD11): on every other target the crate is empty and `build.rs` compiles
//! nothing. A crate of its own with no features, so the C build runs once per profile. The safe
//! wrapper is `fin-codecs`' `vpx/ffi.rs`.

#[cfg(test)]
mod version;

#[cfg(target_os = "linux")]
mod linux {
    use std::ffi::c_char;

    /// The shim's decoder handle.
    #[repr(C)]
    pub struct FinVpx {
        _opaque: [u8; 0],
    }

    /// One decoded picture (`FinVpxImage`), borrowed from the decoder until its next
    /// [`fin_vpx_decode`] or [`fin_vpx_close`].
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

    /// What a frame header says before decoding.
    #[repr(C)]
    #[derive(Debug, Clone, Copy, Default)]
    pub struct FinVpxPeek {
        pub width: u32,
        pub height: u32,
        pub is_keyframe: i32,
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
        pub fn fin_vpx_open(threads: u32, out: *mut *mut FinVpx) -> i32;
        pub fn fin_vpx_decode(d: *mut FinVpx, data: *const u8, len: usize) -> i32;
        pub fn fin_vpx_next(d: *mut FinVpx, out: *mut FinVpxImage) -> i32;
        pub fn fin_vpx_error_detail(d: *mut FinVpx) -> *const c_char;
        pub fn fin_vpx_close(d: *mut FinVpx);
        pub fn fin_vpx_peek(data: *const u8, len: usize, out: *mut FinVpxPeek) -> i32;
    }

    #[cfg(test)]
    mod tests {
        use super::*;
        use std::ffi::CStr;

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
        fn open_decode_garbage_and_close() {
            let mut d = std::ptr::null_mut();
            // SAFETY: `d` is valid to write.
            assert_eq!(unsafe { fin_vpx_open(2, &mut d) }, OK);
            assert!(!d.is_null());
            let junk = [0x00u8, 0x01, 0x02];
            // SAFETY: the decoder is open; `junk` is a live slice.
            let r = unsafe { fin_vpx_decode(d, junk.as_ptr(), junk.len()) };
            assert_ne!(r, OK);
            let mut img = FinVpxImage::default();
            // SAFETY: as above; `img` is valid to write.
            assert_eq!(unsafe { fin_vpx_next(d, &mut img) }, 0);
            // SAFETY: closed once.
            unsafe { fin_vpx_close(d) };
        }
    }
}

#[cfg(target_os = "linux")]
pub use linux::*;
