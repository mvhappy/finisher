//! thorvg 1.1.3, the Lottie renderer (6D plan Decisions 15 and 28), built from the pinned
//! submodule `third_party/thorvg` by `build.rs` with the `cc` crate as C++17 (no meson): the
//! Lottie loader, the CPU engine and the PNG (LodePNG) and JPEG (jpgd) loaders only, with no
//! expressions (JerryScript), SIMD, threads or file I/O. And the declarations of
//! `csrc/tvg_shim.c`, which owns every thorvg handle so Rust mirrors no thorvg type. A crate of
//! its own with no features, so the C++ build runs once per profile. The safe wrapper is
//! `fin-graphics`' `lottie/mod.rs`, the only crate that may link this one.
//!
//! **Every call must hold [`LOCK`]**: thorvg is built without thread support, so its globals (the
//! loader cache, the renderer count, the bitmap colour space) are unguarded, across handles too.

use std::ffi::c_char;
use std::sync::Mutex;

#[cfg(test)]
mod version;

/// The thorvg release linked (the submodule's tag is `v` + this).
pub const VERSION: &str = "1.1.3";

/// Serialises every call into the shim, process-wide.
pub static LOCK: Mutex<()> = Mutex::new(());

/// The shim's template handle.
#[repr(C)]
pub struct FinTvgAnim {
    _opaque: [u8; 0],
}

/// A template's frame count, duration in seconds and composition size (`FinTvgInfo`; the size is
/// the composition's whatever size it was last rendered at).
#[repr(C)]
#[derive(Debug, Default, Clone, Copy, PartialEq)]
pub struct FinTvgInfo {
    pub frames: f32,
    pub duration: f32,
    pub width: f32,
    pub height: f32,
}

/// `TVG_RESULT_SUCCESS`.
pub const OK: i32 = 0;
/// `TVG_RESULT_INVALID_ARGUMENT`: also a malformed template, frame or size.
pub const INVALID_ARGUMENT: i32 = 1;
/// `TVG_RESULT_INSUFFICIENT_CONDITION`.
pub const INSUFFICIENT_CONDITION: i32 = 2;
/// `TVG_RESULT_FAILED_ALLOCATION`.
pub const FAILED_ALLOCATION: i32 = 3;
/// `TVG_RESULT_MEMORY_CORRUPTION`.
pub const MEMORY_CORRUPTION: i32 = 4;
/// `TVG_RESULT_NOT_SUPPORTED`: e.g. bytes no compiled loader takes.
pub const NOT_SUPPORTED: i32 = 5;
/// `TVG_RESULT_SYSTEM_ERROR`: the engine did not start.
pub const SYSTEM_ERROR: i32 = 6;
/// `TVG_RESULT_UNKNOWN`.
pub const UNKNOWN: i32 = 255;

/// The canvas draws premultiplied ABGR8888 words (the production order).
pub const ORDER_ABGR8888: u32 = 0;
/// The canvas draws premultiplied ARGB8888 words. Either order comes out as RGBA8.
pub const ORDER_ARGB8888: u32 = 1;
/// The largest width or height [`fin_tvg_render`] accepts (`FIN_TVG_MAX_SIDE`).
pub const MAX_SIDE: u32 = 16384;
/// The most frames (`op - ip`) a template may have (`FIN_TVG_MAX_FRAMES`); more is refused at load.
pub const MAX_FRAMES: f32 = 1_000_000.0;
/// The longest duration in seconds a template may have (`FIN_TVG_MAX_SECONDS`).
pub const MAX_SECONDS: f32 = 3600.0;
/// The largest composition width or height a template may have (`FIN_TVG_MAX_COMP_SIDE`).
pub const MAX_COMP_SIDE: f32 = 100_000.0;
/// The deepest nesting of arrays and objects [`fin_tvg_json_check`] accepts
/// (`FIN_TVG_JSON_MAX_DEPTH`).
pub const JSON_MAX_DEPTH: u32 = 256;

unsafe extern "C" {
    /// The linked thorvg's version string (static).
    pub fn fin_tvg_version() -> *const c_char;
    /// 1 when Lottie expressions are compiled in (never in this build).
    pub fn fin_tvg_expressions_supported() -> i32;
    /// [`OK`] when `len` bytes at `json` are exactly one JSON value (RFC 8259: UTF-8, no
    /// trailing bytes, nested at most [`JSON_MAX_DEPTH`] deep), else [`INVALID_ARGUMENT`]. The
    /// grammar only, unlike serde_json: `1e400` is accepted (thorvg reads infinity; the load
    /// bounds refuse it where it matters), and so is nesting from 129 (past serde_json's 128) to
    /// 256.
    pub fn fin_tvg_json_check(json: *const u8, len: usize) -> i32;
    /// Loads Lottie JSON (copied). `*out` is null unless the result is [`OK`]. JSON that is not
    /// exactly one object, or a template outside [`MAX_FRAMES`], [`MAX_SECONDS`] and
    /// [`MAX_COMP_SIDE`] (or with no frame, frame rate, duration or size), is [`INVALID_ARGUMENT`].
    /// A side has no lower bound but > 0: `1e-40` loads, and its scale to a render size is past
    /// f32 (rendering it still answers).
    pub fn fin_tvg_load(json: *const u8, len: usize, out: *mut *mut FinTvgAnim) -> i32;
    /// Frees a handle from [`fin_tvg_load`] (null is a no-op).
    pub fn fin_tvg_free(a: *mut FinTvgAnim);
    pub fn fin_tvg_info(a: *const FinTvgAnim, info: *mut FinTvgInfo) -> i32;
    /// Applies Lottie slot JSON (NUL-terminated), replacing earlier slots; JSON that is not
    /// exactly one object ([`fin_tvg_json_check`]), or names no slot of the template, is refused
    /// before anything changes and the earlier slots stay.
    pub fn fin_tvg_set_slots(a: *mut FinTvgAnim, json: *const c_char) -> i32;
    /// Back to the template's own values.
    pub fn fin_tvg_clear_slots(a: *mut FinTvgAnim) -> i32;
    /// Draws `frame` (< `frames`) scaled to `w` × `h` on a transparent canvas in `order` and
    /// writes premultiplied RGBA8 to `out` (`out_len` = `w` × `h` × 4).
    pub fn fin_tvg_render(
        a: *mut FinTvgAnim,
        frame: u32,
        w: u32,
        h: u32,
        order: u32,
        out: *mut u8,
        out_len: usize,
    ) -> i32;
}

#[cfg(test)]
mod tests {
    #[test]
    fn the_rust_pin_is_the_build_pin() {
        assert_eq!(super::VERSION, super::version::VERSION);
    }
}
