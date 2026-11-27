//! The mask list ops of the 4C generator (schema 12, arch D47, #314), kept apart for the file
//! size limit: `mask.add` (a shape or a track matte), `mask.update`, `mask.move`, `mask.drop`.

use fin_core::Op;
use serde_json::{Value, json};

use super::{TRACKS, World};

/// A source: a rectangle, an ellipse, or the matte of track `x` (refused on its own track, an
/// audio or caption track, or in a cycle: such an op does not apply and is skipped).
fn source(x: usize) -> Value {
    match x % 4 {
        0 => json!({ "kind": "shape", "shape": "rect", "center": [0.5, 0.5], "size": [0.5, 0.5],
                     "radius": 0.25 }),
        1 => json!({ "kind": "shape", "shape": "ellipse", "center": [0.25, 0.75],
                     "size": [1.0, 0.5], "rotation": 30.0 }),
        _ => json!({ "kind": "track", "track": TRACKS[(x / 4) % 4], "channel": "luma" }),
    }
}

/// Two entries on `item` (a rectangle, then an ellipse in `subtract` mode) and keyframes on
/// the first's centre, for the base with effects.
pub(super) fn base_masks(item: &str) -> Vec<Op> {
    let key = |at: i64, x: f64| {
        json!({ "op": "keyframe.set", "item": item, "path": "masks.$mk.center",
                "at": super::frames(at), "value": [x, 0.5], "interp": { "type": "linear" } })
    };
    [
        json!({ "op": "mask.add", "item": item, "id": "$mk", "mask": { "source": source(0) } }),
        json!({ "op": "mask.add", "item": item, "id": "$mk2",
                "mask": { "source": source(1), "mode": "subtract" } }),
        key(0, 0.25),
        key(6, 0.75),
    ]
    .into_iter()
    .map(|v| serde_json::from_value(v).unwrap())
    .collect()
}

impl World {
    /// On item `k` of track `t`: `what` 0 adds an entry (source `x`), 1 updates entry `x`, 2
    /// moves it, 3 drops it.
    pub(super) fn mask_op(&mut self, t: usize, k: usize, what: u8, x: usize) -> Option<Op> {
        // An edit of an entry is on an item that has one.
        let it = if what == 0 {
            self.item(t, k)?
        } else {
            let all = self.all_items();
            let masked: Vec<_> = all.iter().filter(|i| !i.common.masks.is_empty()).collect();
            (**masked.get((t + k) % masked.len().max(1))?).clone()
        };
        let item = self.key(&it.id);
        let masks = &it.common.masks;
        let entry = || (!masks.is_empty()).then(|| masks[x % masks.len()].id.clone());
        let mode = ["add", "subtract"][x % 2];
        let v = match what {
            0 => json!({ "op": "mask.add", "item": item, "id": self.name("mk"),
                         "mask": { "source": source(x), "mode": mode } }),
            1 => json!({ "op": "mask.update", "item": item, "mask": self.key(&entry()?),
                         "source": source(x + 1) }),
            2 => json!({ "op": "mask.move", "item": item, "mask": self.key(&entry()?),
                         "to": (x + 1) % masks.len() }),
            _ => json!({ "op": "mask.drop", "item": item, "mask": self.key(&entry()?) }),
        };
        serde_json::from_value(v).ok()
    }
}
