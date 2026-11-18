//! Lottie templates through native thorvg (6D Decisions 15–16, spec §11.1): a template loaded
//! once ([`Template::load`]), its slots set from the plan ([`Template::set_slots`]) and frames
//! drawn at a raster size ([`Template::render`]) into premultiplied RGBA8. Native only (thorvg
//! is C++), never in `fin-wasm`.
//!
//! **The only `unsafe` of `fin-graphics`** is here: the calls into `fin-thorvg-sys`' shim, each
//! made holding [`fin_thorvg_sys::LOCK`] (thorvg is built without thread support, so its
//! globals are unguarded across handles too). The handle is owned by one [`Template`] and freed
//! on drop. Everything else (the frame index, slot JSON, the text slots' rewrite and layout) is
//! safe Rust in [`slots`], `prepare` and `text`, and a frame's memory plan in [`budget`].
//!
//! **Failures** are typed and leave no handle: JSON that is not one template object, or a
//! template outside the shim's bounds (frames, duration, composition size), is
//! `TEMPLATE_INVALID {reason: loadFailed}`; a slot document thorvg refuses is `TEMPLATE_INVALID
//! {reason: slots}`; a render size outside `1…MAX_SIDE` is `INVALID_RANGE`; a frame thorvg
//! cannot draw is `TEMPLATE_INVALID {reason: renderFailed}`. A template that crashes thorvg is
//! not caught here: `media.templateCheck` runs it in a throwaway worker first (Decision 17).

pub mod budget;
mod check;
mod prepare;
mod sids;
pub mod slots;
mod text;

use std::ffi::CString;
use std::ptr::{self, NonNull};
use std::sync::MutexGuard;

use fin_core::CoreError;
use fin_media::Size;
use fin_thorvg_sys as sys;
use serde_json::json;

pub use check::{bound_values, check_picture, check_texts, check_values};
pub use prepare::{
    Prepared, REWRITE_LIMIT, TemplateFont, TextSlot, image_sid, invalid as invalid_template,
    prepare,
};
pub use slots::{
    PlanSlot, SlotImage, SlotValue, TextImage, frame_index, plan_slot, png_data_url, slots_json,
};
pub use text::{
    Justify, TextDoc, caption_plan, check_fonts, layout_origin, text_request, unpinned,
};

/// The thorvg release linked (part of `media.templateCheck`'s verdict key).
pub const THORVG_VERSION: &str = sys::VERSION;
/// The largest raster side thorvg draws.
pub const MAX_SIDE: u32 = sys::MAX_SIDE;
/// thorvg's `INVALID_ARGUMENT`, as a [`Template::set_slots`] refusal's `details.result`: among
/// others, a document naming only slots no property of the template uses.
pub const INVALID_ARGUMENT: i32 = sys::INVALID_ARGUMENT;

fn lock() -> MutexGuard<'static, ()> {
    sys::LOCK.lock().unwrap_or_else(|e| e.into_inner())
}

/// A template's frame count (`op − ip`), duration in seconds and composition size.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TemplateInfo {
    pub frames: f32,
    pub duration: f32,
    pub width: f32,
    pub height: f32,
}

impl TemplateInfo {
    /// The frames a render may ask for: `0..count()` (a fractional last frame counts).
    pub fn count(&self) -> u32 {
        self.frames.ceil().clamp(1.0, sys::MAX_FRAMES) as u32
    }
}

/// A loaded template (one thorvg animation, its canvas and its applied slots).
pub struct Template {
    raw: NonNull<sys::FinTvgAnim>,
    info: TemplateInfo,
}

// SAFETY: the handle is owned by this `Template` alone (no copy of the pointer escapes), and
// every call into the shim holds `LOCK`, so no two threads ever use thorvg at once. A handle
// does hold state of the thread that made it: thorvg 1.1.3's software renderer keeps the
// memory pool of its creating thread (`mpoolReq`, a thread-local pointer), and uses it from
// whichever thread renders. That is sound to move because the pool is only ever touched holding
// `LOCK` (one thread at a time, whichever it is), and it outlives its thread: every pool is
// kept in thorvg's global registry (`_pools`) until `mpoolTerm`, which only engine termination
// calls, and the shim never terminates the engine. thorvg's other thread-local is a scratch
// path buffer each call fills for itself. So moving a `Template` to another thread (the
// worker's family is `Send`) is sound (`a_template_moves_between_threads`).
unsafe impl Send for Template {}

fn template_error(reason: &str, rc: i32, message: String) -> CoreError {
    CoreError::new("TEMPLATE_INVALID", message)
        .with_details(json!({ "reason": reason, "result": rc }))
}

