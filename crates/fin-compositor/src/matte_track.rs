//! Track mattes (arch D47, #314; plan arch-vocabularies Task 7 points 3 and 5): the composite
//! of a track a mask list reads, in the frame space of its timeline instance.
//!
//! - **What:** the plan's `mattes[track]` (the frame's `FramePlan.mattes`, a nested instance's
//!   `NestedPlan.mattes`) drawn over transparent at the instance's frame and accumulation size,
//!   with their own effects and masks, by the same walk as any layers (a hidden track's too:
//!   eval puts it there whether or not it is shown).
//! - **When:** as the walk enters an instance (the frame, or a nested group it draws), before
//!   its first layer, each composite of the instance once, a track after the tracks its own
//!   layers read ([`order`]); it is kept for the frame. Two layers of one instance reading a
//!   track share its composite; two instances never do ([`MatteKey`]).
//! - **Read:** by the mask's coverage pass ([`crate::stages::mask_shape`]): each texel of the
//!   masked picture through the layer's placement to the composite's px, bilinear, transparent
//!   outside, its alpha or its premultiplied linear Rec. 709 luma.
//! - **Limits:** at most [`MAX_MATTE_TRACKS`] composites a frame (a track in two instances is
//!   two); past it, or past the frame's memory cap (each composite and its pair are charged
//!   for the frame), the mask reading one is left out with `MEDIA_LIMIT {limit: matteTracks}`
//!   (`gpuMemory`). What a composite's layers leave out is reported on each layer it masks,
//!   naming the mask, the track and the source layer.

use std::collections::BTreeMap;

use fin_core::eval::{Layer, MaskSourcePlan};

use crate::stages::mask_combine::MAX_MASKS;

/// The most track matte composites one frame makes.
pub const MAX_MATTE_TRACKS: usize = 4;

/// A track matte's composite: the timeline instance it belongs to (the walk numbers them in
/// walk order: the frame 0, each nested group it enters the next) and the track.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct MatteKey {
    pub instance: u32,
    pub track: String,
}

/// The tracks a layer's mask list reads: none past [`MAX_MASKS`], where the list is not
/// folded.
pub(crate) fn reads(l: &Layer) -> impl Iterator<Item = &str> {
    let folded = if l.masks.len() > MAX_MASKS {
        &[][..]
    } else {
        &l.masks[..]
    };
    folded.iter().filter_map(|e| match &e.source {
        MaskSourcePlan::Track { track, .. } => Some(track.as_str()),
        _ => None,
    })
}

/// The tracks of `mattes` that `layers` read, directly or through a matte track's layers, in
/// the order their composites are made: each after the tracks its layers read (depth first,
/// in track order; a track on a cycle, which eval refuses, is made once, before the track
/// that closes it). A track no folded list reads is not made.
pub(crate) fn order<'a>(
    mattes: &'a BTreeMap<String, Vec<Layer>>,
    layers: &[Layer],
) -> Vec<&'a str> {
    fn visit<'a>(
        t: &'a str,
        mattes: &'a BTreeMap<String, Vec<Layer>>,
        seen: &mut Vec<&'a str>,
        out: &mut Vec<&'a str>,
    ) {
        if seen.contains(&t) {
            return;
        }
        seen.push(t);
        let Some((key, layers)) = mattes.get_key_value(t) else {
            return;
        };
        for l in layers {
            for r in reads(l) {
                visit(r, mattes, seen, out);
            }
        }
        out.push(key.as_str());
    }
    let read: std::collections::BTreeSet<&str> = layers.iter().flat_map(reads).collect();
    let (mut seen, mut out) = (Vec::new(), Vec::new());
    for t in mattes.keys().filter(|t| read.contains(t.as_str())) {
        visit(t, mattes, &mut seen, &mut out);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn layer(track: &str, reads: &[&str]) -> Layer {
        let masks: Vec<_> = reads
            .iter()
            .enumerate()
            .map(|(i, t)| {
                json!({ "id": format!("mk{i}"), "mode": "intersect", "feather": 0, "choke": 0,
                        "invert": false, "source": { "kind": "track", "track": t, "channel": "alpha" } })
            })
            .collect();
        serde_json::from_value(json!({
            "item": "i1", "kind": "image", "track": track, "local": "0",
            "transform": { "position": [0, 0], "scale": [1, 1], "rotation": 0, "anchor": [0.5, 0.5] },
            "crop": { "left": 0, "right": 0, "top": 0, "bottom": 0 },
            "opacity": 1, "blend": "normal", "masks": masks
        }))
        .unwrap()
    }

    /// A track's composite is made after those its layers read.
    #[test]
    fn order_puts_what_a_track_reads_first() {
        let mattes = BTreeMap::from([
            ("A".to_string(), vec![layer("A", &["C"])]),
            ("B".to_string(), vec![layer("B", &[])]),
            ("C".to_string(), vec![layer("C", &["B"])]),
        ]);
        let all = [layer("V1", &["A", "B", "C"])];
        assert_eq!(order(&mattes, &all), ["B", "C", "A"]);
        let cycle = BTreeMap::from([
            ("A".to_string(), vec![layer("A", &["B"])]),
            ("B".to_string(), vec![layer("B", &["A"])]),
        ]);
        assert_eq!(order(&cycle, &[layer("V1", &["A", "B"])]), ["B", "A"]);
        // Only what the layers read, and what that reads.
        assert_eq!(order(&mattes, &[layer("V1", &["C"])]), ["B", "C"]);
        assert!(order(&mattes, &[]).is_empty());
    }

    /// #314 review: finisherd's export preflight declares the limits as literals; they are the
    /// compositor's.
    #[test]
    fn preflight_limits_match_finisherd() {
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../apps/finisherd/src/media/preflight.ts");
        let text = std::fs::read_to_string(path).unwrap();
        let export = |name: &str| -> usize {
            let prefix = format!("export const {name} = ");
            let line = text
                .lines()
                .find_map(|l| l.strip_prefix(prefix.as_str()))
                .unwrap_or_else(|| panic!("preflight.ts exports {name}"));
            line.trim_end_matches(';').parse().unwrap()
        };
        assert_eq!(export("MAX_MASKS"), MAX_MASKS);
        assert_eq!(export("MAX_MATTE_TRACKS"), MAX_MATTE_TRACKS);
    }
}
