//! The mixer on nested items' composed curves (audit RENDER-1): a segment's `add` terms are
//! summed onto its value (dB for gain, pan before the clamp), and two nested items under a
//! crossfade play at a continuous level, never both at unity.

use std::collections::BTreeMap;

use fin_audio::channels::Canonical;
use fin_audio::{Mixer, PcmSource, SourceLayout, Stereo};
use fin_core::eval::{AudioItem, AudioPlan, CurveTerm, GainSegment, PanSegment, eval_audio};
use fin_core::{CoreError, Interp, Rational, upcast_snapshot};
use serde_json::json;

fn s(n: i64) -> Rational {
    Rational::from_int(n)
}

/// A source of constant frames, mono or stereo, any length.
struct Const(SourceLayout, f32);

impl PcmSource for Const {
    fn layout(&self) -> SourceLayout {
        self.0
    }

    fn read(&mut self, _at: i64, frames: usize, out: &mut Canonical) -> Result<(), CoreError> {
        *out = match self.0 {
            SourceLayout::Mono => Canonical::Mono(vec![self.1; frames]),
            SourceLayout::Stereo => Canonical::Stereo(Stereo {
                l: vec![self.1; frames],
                r: vec![self.1; frames],
            }),
        };
        Ok(())
    }
}

fn render(p: &AudioPlan, layout: SourceLayout, frames: usize) -> Stereo {
    let mut src: BTreeMap<String, Box<dyn PcmSource>> = BTreeMap::new();
    src.insert("a".into(), Box::new(Const(layout, 1.0)));
    let mut m = Mixer::new(p, src).unwrap();
    let mut out = Stereo::default();
    let mut done = 0;
    while done < frames {
        let n = 1_000.min(frames - done);
        let mut b = Stereo::silence(n);
        m.render(&mut b).unwrap();
        out.l.extend_from_slice(&b.l);
        out.r.extend_from_slice(&b.r);
        done += n;
    }
    out
}

fn linear(v: [f64; 2]) -> CurveTerm {
    CurveTerm {
        v,
        interp: Interp::Linear,
        u: [0.0, 1.0],
    }
}

/// One item over `[0, 1)` s with the given gain and pan segment.
fn one(gain: GainSegment, pan: PanSegment) -> AudioPlan {
    AudioPlan {
        timeline: "tl1".into(),
        from: s(0),
        to: s(1),
        items: vec![AudioItem {
            item: "i1".into(),
            track: "t1".into(),
            via: vec![],
            asset: "a".into(),
            from: s(0),
            to: s(1),
            source_from: s(0),
            speed: s(1),
            gain: vec![gain],
            pan: vec![pan],
            effects: vec![],
            pre_roll: None,
        }],
    }
}

fn gain(db: [f64; 2], add: Vec<CurveTerm>) -> GainSegment {
    GainSegment {
        from: s(0),
        to: s(1),
        db,
        interp: Interp::Linear,
        u: [0.0, 1.0],
        shapes: vec![],
        add,
    }
}

fn pan(p: [f64; 2], add: Vec<CurveTerm>) -> PanSegment {
    PanSegment {
        from: s(0),
        to: s(1),
        pan: p,
        interp: Interp::Linear,
        u: [0.0, 1.0],
        add,
    }
}

fn close(a: &[f32], b: &[f32], tol: f32, what: &str) {
    assert_eq!(a.len(), b.len());
    for (n, (x, y)) in a.iter().zip(b).enumerate() {
        assert!((x - y).abs() <= tol, "{what}: sample {n}: {x} vs {y}");
    }
}

/// `[-6, 0]` dB plus a `[-12, 0]` term plays as `[-18, 0]` dB.
#[test]
fn added_gain_term_reads_as_its_sum() {
    let centre = pan([0.0, 0.0], vec![]);
    let split = one(
        gain([-6.0, 0.0], vec![linear([-12.0, 0.0])]),
        centre.clone(),
    );
    let merged = one(gain([-18.0, 0.0], vec![]), centre);
    let (a, b) = (
        render(&split, SourceLayout::Stereo, 48_000),
        render(&merged, SourceLayout::Stereo, 48_000),
    );
    close(&a.l, &b.l, 1e-6, "L");
    close(&a.r, &b.r, 1e-6, "R");
    assert!(a.l[0] < 0.13 && a.l[47_999] > 0.99);
}

