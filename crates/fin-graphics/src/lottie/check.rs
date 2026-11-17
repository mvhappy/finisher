//! What `media.templateCheck` sets (6D Decision 17): every slot of a template at a value other
//! than its default, so the check draws a frame through each slot thorvg would apply. Safe Rust
//! over the template's `slots` (read as a tree only up to [`TREE_LIMIT`], the rest skipped as it
//! is read, as `prepare` reads it).
//!
//! - an image slot (`Prepared::image_slots`): a 4 × 4 opaque picture;
//! - a number `n`: `n / 2`, or 50 for 0;
//! - a two-number value: each moved by 10;
//! - three or four numbers (a colour): each channel inverted, opaque;
//! - a keyframed value: from its first keyframe's `s`;
//! - anything else (or a slot whose default it cannot read): left at its default.
//!
//! Text slots are not here: they are drawn by `fin-captions` and written into the template
//! (`Prepared::instantiate`), and the check writes a picture of its own for each.
//!
//! A template may declare slots no property of it uses: thorvg takes no slot document that names
//! only such slots, so [`bound_values`] keeps the values thorvg takes, each tried alone.

use std::collections::BTreeMap;

use fin_core::CoreError;
use fin_media::Size;
use serde::Deserialize;
use serde_json::Value;
use serde_json::value::RawValue;

use super::Template;
use super::prepare::{Prepared, TREE_LIMIT};
use super::slots::{SlotImage, SlotValue, TextImage, slots_json};

#[derive(Deserialize)]
struct Top<'a> {
    #[serde(borrow, default)]
    slots: Option<&'a RawValue>,
}

/// A small opaque picture (premultiplied magenta): an image slot's value, and each text slot's
/// raster, in a check.
pub fn check_picture() -> SlotImage {
    SlotImage {
        size: Size::new(4, 4),
        rgba8: [255, 0, 255, 255].repeat(16),
    }
}

/// Each text slot's raster in a check: [`check_picture`] at the layer's origin, 1:1.
pub fn check_texts(p: &Prepared) -> Vec<(String, TextImage)> {
    p.texts
        .iter()
        .map(|t| {
            let image = TextImage {
                image: check_picture(),
                at: [0.0, 0.0],
                scale: 1.0,
            };
            (t.id.clone(), image)
        })
        .collect()
}

/// A slot's static value: `p.k`, or its first keyframe's `s`.
fn default_of(slot: &Value) -> Option<&Value> {
    let k = slot.get("p")?.get("k")?;
    match k.as_array().and_then(|a| a.first()) {
        Some(first) if first.is_object() => first.get("s"),
        _ => Some(k),
    }
}

fn numbers(v: &Value) -> Option<Vec<f64>> {
    match v {
        Value::Number(n) => Some(vec![n.as_f64()?]),
        Value::Array(a) => a.iter().map(Value::as_f64).collect(),
        _ => None,
    }
}

/// A value other than `v`, of its kind (module docs).
fn other(v: &Value) -> Option<SlotValue> {
    let n = numbers(v)?;
    let finite = |x: f64| if x.is_finite() { x } else { 0.0 };
    Some(match (v.is_number(), n.as_slice()) {
        (true, [x]) => SlotValue::Number(if *x == 0.0 { 50.0 } else { finite(*x) / 2.0 }),
        (false, [x, y]) => SlotValue::Vec2([finite(*x) + 10.0, finite(*y) + 10.0]),
        (false, [r, g, b, ..]) => {
            let inv = |c: f64| 1.0 - finite(c).clamp(0.0, 1.0);
            SlotValue::Colour([inv(*r), inv(*g), inv(*b), 1.0])
        }
        _ => return None,
    })
}

/// The values a check sets for `p`'s slots (module docs), from the template `json`'s `slots`.
/// A `slots` past [`TREE_LIMIT`] or unreadable sets only the image slots (`prepare` refused such
/// a template already).
pub fn check_values(json: &[u8], p: &Prepared) -> BTreeMap<String, SlotValue> {
    let mut out = BTreeMap::new();
    for id in &p.image_slots {
        out.insert(id.clone(), SlotValue::Image(check_picture()));
    }
    let slots = serde_json::from_slice::<Top<'_>>(json)
        .ok()
        .and_then(|t| t.slots)
        .filter(|raw| raw.get().len() <= TREE_LIMIT)
        .and_then(|raw| serde_json::from_str::<Value>(raw.get()).ok());
    let Some(Value::Object(slots)) = slots else {
        return out;
    };
    for id in &p.slots {
        if out.contains_key(id) {
            continue;
        }
        if let Some(v) = slots.get(id).and_then(default_of).and_then(other) {
            out.insert(id.clone(), v);
        }
    }
    out
}

/// The values of `values` (slot ids of `known`) that `template` takes, each set alone, with the
/// template's own values back after. thorvg answers `INVALID_ARGUMENT` for a document whose slots
/// no property of the template uses (or whose value its property cannot take): those are left
/// out, as nothing draws through them. Any other refusal is the error.
pub fn bound_values(
    template: &mut Template,
    values: BTreeMap<String, SlotValue>,
    known: &[String],
) -> Result<BTreeMap<String, SlotValue>, CoreError> {
    let mut bound = BTreeMap::new();
    for (id, v) in values {
        let one = BTreeMap::from([(id, v)]);
        let Some(doc) = slots_json(&one, known)? else {
            continue;
        };
        match template.set_slots(&doc) {
            Ok(()) => bound.extend(one),
            Err(e) if e.details["result"] == fin_thorvg_sys::INVALID_ARGUMENT => {}
            Err(e) => return Err(e),
        }
    }
    template.clear_slots()?;
    Ok(bound)
}
