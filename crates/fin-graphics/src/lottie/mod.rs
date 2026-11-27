//! Lottie templates (6D Decisions 15–16, spec §11.1): a template loaded once (`Template::load`),
//! its slots set from the plan (`Template::set_slots`) and frames drawn at a raster size
//! (`Template::render`) into premultiplied RGBA8 by native thorvg (`tvg.rs`, the `lottie`
//! feature: C++, native only, never in `fin-wasm`).
//!
//! **Two features.** `lottie-plan` is the pure part, safe Rust that builds for `wasm32`: the
//! frame index (`fin_media::graphic_time`), slot JSON ([`slots`]), the text slots' rewrite and
//! layout (`prepare`, `text`), the plan's slot and text selection ([`plan`]) and a frame's
//! memory plan ([`budget`]). The browser's engine
//! (`fin-wasm::core::lottie_frame`, 6F Task 17) takes it, so the frame dotlottie-web draws, the
//! slot document it applies and the template it loads are built by the code the look's worker
//! runs. `lottie` adds thorvg: **the only `unsafe` of `fin-graphics`** is in `tvg.rs`, the calls
//! into `fin-thorvg-sys`' shim, each made holding `fin_thorvg_sys::LOCK` (thorvg is built
//! without thread support, so its globals are unguarded across handles too). The handle is
//! owned by one `Template` and freed on drop.
//!
//! **Failures** are typed and leave no handle: JSON that is not one template object, or a
//! template outside the shim's bounds (frames, duration, composition size), is
//! `TEMPLATE_INVALID {reason: loadFailed}`; a slot document thorvg refuses is `TEMPLATE_INVALID
//! {reason: slots}`; a render size outside `1…MAX_SIDE` is `INVALID_RANGE`; a frame thorvg
//! cannot draw is `TEMPLATE_INVALID {reason: renderFailed}`. A template that crashes thorvg is
//! not caught here: `media.templateCheck` runs it in a throwaway worker first (Decision 17).

pub mod budget;
mod check;
pub mod frame;
pub mod plan;
mod prepare;
mod sids;
pub mod slots;
// The T2 corpus (6F Task 18): native thorvg against the shipped dotlottie-web.
#[cfg(feature = "testing")]
pub mod t2;
mod text;
#[cfg(feature = "lottie")]
mod tvg;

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
#[cfg(feature = "lottie")]
pub use tvg::{MAX_SIDE, THORVG_VERSION, Template, TemplateInfo};