/// The pan sum is clamped once: `0.5 + [0.25, 0.75]` plays as `[0.75, 1.25]`, hard right past
/// the middle (mono, constant power).
#[test]
fn added_pan_term_sums_then_clamps() {
    let flat = gain([0.0, 0.0], vec![]);
    let split = one(flat.clone(), pan([0.5, 0.5], vec![linear([0.25, 0.75])]));
    let merged = one(flat, pan([0.75, 1.25], vec![]));
    let (a, b) = (
        render(&split, SourceLayout::Mono, 48_000),
        render(&merged, SourceLayout::Mono, 48_000),
    );
    close(&a.l, &b.l, 1e-6, "L");
    close(&a.r, &b.r, 1e-6, "R");
    assert!(a.l[30_000..].iter().all(|&l| l.abs() < 1e-6));
}

/// Review follow-up: eased `add` terms over partial `u` ranges read exactly as the segment's
/// own curve does. A flat segment plus a Bézier `[-12, 0]` term over `u = [1/4, 3/4]` and a
/// constant `-6` term plays as a Bézier `[-18, -6]` segment over the same `u`.
#[test]
fn eased_partial_add_terms_read_as_the_segment_curve() {
    let ease = Interp::Bezier {
        x1: 0.42,
        y1: 0.0,
        x2: 0.58,
        y2: 1.0,
    };
    let centre = pan([0.0, 0.0], vec![]);
    let eased = CurveTerm {
        v: [-12.0, 0.0],
        interp: ease,
        u: [0.25, 0.75],
    };
    let split = one(
        gain([0.0, 0.0], vec![eased, linear([-6.0, -6.0])]),
        centre.clone(),
    );
    let mut own = gain([-18.0, -6.0], vec![]);
    own.interp = ease;
    own.u = [0.25, 0.75];
    let merged = one(own, centre);
    let (a, b) = (
        render(&split, SourceLayout::Stereo, 48_000),
        render(&merged, SourceLayout::Stereo, 48_000),
    );
    close(&a.l, &b.l, 1e-6, "L");
    close(&a.r, &b.r, 1e-6, "R");
}

/// Review follow-up: the pan is clamped once, after every term. `0.8 + 0.8 - 0.8` plays as
/// `0.8`; clamping the running sum would give `0.2`.
#[test]
fn deep_pan_terms_clamp_only_at_the_end() {
    let flat = gain([0.0, 0.0], vec![]);
    let split = one(
        flat.clone(),
        pan([0.8, 0.8], vec![linear([0.8, 0.8]), linear([-0.8, -0.8])]),
    );
    let merged = one(flat.clone(), pan([0.8, 0.8], vec![]));
    let wrong = one(flat, pan([0.2, 0.2], vec![]));
    let (a, b, w) = (
        render(&split, SourceLayout::Mono, 4_800),
        render(&merged, SourceLayout::Mono, 4_800),
        render(&wrong, SourceLayout::Mono, 4_800),
    );
    close(&a.l, &b.l, 1e-6, "L");
    close(&a.r, &b.r, 1e-6, "R");
    assert!((a.l[0] - w.l[0]).abs() > 0.1, "{} vs {}", a.l[0], w.l[0]);
}

