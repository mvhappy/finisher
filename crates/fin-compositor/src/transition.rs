//! Transitions (spec §5.1 step 8; 6D Decisions 4 and 10, owner decision 2026-11-15): the pro
//! dissolve, the one definition both compositors take.
//!
//! - **The rule.** `below` is the accumulation under the lower of a transition's two layers in
//!   the stack. `A′` is the outgoing layer composited over `below` exactly as it would be with
//!   no transition (its blend mode, opacity, transform, crop and alpha; an adjustment layer is
//!   `below + opacity·(E(below) − below)`), `B′` the incoming one over the same `below`. The
//!   frame is `(1 − s)·A′ + s·B′`, `s` the incoming side's [`weight`] (`s(p)`,
//!   [`crate::placement::ease`]): the weights sum to 1, so opaque clips never dip (Porter–Duff
//!   dissolve-then-over), and the window's ends are `A′` and `B′` bit-exact (the side whose
//!   weight is 0 is not drawn, so no mix runs).
//! - **The space** follows the kind ([`mix`]): `crossfade` mixes display-encoded
//!   premultiplied values, `dissolve` premultiplied linear light (each side's linear colour
//!   weighed by its alpha, re-encoded from the mixed alpha's straight colour;
//!   [`crate::accum::mix_linear`]). An adjustment side's own `opacity` mix stays display-encoded
//!   ([`crate::adjust::mix`]).
//! - **Sides that are not adjacent.** Layers between the two sides are part of both `A′` and
//!   `B′`: while a transition is open each of them is drawn onto both accumulations ([`Onto`]).
//!   So the mix covers the composite from `below` up to the upper side, and nothing above it.
//!   Eval never separates the sides (one track's layers are consecutive and its two items
//!   meet at the cut); this keeps the rule whole for any plan.
//! - **A lone side** (its partner is not in the plan) mixes with `below`: no outgoing side
//!   means `A′ = below`, no incoming side `B′ = below`.
//! - **Which state.** The upper side's state gives the kind, curve and progress (eval gives the
//!   two sides the same).
//! - **A kind this build does not draw** (a pack's `@publisher/name:kind`, or a later
//!   release's bare name; arch D47, #314) is a plain cut at the window's midpoint until 8H
//!   draws it through the stage ABI: [`weight`] is 0 or 1, so no transition opens, and the
//!   walk reports each side it places `LAYER_UNAVAILABLE {reason: notYet, transition,
//!   transitionKind}` (unless the side has a skip of its own; a built-in kind with parameters
//!   draws as the built-in and ignores them).
//! - **Nesting.** A transition whose lower side comes while another is open is not one: its
//!   layers draw as without a transition (eval never nests windows: a track shows at most one
//!   at a time).

use fin_core::TransitionKind;
use fin_core::eval::Layer;

use crate::accum::{mix_encoded, mix_linear};
pub use crate::placement::weight;

#[cfg(not(target_os = "wasi"))]
pub(crate) mod gpu;

/// Which accumulation a layer draws onto.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Onto {
    /// Every one: the frame's when no transition is open; both while one is (a layer between
    /// the two sides, part of `A′` and `B′`).
    All,
    /// The frame's own accumulation, which holds the lower side's composite while open.
    Lower,
    /// The second accumulation, started as a copy of `below`: the upper side's composite.
    Upper,
}

/// Closing a transition: the frame becomes the lower composite mixed with the upper one by
/// `weight` (the upper side's [`weight`]) in `kind`'s space. Only a built-in closes: any other
/// kind is a cut.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Close {
    pub kind: TransitionKind,
    pub weight: f32,
}

/// What the walk does at one layer of the plan.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Step {
    /// Before the layer: open a transition (the second accumulation starts as a copy of the
    /// frame's, `below`).
    pub open: bool,
    /// Where the layer draws; `None` when its side's weight is 0 (its picture is still fetched
    /// and its skips reported, as for a drawn layer).
    pub onto: Option<Onto>,
    /// After the layer: close the open transition.
    pub close: Option<Close>,
}

impl Step {
    const PLAIN: Step = Step {
        open: false,
        onto: Some(Onto::All),
        close: None,
    };
}

/// The steps for `layers`, bottom first (see the module docs).
pub fn schedule(layers: &[Layer]) -> Vec<Step> {
    let n = layers.len();
    let mut steps = vec![Step::PLAIN; n];
    let mut done = vec![false; n];
    // The upper side of the open transition.
    let mut open_until: Option<usize> = None;
    for i in 0..n {
        if open_until.is_some_and(|j| i > j) {
            open_until = None;
        }
        let Some(t) = &layers[i].transition else {
            continue;
        };
        if done[i] {
            continue;
        }
        done[i] = true;
        let same =
            |k: usize| !done[k] && layers[k].transition.as_ref().is_some_and(|u| u.id == t.id);
        if open_until.is_some() {
            // Inside another transition: drawn as without one, the partner too.
            let partners: Vec<usize> = (i + 1..n).filter(|&k| same(k)).collect();
            for k in partners {
                done[k] = true;
            }
            continue;
        }
        let j = (i + 1..n).find(|&k| same(k)).unwrap_or(i);
        done[j] = true;
        let upper = layers[j].transition.as_ref().unwrap_or(t);
        let w = weight(upper);
        if w.is_nan() || w <= 0.0 {
            // `A′` alone: the upper side draws nothing (a lone side: nothing at all).
            steps[j].onto = None;
        } else if w >= 1.0 {
            // `B′` alone: the lower side draws nothing (a lone side: as without a transition).
            if j != i {
                steps[i].onto = None;
            }
        } else if let Some(kind) = upper.kind.builtin() {
            // Only a built-in mixes: any other kind's weight is 0 or 1, a cut ([`weight`]).
            steps[i].open = true;
            if j != i {
                steps[i].onto = Some(Onto::Lower);
            }
            steps[j].onto = Some(Onto::Upper);
            steps[j].close = Some(Close { kind, weight: w });
            open_until = Some(j);
        }
    }
    steps
}