impl Template {
    /// Loads Lottie JSON (copied by thorvg).
    pub fn load(json: &[u8]) -> Result<Template, CoreError> {
        let _l = lock();
        let mut raw = ptr::null_mut();
        // SAFETY: `json` is valid for `json.len()` bytes for the call (the shim copies them),
        // `raw` is a valid out pointer, and `LOCK` is held.
        let rc = unsafe { sys::fin_tvg_load(json.as_ptr(), json.len(), &mut raw) };
        let raw = match NonNull::new(raw) {
            Some(raw) if rc == sys::OK => raw,
            _ => {
                return Err(prepare::invalid(&format!(
                    "thorvg refused the template (result {rc})"
                ))
                .with_details(json!({ "reason": "loadFailed", "result": rc })));
            }
        };
        let mut info = sys::FinTvgInfo::default();
        // SAFETY: `raw` is the live handle just loaded; `info` is a valid out pointer; `LOCK`
        // is held.
        let rc = unsafe { sys::fin_tvg_info(raw.as_ptr(), &mut info) };
        let t = Template {
            raw,
            info: TemplateInfo {
                frames: info.frames,
                duration: info.duration,
                width: info.width,
                height: info.height,
            },
        };
        if rc != sys::OK {
            drop(_l);
            return Err(template_error(
                "loadFailed",
                rc,
                format!("thorvg answered no template info (result {rc})"),
            ));
        }
        Ok(t)
    }

    pub fn info(&self) -> TemplateInfo {
        self.info
    }

    /// Applies a slot document (replacing the slots applied before); refused documents change
    /// nothing.
    pub fn set_slots(&mut self, slots_json: &str) -> Result<(), CoreError> {
        let c = CString::new(slots_json).map_err(|_| {
            template_error(
                "slots",
                sys::INVALID_ARGUMENT,
                "slot JSON holds a NUL".into(),
            )
        })?;
        let _l = lock();
        // SAFETY: `self.raw` is a live handle owned by `self`; `c` is NUL-terminated and valid
        // for the call; `LOCK` is held.
        let rc = unsafe { sys::fin_tvg_set_slots(self.raw.as_ptr(), c.as_ptr()) };
        if rc == sys::OK {
            Ok(())
        } else {
            Err(template_error(
                "slots",
                rc,
                format!("thorvg refused the template's slots (result {rc})"),
            ))
        }
    }

    /// Back to the template's own slot values.
    pub fn clear_slots(&mut self) -> Result<(), CoreError> {
        let _l = lock();
        // SAFETY: `self.raw` is a live handle owned by `self`; `LOCK` is held.
        let rc = unsafe { sys::fin_tvg_clear_slots(self.raw.as_ptr()) };
        if rc == sys::OK {
            Ok(())
        } else {
            Err(template_error(
                "slots",
                rc,
                format!("thorvg could not clear the slots (result {rc})"),
            ))
        }
    }

    /// Draws `frame` (< [`TemplateInfo::count`]) scaled to `size` on a transparent canvas:
    /// premultiplied RGBA8, `4 × width × height` bytes.
    pub fn render(&mut self, frame: u32, size: Size) -> Result<Vec<u8>, CoreError> {
        let (w, h) = (size.width, size.height);
        if w == 0 || h == 0 || w > MAX_SIDE || h > MAX_SIDE {
            return Err(CoreError::new(
                "INVALID_RANGE",
                format!("a Lottie raster is 1 to {MAX_SIDE} px a side, not {w} × {h}"),
            )
            .with_details(json!({ "path": "size", "min": 1, "max": MAX_SIDE })));
        }
        let mut out = vec![0u8; (w as usize) * (h as usize) * 4];
        let _l = lock();
        // SAFETY: `self.raw` is a live handle owned by `self`; `out` is valid for writes of
        // `out.len()` bytes, which is what the shim checks `w × h × 4` against; `LOCK` is held.
        let rc = unsafe {
            sys::fin_tvg_render(
                self.raw.as_ptr(),
                frame,
                w,
                h,
                sys::ORDER_ABGR8888,
                out.as_mut_ptr(),
                out.len(),
            )
        };
        if rc == sys::OK {
            Ok(out)
        } else {
            Err(template_error(
                "renderFailed",
                rc,
                format!("thorvg could not draw frame {frame} at {w} × {h} (result {rc})"),
            ))
        }
    }
}

impl Drop for Template {
    fn drop(&mut self) {
        let _l = lock();
        // SAFETY: `self.raw` came from `fin_tvg_load`, is owned by `self` alone and is freed
        // once, here, holding `LOCK`.
        unsafe { sys::fin_tvg_free(self.raw.as_ptr()) }
    }
}