/// Two nested items (each with its own gain) under a linear crossfade, over one constant
/// source: the level stays at the items' own gain through the cut, where it had doubled
/// (+6 dB) and then dropped back.
#[test]
fn nested_crossfade_level_is_continuous() {
    let tl = |id: &str, tracks: serde_json::Value| {
        json!({"id": id, "name": id, "rate": "30",
            "resolution": {"width": 1920, "height": 1080}, "tracks": tracks})
    };
    let nested = |id: &str, start: &str, source_in: &str| {
        json!({"id": id, "kind": "nested", "timeline": "tl2", "start": start,
            "duration": "4", "sourceIn": source_in, "audio": {"gain": -6.0}})
    };
    let project = upcast_snapshot(json!({"id": "p1", "name": "nested", "schemaVersion": 6,
    "rate": "30",
    "assets": {"a": {"id": "a", "kind": "media", "path": "a.bin", "fingerprint": "fp-a",
        "duration": "600", "audio": {"sampleRate": 48000, "channels": 2}}},
    "timelines": [
        tl("tl1", json!([{"id": "t1", "kind": "video", "name": "V1",
            "items": [nested("n1", "0", "0"), nested("n2", "4", "10")],
            "transitions": [{"id": "tr1", "between": ["n1", "n2"], "kind": "crossfade",
                "duration": "2", "curve": "linear"}]}])),
        tl("tl2", json!([{"id": "t1", "kind": "audio", "name": "A1",
            "items": [{"id": "c1", "kind": "clip", "asset": "a", "start": "0",
                "duration": "30", "sourceIn": "0"}]}])),
    ]}))
    .unwrap();
    let plan = eval_audio(&project, "tl1", s(0), s(8)).unwrap();
    assert_eq!(plan.items.len(), 2);
    let out = render(&plan, SourceLayout::Stereo, 8 * 48_000);
    let want = 10f32.powf(-6.0 / 20.0);
    for (n, &v) in out.l.iter().enumerate() {
        assert!((v - want).abs() <= 1e-4, "sample {n}: {v} vs {want}");
    }
    assert!(out.l == out.r);
}

/// Arch D47 re-check: a transition of a kind this build does not mix on an audio track (only
/// replay or an internal apply puts one there) renders as a cut at its window's midpoint: the
/// outgoing source to the cut, the incoming one from it, never both. A crossfade on the same
/// cut mixes the two around it.
#[test]
fn a_pack_transition_on_an_audio_track_renders_a_cut() {
    let clip = |id: &str, asset: &str, start: &str| {
        json!({"id": id, "kind": "clip", "asset": asset, "start": start, "duration": "4",
            "sourceIn": "10"})
    };
    let asset = |id: &str| {
        json!({"id": id, "kind": "media", "path": format!("{id}.bin"),
            "fingerprint": format!("fp-{id}"), "duration": "600",
            "audio": {"sampleRate": 48000, "channels": 2}})
    };
    let mut project = upcast_snapshot(json!({"id": "p1", "name": "cut", "schemaVersion": 6,
    "rate": "30", "assets": {"a": asset("a"), "b": asset("b")},
    "timelines": [{"id": "tl1", "name": "tl1", "rate": "30",
        "resolution": {"width": 1920, "height": 1080},
        "tracks": [{"id": "t1", "kind": "audio", "name": "A1",
            "items": [clip("c1", "a", "0"), clip("c2", "b", "4")],
            "transitions": [{"id": "tr1", "between": ["c1", "c2"], "kind": "crossfade",
                "duration": "2", "curve": "linear"}]}]}]}))
    .unwrap();
    let out = |p: &fin_core::Project| {
        let plan = eval_audio(p, "tl1", s(0), s(8)).unwrap();
        let mut src: BTreeMap<String, Box<dyn PcmSource>> = BTreeMap::new();
        src.insert("a".into(), Box::new(Const(SourceLayout::Stereo, 1.0)));
        src.insert("b".into(), Box::new(Const(SourceLayout::Stereo, 0.5)));
        let mut m = Mixer::new(&plan, src).unwrap();
        let mut out = Stereo::default();
        for _ in 0..8 * 48 {
            let mut b = Stereo::silence(1_000);
            m.render(&mut b).unwrap();
            out.l.extend_from_slice(&b.l);
            out.r.extend_from_slice(&b.r);
        }
        out
    };
    let cut = 4 * 48_000;
    let mixed = out(&project);
    assert!((mixed.l[cut - 1] - 1.0).abs() > 0.1 && (mixed.l[cut] - 0.5).abs() > 0.1);
    project.timelines[0].tracks[0].transitions[0].kind =
        fin_core::TransitionKindName::parse("@acme/fx:whoosh").unwrap();
    let cuts = out(&project);
    for (n, &v) in cuts.l.iter().enumerate() {
        let want = if n < cut { 1.0 } else { 0.5 };
        assert!((v - want).abs() <= 1e-6, "sample {n}: {v} vs {want}");
    }
    assert!(cuts.l == cuts.r);
}