/// The closing mix of one premultiplied texel: `lower + w·(upper − lower)`, display-encoded
/// for `crossfade`, in linear light for `dissolve` (`blend.wgsl`'s `fs_mix` is its GPU twin).
pub fn mix(c: Close, lower: [f32; 4], upper: [f32; 4]) -> [f32; 4] {
    match c.kind {
        TransitionKind::Crossfade => mix_encoded(lower, upper, c.weight),
        TransitionKind::Dissolve => mix_linear(lower, upper, c.weight),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    /// A layer in transition `id` as `role` at `p` (`None`: no transition).
    fn layer(id: Option<(&str, &str)>, p: f64) -> Layer {
        let mut l: Layer = serde_json::from_value(json!({
            "item": "c", "kind": "clip", "track": "V1", "local": "0",
            "transform": { "position": [0, 0], "scale": [1, 1], "rotation": 0,
                           "anchor": [0.5, 0.5] },
            "crop": { "left": 0, "right": 0, "top": 0, "bottom": 0 },
            "opacity": 1.0, "blend": "normal"
        }))
        .unwrap();
        l.transition = id.map(|(id, role)| {
            serde_json::from_value(json!({
                "id": id, "kind": "dissolve", "curve": "linear", "progress": p, "role": role
            }))
            .unwrap()
        });
        l
    }

    fn step(open: bool, onto: Option<Onto>, close: Option<f32>) -> Step {
        Step {
            open,
            onto,
            close: close.map(|weight| Close {
                kind: TransitionKind::Dissolve,
                weight,
            }),
        }
    }

    const ALL: Option<Onto> = Some(Onto::All);

    /// A pair opens at its lower side, the layers between draw onto both, the upper side
    /// closes with its own weight; at the ends the hidden side draws nothing and no
    /// transition opens.
    #[test]
    fn pairs_open_and_close() {
        let pair = |p| {
            schedule(&[
                layer(None, p),
                layer(Some(("t", "out")), p),
                layer(None, p),
                layer(Some(("t", "in")), p),
                layer(None, p),
            ])
        };
        assert_eq!(
            pair(0.25),
            [
                Step::PLAIN,
                step(true, Some(Onto::Lower), None),
                Step::PLAIN,
                step(false, Some(Onto::Upper), Some(0.25)),
                Step::PLAIN,
            ]
        );
        let hidden = |i| {
            (0..5)
                .map(|k| if k == i { None } else { ALL })
                .collect::<Vec<_>>()
        };
        let ontos = |s: Vec<Step>| s.iter().map(|s| s.onto).collect::<Vec<_>>();
        assert_eq!(ontos(pair(0.0)), hidden(3), "A′ alone at 0");
        assert_eq!(ontos(pair(1.0)), hidden(1), "B′ alone at 1");
        assert!(
            pair(0.0)
                .iter()
                .chain(&pair(1.0))
                .all(|s| !s.open && s.close.is_none())
        );
        // The incoming side below the outgoing one: the upper (outgoing) weight is 1 − s.
        let flipped = schedule(&[
            layer(Some(("t", "in")), 0.25),
            layer(Some(("t", "out")), 0.25),
        ]);
        assert_eq!(flipped[1].close.unwrap().weight, 0.75);
    }

    /// A kind this build does not draw (arch D47) is a cut at the midpoint: no transition
    /// opens, the outgoing side shows before it and the incoming one from it.
    #[test]
    fn a_pack_kind_is_a_cut() {
        let pack = |p| {
            let mut ls = [layer(Some(("t", "out")), p), layer(Some(("t", "in")), p)];
            for l in &mut ls {
                l.transition.as_mut().unwrap().kind = "@acme/fx:wipe".parse().unwrap();
            }
            schedule(&ls)
        };
        let ontos = |s: Vec<Step>| s.iter().map(|s| s.onto).collect::<Vec<_>>();
        assert_eq!(ontos(pack(0.25)), [ALL, None]);
        assert_eq!(ontos(pack(0.5)), [None, ALL]);
        assert_eq!(ontos(pack(0.75)), [None, ALL]);
        assert!(
            [0.0, 0.25, 0.5, 0.75]
                .iter()
                .flat_map(|&p| pack(p))
                .all(|s| !s.open && s.close.is_none())
        );
    }

    /// A lone side mixes with `below`; a transition inside an open one draws as without one.
    #[test]
    fn lone_and_nested_sides() {
        let lone = schedule(&[layer(None, 0.4), layer(Some(("t", "out")), 0.4)]);
        assert_eq!(lone[1], step(true, Some(Onto::Upper), Some(0.6)));
        assert_eq!(schedule(&[layer(Some(("t", "in")), 0.0)])[0].onto, None);
        assert_eq!(schedule(&[layer(Some(("t", "in")), 1.0)])[0], Step::PLAIN);
        let nested = schedule(&[
            layer(Some(("t", "out")), 0.5),
            layer(Some(("u", "out")), 0.5),
            layer(Some(("t", "in")), 0.5),
            layer(Some(("u", "in")), 0.5),
        ]);
        assert_eq!(nested[1], Step::PLAIN);
        assert_eq!(nested[3], Step::PLAIN, "its partner after the close too");
        assert_eq!(nested[2].close.unwrap().weight, 0.5);
    }
}
