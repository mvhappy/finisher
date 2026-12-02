//! `eval_audio` of nested items (audit RENDER-1): a nested item's own gain, pan, fades and
//! transition sides shape the audio it sounds, composed exactly onto its contents' curves.
//!
//! The plan is read here as the mixer reads it (`fin-audio/src/mix/curves.rs`): a segment's
//! value at progress `x` is `lerp(v0, v1, ease(lerp(u0, u1, x)))` plus each of its `add`
//! terms read the same way, and its shapes multiply the amplitude. The terms are read from
//! the plan's JSON, the wire form the mixer and the hashes see.

use crate::eval_common;

use eval_common::*;
use fin_core::eval::{AudioItem, AudioPlan, ShapeKind, bezier_y, eval_audio};
use fin_core::{Curve, Interp, Item, ItemBody, Project, Rational, Timeline, TrackKind};
use serde::Deserialize;

const EASE: Interp = Interp::Bezier {
    x1: 0.42,
    y1: 0.0,
    x2: 0.58,
    y2: 1.0,
};

fn plan(p: &Project, from: &str, to: &str) -> AudioPlan {
    eval_audio(p, "tl1", r(from), r(to)).unwrap()
}

fn nested(id: &str, start: Rational, duration: Rational, tl: &str, source_in: Rational) -> Item {
    let body = ItemBody::Nested {
        timeline: tl.into(),
        source_in,
    };
    Item::new(id, start, duration, body)
}

/// Timeline `id` with one audio track (gain `track_gain`) holding `clip`.
fn leaf(id: &str, clip: Item, track_gain: f64) -> Timeline {
    let mut t = track("t9", TrackKind::Audio, vec![clip]);
    t.gain = track_gain;
    timeline(id, vec![t])
}

/// Timeline `id` with one video track (gain `track_gain`) holding `items`.
fn outer(id: &str, items: Vec<Item>, track_gain: f64) -> Timeline {
    let mut t = track("t1", TrackKind::Video, items);
    t.gain = track_gain;
    timeline(id, vec![t])
}

fn long_clip() -> Item {
    clip("c9", secs(0), secs(0), secs(30))
}

fn ease(interp: &Interp, u: f64) -> f64 {
    match *interp {
        Interp::Hold => 0.0,
        Interp::Linear => u,
        Interp::Bezier { x1, y1, x2, y2 } => bezier_y([x1, y1, x2, y2], u),
    }
}

fn lerp(a: f64, b: f64, e: f64) -> f64 {
    if a == b { a } else { (1.0 - e) * a + e * b }
}

fn read(v: [f64; 2], interp: &Interp, u: [f64; 2], x: f64) -> f64 {
    lerp(v[0], v[1], ease(interp, lerp(u[0], u[1], x)))
}

#[derive(Debug, Deserialize)]
struct Term {
    v: [f64; 2],
    interp: Interp,
    u: [f64; 2],
}

/// A segment's `add` terms, from its JSON.
fn terms(seg: &impl serde::Serialize) -> Vec<Term> {
    let json = serde_json::to_value(seg).unwrap();
    json.get("add")
        .map(|a| serde_json::from_value(a.clone()).unwrap())
        .unwrap_or_default()
}

/// The segment holding `t` and the progress of `t` through it.
fn at<T>(segs: &[T], span: impl Fn(&T) -> (Rational, Rational), t: f64) -> (&T, f64) {
    let s = segs
        .iter()
        .find(|s| {
            let (a, b) = span(s);
            a.to_f64() <= t && t < b.to_f64()
        })
        .unwrap_or_else(|| panic!("no segment holds {t}"));
    let (a, b) = span(s);
    (s, (t - a.to_f64()) / (b.to_f64() - a.to_f64()))
}

/// The plan's dB at `t`.
fn db_at(item: &AudioItem, t: f64) -> f64 {
    let (s, x) = at(&item.gain, |s| (s.from, s.to), t);
    let add: f64 = terms(s).iter().map(|a| read(a.v, &a.interp, a.u, x)).sum();
    read(s.db, &s.interp, s.u, x) + add
}

