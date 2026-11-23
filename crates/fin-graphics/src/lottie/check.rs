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
//! Only the slots the template **binds** are set ([`bound_values`] over `Prepared::bound`): those
//! a property's or an image asset's `sid` under its `layers` or `assets` names, where thorvg's
//! parser registers a slot (`sids` module docs; a property of something thorvg skips unparsed,
//! such as a Twist, still counts, and is refused alone but dropped beside a registered slot, so
//! `media.templateCheck` sets each bound value alone before it sets them all, and such a
//! template fails the check, never first a look of that slot alone: #239). thorvg takes no
//! slot document that names only slots nothing binds (it answers `INVALID_ARGUMENT`), so a
//! declared slot nothing binds would refuse a template that draws. Deciding "bound" from the
//! template itself, never from thorvg's answer, keeps that answer meaningful: the one document of
//! bound slots thorvg refuses is the template's `TEMPLATE_INVALID {reason: slots}` (thorvg also
//! answers `INVALID_ARGUMENT` for slot JSON it cannot read, a NUL, a template with no slots, or
//! an image slot no asset parses from, any of which would be a fault of ours). thorvg 1.1.3
//! refuses no value for its type (a value is read as the property's type); a slot on a property
//! it has no slot parser for (an `Integer`, or a `Scalar3` such as a 3D layer's orientation
//! `ks.or`) crashes it when applied, which the check's throwaway worker turns into
//! `TEMPLATE_INVALID {reason: crashed}`.

use std::collections::{BTreeMap, BTreeSet};

use fin_media::Size;
use serde::Deserialize;
use serde_json::Value;
use serde_json::value::RawValue;

use super::prepare::{Prepared, TREE_LIMIT};
use super::slots::{SlotImage, SlotValue, TextImage};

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
    // A number is bare or a one-number array (`fin_probe`'s `value_kind`), a keyframe's `s` too.
    Some(match (v.is_number(), n.as_slice()) {
        (_, [x]) => SlotValue::Number(if *x == 0.0 { 50.0 } else { finite(*x) / 2.0 }),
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

/// The values of `values` whose slot `bound` holds (`Prepared::bound`): the only ones thorvg
/// applies, so the only ones set (module docs). A filter: no thorvg call.
pub fn bound_values(
    values: BTreeMap<String, SlotValue>,
    bound: &BTreeSet<String>,
) -> BTreeMap<String, SlotValue> {
    values
        .into_iter()
        .filter(|(id, _)| bound.contains(id))
        .collect()
}
