//! What a graphic plan asks of a prepared template, as the look's worker (`fin-workers`
//! `media/lotties.rs`) and the browser's Lottie worker (`fin-wasm::core::lottie_frame`, 6F Task
//! 17) both draw it: the composition's size and the raster size of a scale, the frame count, the
//! slot values a frame sets and the texts it draws. Pure; one definition for both sides.

use std::collections::BTreeMap;

use fin_core::CoreError;
use fin_core::eval::{GraphicPlan, PlanValue};
use fin_media::Size;

use super::check::bound_values;
use super::prepare::{Prepared, TextSlot, invalid};
use super::slots::{PlanSlot, SlotValue, plan_slot};

/// The most frames (`op − ip`) a template may have: thorvg's shim refuses more at load
/// (`FIN_TVG_MAX_FRAMES`; `tvg.rs` asserts the two are equal).
pub const MAX_FRAMES: f32 = 1_000_000.0;
/// The largest raster side drawn (one definition in `fin-media`, which the export preflight's
/// template bound shares: fin-node links no fin-graphics).
pub use fin_media::raster::TEMPLATE_MAX_RASTER_SIDE as MAX_RASTER_SIDE;
/// The most one frame may hold (its `budget::Budget`), on both sides.
pub const PLAN_LIMIT: u64 = 768 << 20;
/// The largest dotLottie file read (as the probe's whole-file limit).
pub const READ_LIMIT: u64 = 256 << 20;
/// A text slot is drawn at this many times the template's raster scale (spec §11.1).
pub const TEXT_OVERSAMPLE: f64 = 2.0;

/// A dotLottie file of `size` bytes is read only up to [`READ_LIMIT`]: past it, `MEDIA_LIMIT
/// {limit: lottieBytes, value, max}` naming that limit (not the frame budget's).
pub fn check_read(size: u64) -> Result<(), CoreError> {
    if size <= READ_LIMIT {
        return Ok(());
    }
    Err(CoreError::new(
        "MEDIA_LIMIT",
        format!("the dotLottie file is {size} bytes, past {READ_LIMIT}"),
    )
    .with_details(serde_json::json!({ "limit": "lottieBytes", "value": size, "max": READ_LIMIT })))
}

/// The frames a render may ask for of a template of `frames` (`op − ip`, thorvg's count):
/// `0..frame_count(frames)` (a fractional last frame counts).
pub fn frame_count(frames: f32) -> u32 {
    frames.ceil().clamp(1.0, MAX_FRAMES) as u32
}

/// The composition's size, each side rounded and at least 1 px (`TEMPLATE_INVALID
/// {reason: loadFailed}` when the template has none).
pub fn intrinsic(p: &Prepared) -> Result<Size, CoreError> {
    let side = |v: f64| (v.round().clamp(1.0, f64::from(u32::MAX)) as u32).max(1);
    let [w, h] = p.size.ok_or_else(|| invalid("it has no size"))?;
    Ok(Size::new(side(w), side(h)))
}

/// The raster size of a template of `intrinsic` size drawn at `scale` (its effective scale in
/// the output): the ladder size (`fin_media::raster::ladder_size`, 6D Decision 3), at most
/// [`MAX_RASTER_SIDE`] a side. Never a canvas's or element's size. One definition in
/// `fin-media` (`raster::template_raster_size`), shared with the export preflight.
pub use fin_media::raster::template_raster_size as raster_size;

/// A text slot's drawing scale for a raster at `raster_scale` raster px per template unit:
/// [`TEXT_OVERSAMPLE`] times it, between 1/64 and `max` (`fin_captions::MAX_SCALE`).
pub fn text_scale(raster_scale: f64, max: f64) -> f64 {
    (raster_scale * TEXT_OVERSAMPLE).clamp(1.0 / 64.0, max)
}

/// Each text slot's text: the plan's, else the template's own.
pub fn plan_texts<'p>(p: &'p Prepared, g: &'p GraphicPlan) -> Vec<(&'p TextSlot, &'p str)> {
    p.texts
        .iter()
        .map(|s| match g.slots.get(&s.id) {
            Some(PlanValue::Text(t)) => (s, t.as_str()),
            _ => (s, s.doc.text.as_str()),
        })
        .collect()
}

/// The plan's slot values a frame of `p` depends on: those of the slots it binds and of its
/// text slots. A declared slot nothing binds, animated or not, changes nothing drawn.
pub fn keyed_slots<'a>(p: &Prepared, g: &'a GraphicPlan) -> BTreeMap<&'a String, &'a PlanValue> {
    let drawn = |id: &String| p.bound.contains(id) || p.texts.iter().any(|t| &t.id == id);
    g.slots.iter().filter(|(id, _)| drawn(id)).collect()
}

/// The plan's slot values a frame sets, before its images are decoded: the values of the slots
/// the template binds (`Prepared::bound`; a declared slot nothing binds draws nothing and is
/// left out, as `media.templateCheck` leaves it), and the image slots' `(slot, asset)` pairs.
/// An image goes only to an image slot, and nothing else does: thorvg reads a slot's value as
/// its property's type.
pub fn plan_values(
    p: &Prepared,
    g: &GraphicPlan,
) -> (BTreeMap<String, SlotValue>, Vec<(String, String)>) {
    let mut values = BTreeMap::new();
    let mut assets = Vec::new();
    for (id, v) in &g.slots {
        if !p.slots.contains(id) {
            continue;
        }
        let image = p.image_slots.contains(id);
        match plan_slot(v) {
            PlanSlot::Value(v) if !image => {
                values.insert(id.clone(), v);
            }
            PlanSlot::Asset(a) if image => assets.push((id.clone(), a)),
            _ => {}
        }
    }
    let values = bound_values(values, &p.bound);
    assets.retain(|(id, _)| p.bound.contains(id));
    (values, assets)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn read_limit_names_its_own_max() {
        assert!(check_read(READ_LIMIT).is_ok());
        let e = check_read(READ_LIMIT + 1).unwrap_err();
        assert_eq!(e.code, "MEDIA_LIMIT");
        assert_eq!(
            e.details,
            serde_json::json!({ "limit": "lottieBytes", "value": READ_LIMIT + 1, "max": READ_LIMIT })
        );
        assert_ne!(READ_LIMIT, PLAN_LIMIT);
    }
}