/// The product of the shapes' amplitude factors at `t`.
fn shape_at(item: &AudioItem, t: f64) -> f64 {
    let (s, x) = at(&item.gain, |s| (s.from, s.to), t);
    s.shapes
        .iter()
        .map(|sh| {
            let p = lerp(sh.p[0], sh.p[1], x).clamp(0.0, 1.0);
            let arg = match sh.kind {
                ShapeKind::FadeIn | ShapeKind::CrossIn => p,
                ShapeKind::FadeOut | ShapeKind::CrossOut => 1.0 - p,
            };
            match sh.curve {
                Curve::Linear => arg,
                Curve::EqualPower => arg.sqrt(),
            }
        })
        .product()
}

/// The plan's pan at `t`, before the mixer's clamp.
fn pan_at(item: &AudioItem, t: f64) -> f64 {
    let (s, x) = at(&item.pan, |s| (s.from, s.to), t);
    let add: f64 = terms(s).iter().map(|a| read(a.v, &a.interp, a.u, x)).sum();
    read(s.pan, &s.interp, s.u, x) + add
}

/// `n` evenly spaced times in `[a, b)`.
fn times(a: f64, b: f64, n: usize) -> impl Iterator<Item = f64> {
    (0..n).map(move |k| a + (b - a) * k as f64 / n as f64)
}

fn edges(item: &AudioItem) -> Vec<Rational> {
    let mut v: Vec<Rational> = item.gain.iter().map(|s| s.from).collect();
    v.extend(item.gain.last().map(|s| s.to));
    v
}

fn close(a: f64, b: f64, what: &str) {
    assert!((a - b).abs() < 1e-9, "{what}: {a} vs {b}");
}

/// A nested item's constant gain adds to its contents' (and the track gains), folded into the
/// segment's own dB: no term, and the JSON keeps its old shape.
#[test]
fn nested_item_constant_gain_adds() {
    let c9 = with_audio(long_clip(), -3.0, 0.0, secs(0), secs(0));
    let n1 = with_audio(
        nested("n1", secs(2), secs(5), "tl2", secs(3)),
        -4.0,
        0.0,
        secs(0),
        secs(0),
    );
    let p = project_with(vec![outer("tl1", vec![n1], -2.0), leaf("tl2", c9, -1.0)]);
    let items = plan(&p, "0", "20").items;
    assert_eq!(items.len(), 1, "{items:?}");
    let x = &items[0];
    assert_eq!(edges(x), [secs(2), secs(7)]);
    assert_eq!(x.gain[0].db, [-10.0, -10.0]);
    let json = serde_json::to_value(&x.gain[0]).unwrap();
    assert!(json.get("add").is_none(), "{json}");
}

/// Keyframed gain on both the nested item and its content: the segments break at the nested
/// item's keyframes and the sum is exact (bézier and linear spans, each with its own `u`).
#[test]
fn nested_item_keyframed_gain_composes_exactly() {
    let c9 = keyed(
        long_clip(),
        "audio.gain",
        vec![
            kf(secs(0), num(-6.0), Interp::Linear),
            kf(secs(10), num(0.0), Interp::Hold),
        ],
    );
    let n1 = keyed(
        nested("n1", secs(2), secs(8), "tl2", secs(0)),
        "audio.gain",
        vec![
            kf(secs(1), num(-12.0), EASE),
            kf(secs(5), num(0.0), Interp::Hold),
        ],
    );
    let p = project_with(vec![outer("tl1", vec![n1], -2.0), leaf("tl2", c9, 0.0)]);
    let x = &plan(&p, "0", "20").items[0];
    assert_eq!(edges(x), [secs(2), secs(3), secs(7), secs(10)]);
    assert!(x.gain.iter().any(|s| !terms(s).is_empty()), "{:?}", x.gain);
    let inner = |ti: f64| -6.0 + 0.6 * ti;
    let outer_db = |t: f64| match t {
        t if t < 3.0 => -12.0,
        t if t < 7.0 => -12.0 + 12.0 * bezier_y([0.42, 0.0, 0.58, 1.0], (t - 3.0) / 4.0),
        _ => 0.0,
    };
    for t in times(2.0, 10.0, 160) {
        close(
            db_at(x, t),
            inner(t - 2.0) - 2.0 + outer_db(t),
            &format!("dB at {t}"),
        );
    }
}

/// A nested item's pan adds to its contents' pan (the mixer clamps the sum to [−1, 1]); a
/// constant one is folded, a keyframed one is a term.
#[test]
fn nested_item_pan_adds() {
    let c9 = with_audio(long_clip(), 0.0, 0.5, secs(0), secs(0));
    let n1 = with_audio(
        nested("n1", secs(0), secs(4), "tl2", secs(0)),
        0.0,
        0.75,
        secs(0),
        secs(0),
    );
    let p = project_with(vec![outer("tl1", vec![n1], 0.0), leaf("tl2", c9, 0.0)]);
    let x = &plan(&p, "0", "4").items[0];
    assert_eq!(x.pan.len(), 1);
    assert_eq!(x.pan[0].pan, [1.25, 1.25]);
    assert!(terms(&x.pan[0]).is_empty());

    let c9 = keyed(
        long_clip(),
        "audio.pan",
        vec![
            kf(secs(0), num(-0.5), Interp::Linear),
            kf(secs(10), num(0.5), Interp::Hold),
        ],
    );
    let n1 = keyed(
        nested("n1", secs(2), secs(8), "tl2", secs(0)),
        "audio.pan",
        vec![
            kf(secs(0), num(0.25), EASE),
            kf(secs(4), num(-0.25), Interp::Hold),
        ],
    );
    let p = project_with(vec![outer("tl1", vec![n1], 0.0), leaf("tl2", c9, 0.0)]);
    let x = &plan(&p, "0", "20").items[0];
    let breaks: Vec<Rational> = x.pan.iter().map(|s| s.from).collect();
    assert!(breaks.contains(&secs(6)), "{breaks:?}");
    let inner = |ti: f64| -0.5 + 0.1 * ti;
    let outer_pan = |t: f64| match t {
        t if t < 6.0 => 0.25 - 0.5 * bezier_y([0.42, 0.0, 0.58, 1.0], (t - 2.0) / 4.0),
        _ => -0.25,
    };
    for t in times(2.0, 10.0, 160) {
        close(
            pan_at(x, t),
            inner(t - 2.0) + outer_pan(t),
            &format!("pan at {t}"),
        );
    }
}

/// A nested item's fades shape its contents, after their own shapes, and the segments break at
/// the windows' edges with the progress remapped.
#[test]
fn nested_item_fades_shape_its_contents() {
    let c9 = with_audio(long_clip(), 0.0, 0.0, r("1/2"), secs(0));
    let n1 = with_audio(
        nested("n1", secs(2), secs(6), "tl2", secs(0)),
        0.0,
        0.0,
        secs(1),
        secs(2),
    );
    let p = project_with(vec![outer("tl1", vec![n1], 0.0), leaf("tl2", c9, 0.0)]);
    let x = &plan(&p, "0", "20").items[0];
    assert_eq!(edges(x), ["2", "5/2", "3", "6", "8"].map(r));
    let shapes: Vec<Vec<(ShapeKind, [f64; 2])>> = x
        .gain
        .iter()
        .map(|s| s.shapes.iter().map(|sh| (sh.kind, sh.p)).collect())
        .collect();
    assert_eq!(
        shapes,
        [
            vec![
                (ShapeKind::FadeIn, [0.0, 1.0]),
                (ShapeKind::FadeIn, [0.0, 0.5])
            ],
            vec![(ShapeKind::FadeIn, [0.5, 1.0])],
            vec![],
            vec![(ShapeKind::FadeOut, [0.0, 1.0])],
        ]
    );
    // The amplitude: the inner fade over [2, 5/2) times the outer one over [2, 3), and the
    // outer fade-out over [6, 8).
    for t in times(2.0, 8.0, 120) {
        let inner = ((t - 2.0) / 0.5).min(1.0);
        let fade_in = (t - 2.0).min(1.0);
        let fade_out = ((8.0 - t) / 2.0).min(1.0);
        close(
            shape_at(x, t),
            inner * fade_in * fade_out,
            &format!("shape at {t}"),
        );
    }
}

/// Two nested items under a crossfade: each side is shaped over the window, so the two never
/// sound at unity together (+6 dB) and the outgoing side reaches silence where it ends (no
/// hard cut).
#[test]
fn nested_crossfade_shapes_both_sides() {
    for curve in [Curve::Linear, Curve::EqualPower] {
        let mut v = track(
            "t1",
            TrackKind::Video,
            vec![
                nested("n1", secs(0), secs(4), "tl2", secs(0)),
                nested("n2", secs(4), secs(4), "tl2", secs(10)),
            ],
        );
        v.transitions
            .push(crossfade("tr1", "n1", "n2", secs(2), curve));
        let p = project_with(vec![
            timeline("tl1", vec![v]),
            leaf("tl2", long_clip(), 0.0),
        ]);
        let items = plan(&p, "0", "8").items;
        assert_eq!(items.len(), 2, "{items:?}");
        let (a, b) = (&items[0], &items[1]);
        assert_eq!((a.via[0].as_str(), b.via[0].as_str()), ("n1", "n2"));
        assert_eq!(
            (a.from, a.to, b.from, b.to),
            (secs(0), secs(5), secs(3), secs(8))
        );
        let side = |x: &AudioItem, t: f64| {
            if x.from.to_f64() <= t && t < x.to.to_f64() {
                shape_at(x, t)
            } else {
                0.0
            }
        };
        for t in times(0.0, 8.0, 320) {
            let (fa, fb) = (side(a, t), side(b, t));
            let sum = match curve {
                Curve::Linear => fa + fb,
                Curve::EqualPower => fa * fa + fb * fb,
            };
            close(sum, 1.0, &format!("{curve:?} at {t}"));
        }
        // At the cut neither side is at unity; just before n1 ends it is all but silent.
        assert!(side(a, 4.0) < 0.75 && side(b, 4.0) < 0.75);
        assert!(side(a, 5.0 - 1e-6) < 1e-3);
        assert!(side(b, 3.0) < 1e-12);
        assert!(db_at(a, 4.0) == 0.0 && db_at(b, 4.0) == 0.0);
    }
}

/// Arch D47 review: under a transition of a kind this build does not draw (a pack's, or another
/// bare name) the picture cuts, so the nested items' audio cuts too: each side sounds to the
/// cut exactly, unshaped, instead of crossfading over the window.
#[test]
fn nested_audio_cuts_under_a_pack_transition() {
    for kind in ["@acme/fx:wipe", "swirl"] {
        let mut v = track(
            "t1",
            TrackKind::Video,
            vec![
                nested("n1", secs(0), secs(4), "tl2", secs(0)),
                nested("n2", secs(4), secs(4), "tl2", secs(10)),
            ],
        );
        let mut t = crossfade("tr1", "n1", "n2", secs(2), Curve::Linear);
        t.kind = fin_core::TransitionKindName::parse(kind).unwrap();
        v.transitions.push(t);
        let p = project_with(vec![
            timeline("tl1", vec![v]),
            leaf("tl2", long_clip(), 0.0),
        ]);
        let items = plan(&p, "0", "8").items;
        assert_eq!(items.len(), 2, "{kind}: {items:?}");
        let (a, b) = (&items[0], &items[1]);
        assert_eq!(
            (a.from, a.to, b.from, b.to),
            (secs(0), secs(4), secs(4), secs(8)),
            "{kind}"
        );
        for t in times(0.0, 8.0, 320) {
            let x = if t < 4.0 { a } else { b };
            close(shape_at(x, t), 1.0, &format!("{kind} at {t}"));
        }
    }
}

/// Nested in nested: each level's gain composes (three keyframed curves exactly summed) and the
/// outer level's fade shapes the innermost clip.
#[test]
fn nested_in_nested_gain_composes() {
    let c9 = keyed(
        with_audio(long_clip(), 0.0, 0.0, secs(0), secs(0)),
        "audio.gain",
        vec![
            kf(secs(0), num(-6.0), Interp::Linear),
            kf(secs(10), num(0.0), Interp::Hold),
        ],
    );
    let m1 = keyed(
        nested("m1", secs(0), secs(20), "tl3", secs(0)),
        "audio.gain",
        vec![
            kf(secs(1), num(0.0), EASE),
            kf(secs(5), num(-8.0), Interp::Hold),
        ],
    );
    let n1 = keyed(
        with_audio(
            nested("n1", secs(1), secs(8), "tl2", secs(0)),
            0.0,
            0.0,
            secs(2),
            secs(0),
        ),
        "audio.gain",
        vec![
            kf(secs(0), num(-12.0), Interp::Linear),
            kf(secs(6), num(0.0), Interp::Hold),
        ],
    );
    let p = project_with(vec![
        outer("tl1", vec![n1], -2.0),
        outer("tl2", vec![m1], -0.5),
        leaf("tl3", c9, -1.0),
    ]);
    let items = plan(&p, "0", "20").items;
    assert_eq!(items.len(), 1, "{items:?}");
    let x = &items[0];
    assert_eq!(x.via, ["n1", "m1"]);
    assert_eq!((x.from, x.to), (secs(1), secs(9)));
    let leaf_db = |ti: f64| -6.0 + 0.6 * ti;
    let m1_db = |ti: f64| match ti {
        ti if ti < 1.0 => 0.0,
        ti if ti < 5.0 => -8.0 * bezier_y([0.42, 0.0, 0.58, 1.0], (ti - 1.0) / 4.0),
        _ => -8.0,
    };
    let n1_db = |t: f64| match t {
        t if t < 7.0 => -12.0 + 2.0 * (t - 1.0),
        _ => 0.0,
    };
    for t in times(1.0, 9.0, 160) {
        let ti = t - 1.0;
        let want = leaf_db(ti) - 1.0 + m1_db(ti) - 0.5 + n1_db(t) - 2.0;
        close(db_at(x, t), want, &format!("dB at {t}"));
        close(
            shape_at(x, t),
            ((t - 1.0) / 2.0).min(1.0),
            &format!("shape at {t}"),
        );
    }
}

/// Review follow-up: fade offsets, a nonzero `sourceIn` and a range that starts inside the
/// item (and inside its fade-in window) together. The outer fade-in window is placed 1 s before
/// the item, so it is half done where the item starts; the fade-out window ends 1 s past it, so
/// the item ends at half level. A range starting at 5/2 reads the same values as the full one.
#[test]
fn nested_fade_offsets_source_in_and_mid_item_range() {
    let c9 = with_audio(long_clip(), -3.0, 0.0, secs(0), secs(0));
    let mut n1 = with_audio(
        nested("n1", secs(2), secs(6), "tl2", secs(3)),
        -2.0,
        0.0,
        secs(2),
        secs(2),
    );
    let a = n1.common.audio.as_mut().unwrap();
    a.fade_in_offset = secs(1);
    a.fade_out_offset = secs(1);
    let p = project_with(vec![outer("tl1", vec![n1], 0.0), leaf("tl2", c9, 0.0)]);
    let full = plan(&p, "0", "20");
    let part = plan(&p, "5/2", "20");
    let (f, x) = (&full.items[0], &part.items[0]);
    assert_eq!((f.from, f.to, f.source_from), (secs(2), secs(8), secs(3)));
    assert_eq!((x.from, x.to, x.source_from), (r("5/2"), secs(8), r("7/2")));
    // The range keeps the full plan's pieces, the first from the nested item's start (audit
    // RENDER-9).
    assert_eq!(edges(x), ["2", "3", "7", "8"].map(r));
    assert_eq!(x.gain, f.gain);
    for t in times(2.5, 8.0, 110) {
        let fade_in = ((t - 1.0) / 2.0).min(1.0);
        let fade_out = if t < 7.0 { 1.0 } else { 1.0 - (t - 7.0) / 2.0 };
        close(shape_at(x, t), fade_in * fade_out, &format!("shape at {t}"));
        close(
            shape_at(x, t),
            shape_at(f, t),
            &format!("full vs part shape at {t}"),
        );
        close(db_at(x, t), -5.0, &format!("dB at {t}"));
    }
    close(shape_at(f, 2.0), 0.5, "half done at the item's start");
}
