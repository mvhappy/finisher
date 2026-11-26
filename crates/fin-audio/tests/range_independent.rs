//! Range-independent mixing (readiness audit RENDER-3, owner decision D6; spec §8.2): the mix of
//! a range `[t, t + d)` is the same slice of the full mix, wherever `t` falls. When the range
//! clips an item, its plan carries a pre-roll (`AudioItem::pre_roll`): the mixer anchors every
//! grid at the item's origin (the source anchor, WSOLA's grains, effect blocks, the detectors'
//! windows) and runs its effects and stretch from about 500 ms before the range.
//!
//! The bounds these tests pin (spec §8.2 states them):
//! - **Exact** (bit for bit) whenever the pre-roll reaches the item's origin: the range starts
//!   at most 500 ms (plus one 512-sample grain) after it. Then the range runs exactly what the
//!   full mix runs.
//! - **Effects past that:** the pre-roll restarts their state at rest. The detectors' 10 ms
//!   windows refill exactly and a smoother with a short release meets the full mix's within
//!   `f32` rounding; a biquad's states meet it up to the `f32` rounding noise the section
//!   amplifies (a high-Q band most: ≤ [`EQ_FLOOR`] here), and bit-exactly only once the two runs'
//!   states happen to coincide (seconds later). A smoother whose release is longer than the
//!   pre-roll keeps `e^(−0.5 s/τ)` of its gain difference at the range start.
//! - **WSOLA past that:** each grain's offset is chosen against the previous one, so the
//!   restarted run picks the full run's offsets only from the first grain where both choose the
//!   same: always after a stretch of digital silence (every candidate scores 0, so both pick
//!   offset 0), otherwise when the material happens to make them meet, which on programme
//!   material can take seconds. Until then the range is an equally valid stretch (same length
//!   and level), not the same samples (an open question for the owner, spec §8.2).

use std::cell::Cell;
use std::collections::BTreeMap;
use std::rc::Rc;
use std::sync::OnceLock;

use fin_audio::channels::Canonical;
use fin_audio::testing::signals::{Rng, noise};
use fin_audio::testing::source::MemSource;
use fin_audio::{Mixer, PcmSource, SourceLayout, Stereo, sample_at};
use fin_core::eval::{AudioPlan, eval_audio};
use fin_core::{CoreError, Project, Rational, upcast_snapshot};
use serde_json::{Value, json};

const RATE: f64 = 48_000.0;

/// The EQ's `f32` rounding floor past the pre-roll (observed ≤ 8.2e-5 FS, −82 dBFS): a +9 dB,
/// Q 8 band at 300 Hz amplifies its rounding noise.
const EQ_FLOOR: f32 = 2e-4;

/// Detectors and smoothers with a release of at most 120 ms past the pre-roll: their windows
/// refill exactly and `e^(−0.5 s/τ)` of a gain difference remains, at most a few percent of a
/// dB (observed ≤ 2.7e-5 FS; most ranges exact or within `f32` rounding, ≤ 2.6e-7).
const SHORT_RELEASE: f32 = 1e-4;

fn r(s: &str) -> Rational {
    s.parse().unwrap()
}

/// Speech-like programme: voiced syllables (a gliding pitch with six harmonics), unvoiced
/// noise bursts and pauses at changing levels, over a −50 dBFS noise floor (`floor`), or over
/// digital silence.
fn programme(seed: u64, secs: f64, floor: bool) -> Vec<f32> {
    let n = (secs * RATE) as usize;
    let hiss = noise(seed ^ 0x55, secs, 48_000);
    let mut rng = Rng::new(seed);
    let mut out = vec![0.0f32; n];
    let mut at = 0usize;
    let mut phase = 0.0f64;
    while at < n {
        let len = (0.08 + 0.25 * f64::from(rng.uniform().abs())) * RATE;
        let len = (len as usize).min(n - at);
        let kind = (rng.next_u64() % 4) as u8;
        let level = 10f64.powf((-30.0 + 28.0 * f64::from(rng.uniform().abs())) / 20.0);
        let f0 = 100.0 + 120.0 * f64::from(rng.uniform().abs());
        let glide = 0.6 + 0.8 * f64::from(rng.uniform().abs());
        for i in 0..len {
            let x = i as f64 / len as f64;
            let env = (std::f64::consts::PI * x).sin();
            let v = match kind {
                0 | 1 => {
                    phase += std::f64::consts::TAU * f0 * (1.0 + (glide - 1.0) * x) / RATE;
                    (1..=6)
                        .map(|h| (phase * h as f64).sin() / h as f64)
                        .sum::<f64>()
                        * 0.5
                }
                2 => f64::from(rng.uniform()),
                _ => 0.0,
            };
            let hiss = if floor { 0.003 * hiss[at + i] } else { 0.0 };
            out[at + i] = (level * env * v) as f32 + hiss;
        }
        at += len;
    }
    out
}

/// `st` (stereo) and `mo` (mono) programme over a noise floor; `gap` (mono) programme with
/// 100 ms of digital silence at the end of every source second. Made once.
fn signals() -> &'static [Canonical; 3] {
    static SIGNALS: OnceLock<[Canonical; 3]> = OnceLock::new();
    SIGNALS.get_or_init(|| {
        let secs = 40.0;
        let (a, b) = (programme(7, secs, true), programme(11, secs, true));
        let right: Vec<f32> = a.iter().zip(&b).map(|(x, y)| 0.7 * x + 0.3 * y).collect();
        let mut gap = programme(13, secs, false);
        for (i, v) in gap.iter_mut().enumerate() {
            if i % 48_000 >= 43_200 {
                *v = 0.0;
            }
        }
        [
            Canonical::Stereo(Stereo { l: a, r: right }),
            Canonical::Mono(b),
            Canonical::Mono(gap),
        ]
    })
}

fn sources() -> BTreeMap<String, Box<dyn PcmSource>> {
    let mut m: BTreeMap<String, Box<dyn PcmSource>> = BTreeMap::new();
    for (name, c) in ["st", "mo", "gap"].into_iter().zip(signals()) {
        m.insert(name.into(), MemSource::boxed(c.clone()));
    }
    m
}

/// A project of `tl1` with `tracks`, and of `tl2` with `nested` when given.
fn project(tracks: Value, nested: Option<Value>) -> Project {
    let tl = |id: &str, tracks: Value| {
        json!({"id": id, "name": id, "rate": "30",
            "resolution": {"width": 1920, "height": 1080}, "tracks": tracks})
    };
    let mut timelines = vec![tl("tl1", tracks)];
    timelines.extend(nested.map(|t| tl("tl2", t)));
    let asset = |id: &str, ch: u32| {
        json!({"id": id, "kind": "media", "path": format!("{id}.bin"),
            "fingerprint": format!("fp-{id}"), "duration": "40",
            "audio": {"sampleRate": 48000, "channels": ch}})
    };
    upcast_snapshot(
        json!({"id": "p1", "name": "range", "schemaVersion": 6, "rate": "30",
        "assets": {"st": asset("st", 2), "mo": asset("mo", 1), "gap": asset("gap", 1)},
        "timelines": timelines}),
    )
    .unwrap()
}

/// One audio track of `items`.
fn track(items: Value) -> Value {
    json!([{"id": "t1", "kind": "audio", "name": "A1", "items": items}])
}

/// Clip `id` of `asset` on `[start, start + duration)` from source `source_in`, with `extra`
/// fields (speed, effects).
fn clip(
    id: &str,
    asset: &str,
    start: &str,
    duration: &str,
    source_in: &str,
    extra: Value,
) -> Value {
    let mut c = json!({"id": id, "kind": "clip", "asset": asset, "start": start,
        "duration": duration, "sourceIn": source_in});
    for (k, v) in extra.as_object().unwrap() {
        c[k] = v.clone();
    }
    c
}

fn compressor(id: &str, release: f64) -> Value {
    json!({"id": id, "kind": "compressor", "params": {"detector": "rms", "threshold": -30.0,
        "ratio": 6.0, "knee": 6.0, "attack": 5.0, "release": release, "makeup": 6.0}})
}

fn peak_compressor(id: &str) -> Value {
    json!({"id": id, "kind": "compressor", "params": {"detector": "peak", "threshold": -30.0,
        "ratio": 6.0, "release": 60.0}})
}

fn eq(id: &str) -> Value {
    json!({"id": id, "kind": "eq", "params": {"band1Type": "highPass", "band1Freq": 70.0,
        "band3Type": "peak", "band3Freq": 300.0, "band3Gain": 9.0, "band3Q": 8.0,
        "band7Type": "highShelf", "band7Gain": -4.0}})
}

fn gate(id: &str) -> Value {
    json!({"id": id, "kind": "gate", "params": {"threshold": -40.0, "range": -30.0,
        "attack": 1.0, "hold": 40.0, "release": 120.0}})
}

fn deesser(id: &str) -> Value {
    json!({"id": id, "kind": "deEsser", "params": {}})
}

/// Mixes `plan` over `frames` frames in blocks of 1,000.
fn mix(plan: &AudioPlan, frames: usize) -> Stereo {
    let mut m = Mixer::new(plan, sources()).unwrap();
    let mut out = Stereo::default();
    while out.l.len() < frames {
        let mut b = Stereo::silence(1_000.min(frames - out.l.len()));
        m.render(&mut b).unwrap();
        out.l.extend_from_slice(&b.l);
        out.r.extend_from_slice(&b.r);
    }
    out
}

/// The full mix of `[0, to)`.
fn full(p: &Project, to: &str) -> Stereo {
    let plan = eval_audio(p, "tl1", Rational::zero(), r(to)).unwrap();
    mix(&plan, sample_at(r(to)).unwrap() as usize)
}

/// The mix of `[t, t + d)` and the same slice of `whole` (the full mix from 0).
fn both(p: &Project, whole: &Stereo, t: &str, d: &str) -> (Stereo, Stereo) {
    let (from, to) = (r(t), r(t).checked_add(r(d)).unwrap());
    let plan = eval_audio(p, "tl1", from, to).unwrap();
    let (a, b) = (sample_at(from).unwrap(), sample_at(to).unwrap());
    let (a, b) = (a as usize, b as usize);
    let slice = Stereo {
        l: whole.l[a..b].to_vec(),
        r: whole.r[a..b].to_vec(),
    };
    (mix(&plan, b - a), slice)
}

/// The largest |difference| between the mix of `[t, t + d)` and the full mix's slice, and the
/// frame where it is.
fn range_error(p: &Project, whole: &Stereo, t: &str, d: &str) -> (f32, usize) {
    let (got, want) = both(p, whole, t, d);
    let mut worst = (0.0f32, 0usize);
    let pairs = got.l.iter().zip(&got.r).zip(want.l.iter().zip(&want.r));
    for (i, ((x, y), (u, v))) in pairs.enumerate() {
        let e = (x - u).abs().max((y - v).abs());
        if e.is_nan() || e > worst.0 {
            worst = (e, i);
        }
    }
    worst
}

/// Every `(t, bound)`: the mix of `[t, t + d)` is within `bound` of the full mix's slice
/// (`0.0`: bit for bit).
fn assert_ranges(p: &Project, total: &str, cases: &[(&str, f32)], d: &str) {
    let whole = full(p, total);
    let mut bad = Vec::new();
    for &(t, bound) in cases {
        let (e, at) = range_error(p, &whole, t, d);
        if e.is_nan() || e > bound {
            bad.push(format!("t = {t}: {e:e} at frame {at} (bound {bound:e})"));
        }
    }
    assert!(
        bad.is_empty(),
        "ranges off the full mix:\n{}",
        bad.join("\n")
    );
}

/// Range starts from the item's origin (1 s) to the last one the pre-roll still reaches back
/// to the origin from: 500 ms plus less than one grain (512 samples, 10.7 ms).
const IN_REACH: &[&str] = &["1", "1001/1000", "21/20", "5/4", "3/2", "151/100"];

/// Every effect kind and the stretch, alone and chained, on an item at 1 s from 2 s of its
/// source: ranges the pre-roll reaches the origin from are the full mix bit for bit.
#[test]
fn ranges_within_the_pre_roll_are_exact() {
    let kinds = [
        json!({"effects": [eq("f")]}),
        json!({"effects": [compressor("f", 2_000.0)]}),
        json!({"effects": [peak_compressor("f")]}),
        json!({"effects": [gate("f")]}),
        json!({"effects": [deesser("f")]}),
        json!({"effects": [eq("f1"), compressor("f2", 60.0), deesser("f3")]}),
        json!({"speed": "3/2"}),
        json!({"speed": "2/3", "effects": [compressor("f", 60.0)]}),
        json!({"speed": "1001/1000", "effects": [eq("f")]}),
    ];
    for k in kinds {
        // Stereo and mono for the effects; the stretch (slow unoptimised) on mono only.
        let assets: &[&str] = if k.get("speed").is_some() {
            &["mo"]
        } else {
            &["st", "mo"]
        };
        for asset in assets {
            let p = project(
                track(json!([clip("c1", asset, "1", "2", "2", k.clone())])),
                None,
            );
            let cases: Vec<(&str, f32)> = IN_REACH.iter().map(|&t| (t, 0.0)).collect();
            assert_ranges(&p, "3", &cases, "1");
        }
    }
}

/// Inside the first 500 ms, at it, past it, on and around the item edges, off the sample grid.
const STARTS: &[&str] = &[
    "1/100", "1/4", "1/2", "53/100", "3/4", "1", "7/3", "3", "1001/300", "29/4", "8", "103/10",
];

/// A chain (EQ, compressor, de-esser) on a stereo clip at 1 s from 2 s of its source, and a
/// gate on a mono clip from 0 s: within the EQ's rounding floor everywhere, exact while the
/// pre-roll reaches both origins.
#[test]
fn effect_chains_stay_within_their_bound() {
    let p = project(
        json!([
            {"id": "t1", "kind": "audio", "name": "A1", "items": [clip("c1", "st", "1", "11",
                "2", json!({"effects": [eq("fx1"), compressor("fx2", 60.0), deesser("fx3")]}))]},
            {"id": "t2", "kind": "audio", "name": "A2", "items": [clip("c2", "mo", "0", "12",
                "0", json!({"effects": [gate("fx4")]}))]}
        ]),
        None,
    );
    let cases: Vec<(&str, f32)> = STARTS
        .iter()
        .map(|&t| (t, if r(t) <= r("1/2") { 0.0 } else { EQ_FLOOR }))
        .collect();
    assert_ranges(&p, "12", &cases, "1");
    // One-frame windows (a preview after a seek) are the same slices.
    assert_ranges(
        &p,
        "12",
        &[("1/2", 0.0), ("5", EQ_FLOOR), ("21/2", EQ_FLOOR)],
        "1/30",
    );
}

/// The detectors and the short smoothers alone, past the pre-roll.
#[test]
fn detectors_converge_past_the_pre_roll() {
    for fx in [
        compressor("f", 60.0),
        peak_compressor("f"),
        gate("f"),
        deesser("f"),
    ] {
        let p = project(
            track(json!([clip(
                "c1",
                "st",
                "1",
                "20",
                "2",
                json!({"effects": [fx]})
            )])),
            None,
        );
        let starts = ["3", "1001/300", "29/4", "8", "103/10", "14", "18"];
        let cases: Vec<(&str, f32)> = starts.iter().map(|&t| (t, SHORT_RELEASE)).collect();
        assert_ranges(&p, "21", &cases, "1");
    }
}

/// A release longer than the pre-roll: the full mix may still be releasing at the range start
/// while the range's gain starts at rest, and `e^(−0.5 s/τ)` of that difference remains
/// (observed ≤ 5.3e-3 FS for 300 ms, ≤ 0.10 FS for 2 s on this material).
#[test]
fn long_releases_are_bounded() {
    for (release, bound) in [(300.0, 0.02), (2_000.0, 0.25)] {
        let p = project(
            track(json!([clip(
                "c1",
                "st",
                "1",
                "20",
                "2",
                json!({"effects": [compressor("f", release)]})
            )])),
            None,
        );
        let starts = ["3", "29/4", "8", "103/10", "14", "18"];
        let cases: Vec<(&str, f32)> = starts.iter().map(|&t| (t, bound)).collect();
        assert_ranges(&p, "21", &cases, "1");
    }
}

/// Two clips under a 1 s equal-power crossfade at 6 s (window `[5.5, 6.5)`, so `c2`'s origin
/// is 5.5 s, half a second before its start, and its source origin 9.5 s), each with its own
/// effects: ranges before, inside and after the window.
#[test]
fn crossfades_stay_within_their_bound() {
    let p = project(
        json!([{"id": "t1", "kind": "audio", "name": "A1", "items": [
            clip("c1", "st", "0", "6", "0", json!({"effects": [compressor("fx1", 60.0)]})),
            clip("c2", "st", "6", "6", "10", json!({"effects": [gate("fx2")]}))
        ], "transitions": [{"id": "tr1", "between": ["c1", "c2"], "kind": "crossfade",
            "duration": "1", "curve": "equalPower"}]}]),
        None,
    );
    let starts = [
        "1/4", "5", "11/2", "28/5", "23/4", "6", "61/10", "13/2", "7", "10",
    ];
    let cases: Vec<(&str, f32)> = starts
        .iter()
        .map(|&t| (t, if t == "1/4" { 0.0 } else { SHORT_RELEASE }))
        .collect();
    assert_ranges(&p, "12", &cases, "1");
}

/// A nested item (gain −3 dB) at 2 s showing its timeline from 1.5 s, where a compressor clip
/// starts at 0 and a stretched one at 9 s: an inner item's origin is where the nested item
/// clips it (2 s outer, 1.5 s inner), not where the range does.
#[test]
fn nested_items_stay_within_their_bound() {
    let inner = track(json!([
        clip(
            "c1",
            "st",
            "0",
            "9",
            "4",
            json!({"effects": [compressor("fx1", 60.0)]})
        ),
        clip("c2", "mo", "9", "6", "0", json!({"speed": "3/2"}))
    ]));
    let p = project(
        json!([{"id": "t1", "kind": "video", "name": "V1", "items": [
            {"id": "n1", "kind": "nested", "timeline": "tl2", "start": "2", "duration": "10",
             "sourceIn": "3/2", "audio": {"gain": -3.0}}
        ]}]),
        Some(inner),
    );
    // c2 starts at 9.5 s outer: 10 s is within its pre-roll's reach.
    let cases = [
        ("1", 0.0),
        ("2", 0.0),
        ("9/4", 0.0),
        ("5/2", 0.0),
        ("3", SHORT_RELEASE),
        ("47/5", SHORT_RELEASE),
        ("19/2", SHORT_RELEASE),
        ("10", SHORT_RELEASE),
    ];
    assert_ranges(&p, "12", &cases, "1");
}

/// WSOLA past the pre-roll, after digital silence: every offset candidate scores 0 there, so
/// both runs pick offset 0 and play the same samples from then on. `c1` plays `gap` at 3/2
/// from 0, so its source's silences (the last 100 ms of each source second) fall at
/// `[k/1.5 − 1/15, k/1.5)` on the timeline; each range here starts 200 ms after one.
#[test]
fn stretch_meets_the_full_mix_after_silence() {
    let p = project(
        track(json!([clip(
            "c1",
            "gap",
            "0",
            "20",
            "0",
            json!({"speed": "3/2"})
        )])),
        None,
    );
    let starts = ["32/15", "62/15", "92/15"];
    let cases: Vec<(&str, f32)> = starts.iter().map(|&t| (t, 0.0)).collect();
    assert_ranges(&p, "8", &cases, "1");
}

/// WSOLA past the pre-roll without silence: the range is an equally valid stretch of the same
/// material (same length, level within 0.5 dB of the full mix's slice), not the same samples.
#[test]
fn stretch_without_silence_keeps_length_and_level() {
    let p = project(
        track(json!([clip(
            "c1",
            "mo",
            "0",
            "20",
            "0",
            json!({"speed": "3/2"})
        )])),
        None,
    );
    let whole = full(&p, "13");
    for t in ["3", "29/4", "8", "103/10"] {
        let (got, want) = both(&p, &whole, t, "2");
        assert_eq!(got.l.len(), want.l.len());
        let rms = |x: &[f32]| 10.0 * (x.iter().map(|v| f64::from(*v).powi(2)).sum::<f64>()).log10();
        let (a, b) = (rms(&got.l), rms(&want.l));
        assert!((a - b).abs() < 0.5, "t = {t}: {a:.2} dB vs {b:.2} dB");
    }
}

/// The pre-roll as its own step (`Mixer::warm`, how a real-time path warms outside its
/// audible quantum): warmed in steps of any size before the first block (512 frames, as 6F's
/// quanta, and 1), the mix is the one that runs the whole pre-roll at the item's first block,
/// bit for bit. Items with effects (unstretched: the pre-roll reads the source too) and
/// stretched at 3/2 and 2, from ≠ origin.
#[test]
fn priming_in_steps_changes_nothing() {
    let items = json!([
        clip(
            "c1",
            "st",
            "1",
            "8",
            "2",
            json!({"effects": [eq("fx1"), compressor("fx2", 80.0), deesser("fx3")]})
        ),
        clip(
            "c2",
            "mo",
            "2",
            "7",
            "1",
            json!({"speed": "3/2", "effects": [gate("fx4")]})
        ),
        clip("c3", "gap", "3/2", "7", "0", json!({"speed": "2"})),
    ]);
    let p = project(track(items), None);
    let plan = eval_audio(&p, "tl1", r("4"), r("5")).unwrap();
    for it in &plan.items {
        let pre = it.pre_roll.as_ref().expect("every item clipped");
        assert!(
            pre.from > pre.origin,
            "{}: the pre-roll starts past the origin",
            it.item
        );
    }
    let want = mix(&plan, 48_000);
    for step in [1usize, 512, 777, 4_096, 9_000, 100_000] {
        let mut m = Mixer::new(&plan, sources()).unwrap();
        let mut steps = 0;
        while !m.warm(step).unwrap() {
            steps += 1;
            assert!(steps < 1_000_000, "priming in steps of {step} never ends");
        }
        // A pre-roll is at most 24,512 frames: one step that large finishes it.
        if step >= 24_512 {
            assert_eq!(steps, 0, "steps of {step}: {steps} unfinished");
        }
        assert!(m.warm(step).unwrap(), "a done pre-roll stays done");
        let mut got = Stereo::default();
        while got.l.len() < 48_000 {
            let mut b = Stereo::silence(1_000);
            m.render(&mut b).unwrap();
            got.l.extend_from_slice(&b.l);
            got.r.extend_from_slice(&b.r);
        }
        let same = |a: &[f32], b: &[f32]| a.iter().zip(b).all(|(x, y)| x.to_bits() == y.to_bits());
        assert!(
            same(&got.l, &want.l) && same(&got.r, &want.r),
            "warmed in steps of {step}: not the unwarmed mix"
        );
    }
}

/// Audit RENDER-9 (review S1 of RENDER-3): a range whose edges are not whole samples, or are
/// whole samples off the 32-sample control grid, mixes exactly the full mix's slice under
/// every curve: fades, keyframed gain (bézier, linear, hold), keyframed pan, an equal-power
/// crossfade's two sides, and a nested item's fade and keyframed gain over its contents' own
/// fade. The plan keeps the full evaluation's own gain and pan pieces where a range cuts them,
/// so each piece is measured from its uncut samples and no control point lands on a range
/// edge. No effects, speed 1: this is the curve path alone.
#[test]
fn fractional_edges_are_exact() {
    let kf = |at: &str, value: f64, interp: Value| json!({"id": format!("k{at}"), "at": at, "value": value, "interp": interp});
    let bez = json!({"type": "bezier", "x1": 0.25, "y1": 0.1, "x2": 0.25, "y2": 1.0});
    let lin = json!({"type": "linear"});
    let hold = json!({"type": "hold"});
    let faded = track(json!([clip(
        "c1",
        "mo",
        "1",
        "6",
        "1",
        json!({"audio": {"fadeIn": "2", "fadeOut": "1"}})
    )]));
    let gain = track(json!([clip(
        "c1",
        "mo",
        "1",
        "6",
        "1",
        json!({"keyframes": {"audio.gain": [kf("0", -24.0, bez.clone()),
            kf("3", 0.0, lin.clone()), kf("5", -9.0, hold.clone())]}})
    )]));
    let pan = track(json!([clip(
        "c1",
        "st",
        "1",
        "6",
        "1",
        json!({"keyframes": {"audio.pan": [kf("0", -1.0, lin.clone()),
            kf("4", 1.0, bez.clone()), kf("6", 0.0, hold.clone())]}})
    )]));
    let crossfade = json!([{"id": "t1", "kind": "audio", "name": "A1", "items": [
        clip("c1", "st", "0", "4", "0", json!({})),
        clip("c2", "mo", "4", "4", "10", json!({"audio": {"fadeOut": "3/2"}}))
    ], "transitions": [{"id": "tr1", "between": ["c1", "c2"], "kind": "crossfade",
        "duration": "2", "curve": "equalPower"}]}]);
    let nested = (
        json!([{"id": "t1", "kind": "video", "name": "V1", "items": [
            {"id": "n1", "kind": "nested", "timeline": "tl2", "start": "1", "duration": "6",
             "sourceIn": "3/2", "audio": {"fadeIn": "3/2", "fadeOut": "1"},
             "keyframes": {"audio.gain": [kf("1", 0.0, lin.clone()), kf("4", -12.0, hold)]}}
        ]}]),
        track(json!([clip(
            "c1",
            "mo",
            "0",
            "9",
            "4",
            json!({"audio": {"fadeIn": "3"}, "keyframes": {"audio.pan": [kf("2", 0.5, lin),
                kf("5", -0.5, bez)]}})
        )])),
    );
    let cases = [
        ("fades", project(faded, None)),
        ("keyframed gain", project(gain, None)),
        ("keyframed pan", project(pan, None)),
        ("crossfade", project(crossfade, None)),
        ("nested", project(nested.0, Some(nested.1))),
    ];
    // Fractional edges, whole samples off the grid (9601/9600 s is sample 48,005), and grid
    // edges, through every curve's ramps and on its piece edges.
    let ranges = [
        ("21/20", "1/7"),
        ("10/7", "4/7"),
        ("1001/1000", "1001/30000"),
        ("9601/9600", "1/3"),
        ("2", "1/7"),
        ("5/2", "3/2"),
        ("29/7", "5/3"),
        ("3", "1/1000"),
        ("4", "2/7"),
        ("47/10", "1001/1000"),
        ("6", "2/7"),
        ("6", "1/2"),
        ("13/2", "1/7"),
        ("1", "1"),
    ];
    let mut bad = Vec::new();
    for (what, p) in &cases {
        let whole = full(p, "9");
        for (t, d) in ranges {
            let (e, at) = range_error(p, &whole, t, d);
            if e != 0.0 {
                bad.push(format!("{what}, [{t}, +{d}): {e:e} at frame {at}"));
            }
        }
    }
    assert!(
        bad.is_empty(),
        "ranges off the full mix:\n{}",
        bad.join("\n")
    );
}

/// A source that records the first frame it was asked for and its longest read.
struct Watched(Box<dyn PcmSource>, Rc<Cell<i64>>, Rc<Cell<usize>>);

impl PcmSource for Watched {
    fn layout(&self) -> SourceLayout {
        self.0.layout()
    }

    fn read(&mut self, at: i64, frames: usize, out: &mut Canonical) -> Result<(), CoreError> {
        self.1.set(self.1.get().min(at));
        self.2.set(self.2.get().max(frames));
        self.0.read(at, frames, out)
    }
}

/// The first source frame the mix of `[from, from + 1/10)` reads.
fn first_read(p: &Project, from: &str) -> i64 {
    let plan = eval_audio(p, "tl1", r(from), r(from).checked_add(r("1/10")).unwrap()).unwrap();
    let seen = Rc::new(Cell::new(i64::MAX));
    let mut srcs = sources();
    let mo = srcs.remove("mo").unwrap();
    let longest = Rc::new(Cell::new(0));
    srcs.insert("mo".into(), Box::new(Watched(mo, seen.clone(), longest)));
    let mut m = Mixer::new(&plan, srcs).unwrap();
    let mut b = Stereo::silence(4_800);
    m.render(&mut b).unwrap();
    seen.get()
}

/// Review S3 of RENDER-3: an item with no state to warm (speed 1, no effect the engine runs)
/// reads nothing before its first sample, however far the range clips it; one with an effect
/// or a stretch reads its pre-roll. The rule 6F's read-ahead follows (spec §8.2, Interface).
#[test]
fn stateless_items_read_nothing_before_their_start() {
    let unknown = json!({"effects": [{"id": "fx9", "kind": "reverb", "params": {}}]});
    let item = |extra: Value| track(json!([clip("c1", "mo", "1", "8", "2", extra)]));
    // From 4 s the item plays source 5 s: frame 240,000.
    let at = sample_at(r("5")).unwrap();
    for (what, extra) in [("plain", json!({})), ("unknown effect", unknown)] {
        let p = project(item(extra), None);
        assert_eq!(first_read(&p, "4"), at, "{what}: read before its start");
    }
    let p = project(item(json!({"effects": [eq("fx1")]})), None);
    assert!(
        first_read(&p, "4") <= at - 24_000,
        "an EQ item warms from its pre-roll"
    );
    let p = project(item(json!({"speed": "3/2"})), None);
    // At 3/2 the range plays from source 2 + 3 × 3/2 = 6.5 s; its pre-roll covers 0.75 s of it.
    let fast = sample_at(r("13/2")).unwrap();
    assert!(
        first_read(&p, "4") <= fast - 36_000,
        "a stretched item warms from its pre-roll"
    );
}

/// Review N1 of RENDER-3: the pre-roll is 500 ms plus less than one grain in time, but rounding
/// its two ends to samples can add one: from 24,000 up to 24,512 samples (spec §8.2,
/// Interface). An item at 1 s clipped at 24,511.6 samples past it warms from its origin, 24,512
/// samples before its first one.
#[test]
fn the_pre_roll_spans_at_most_24_512_samples() {
    let fx = json!({"effects": [eq("fx1")]});
    let p = project(track(json!([clip("c1", "st", "1", "8", "2", fx)])), None);
    let at = |from: Rational| {
        let plan = eval_audio(&p, "tl1", from, r("9")).unwrap();
        let pre = plan.items[0].pre_roll.clone().unwrap();
        sample_at(from).unwrap() - sample_at(pre.from).unwrap()
    };
    assert_eq!(at(r("181279/120000")), 24_512);
    let mut seen = (i64::MAX, 0);
    for n in 0..2_000 {
        let k = at(Rational::new(240_000 * 3 + (977 * n) % 960_000 + 1, 240_000).unwrap());
        seen = (seen.0.min(k), seen.1.max(k));
    }
    assert!(seen.0 >= 24_000 && seen.1 <= 24_512, "{seen:?}");
}

/// Review N4 of RENDER-3: a hand-made plan whose `preRoll.from` is off the grain grid from its
/// origin is refused (`INTERNAL`): moved back onto the grid, the run would start before the
/// effects' first planned segment.
#[test]
fn an_off_grid_pre_roll_is_refused() {
    let fx = json!({"effects": [eq("fx1")]});
    let p = project(track(json!([clip("c1", "st", "1", "8", "2", fx)])), None);
    let mut plan = eval_audio(&p, "tl1", r("4"), r("5")).unwrap();
    assert!(Mixer::new(&plan, sources()).is_ok());
    let pre = plan.items[0].pre_roll.as_mut().unwrap();
    pre.from = pre
        .from
        .checked_add(Rational::new(1, 48_000).unwrap())
        .unwrap();
    let err = Mixer::new(&plan, sources()).err().expect("refused");
    assert_eq!(err.code, "INTERNAL", "{err:?}");
}

/// 6F merge note: a warm read pushes at most `warm_input_max(speed)` source frames (8,192, or
/// one grain region's input at high speeds), whatever the step, so a real-time path can size
/// the buffers it lends to the warm. Measured on every read of the pre-roll, by speed and step
/// (the export's default chunk, and 512-frame steps).
#[test]
fn warm_reads_stay_within_their_input_bound() {
    use fin_audio::mix::{WARM_INPUT, warm_input_max};
    assert_eq!(warm_input_max(r("1/2")), WARM_INPUT);
    assert_eq!(warm_input_max(r("13")), WARM_INPUT.max(512 * 13 + 1_537));
    for speed in ["1", "1/2", "3/2", "2", "4", "20"] {
        let fx = json!({"speed": speed, "effects": [eq("fx1")]});
        let p = project(track(json!([clip("c1", "mo", "1", "1", "0", fx)])), None);
        let plan = eval_audio(&p, "tl1", r("3/2"), r("2")).unwrap();
        assert!(plan.items[0].pre_roll.is_some());
        for step in [usize::MAX, 512] {
            let longest = Rc::new(Cell::new(0));
            let mut srcs = sources();
            let mo = srcs.remove("mo").unwrap();
            let w = Watched(mo, Rc::new(Cell::new(i64::MAX)), longest.clone());
            srcs.insert("mo".into(), Box::new(w));
            let mut m = Mixer::new(&plan, srcs).unwrap();
            while !m.warm(step).unwrap() {}
            let bound = warm_input_max(r(speed)) as usize;
            let got = longest.get();
            assert!(
                got > 0 && got <= bound,
                "speed {speed}, step {step}: {got} > {bound}"
            );
            if step == 512 && speed != "20" {
                // 512-frame steps read under half the bound (one region's overlap included).
                assert!(got < WARM_INPUT as usize / 2, "speed {speed}: {got}");
            }
        }
    }
}

/// The reads a [`Logged`] source saw.
type ReadLog = Rc<std::cell::RefCell<Vec<(usize, i64, usize)>>>;

/// A source that logs every read `(asset index, at, frames)` (assets sorted: gap, mo, st).
struct Logged(Box<dyn PcmSource>, usize, ReadLog);

impl PcmSource for Logged {
    fn layout(&self) -> SourceLayout {
        self.0.layout()
    }

    fn read(&mut self, at: i64, frames: usize, out: &mut Canonical) -> Result<(), CoreError> {
        self.2.borrow_mut().push((self.1, at, frames));
        self.0.read(at, frames, out)
    }
}

/// Primes `m` for blocks of 128 in steps of `step` frames until done, checking that every
/// step reads exactly what it wanted and at most `step` frames over all items; answers the
/// steps taken.
fn prime_all(m: &mut Mixer, log: &ReadLog, step: usize) -> usize {
    let mut wants = vec![fin_audio::Want::default(); 16];
    let mut steps = 0;
    loop {
        let n = m.prime_wants_into(128, step, &mut wants);
        if n == 0 {
            return steps;
        }
        let want: Vec<(usize, i64, usize)> = wants[..n]
            .iter()
            .filter(|w| w.frames > 0)
            .map(|w| (w.source, w.at, w.frames))
            .collect();
        assert!(
            want.iter().map(|w| w.2).sum::<usize>() <= step,
            "a step of {step} wants {want:?}"
        );
        log.borrow_mut().clear();
        let more = m.prime(128, step).unwrap();
        assert_eq!(*log.borrow(), want, "step {steps} read what it wanted");
        assert_eq!(more, m.prime_wants_into(128, step, &mut []) > 0);
        steps += 1;
        assert!(steps < 100_000, "priming never ends");
    }
}

/// 6F × Batch X: priming and the pre-roll are one path. A prepared mixer whose items a range
/// clips (stretched at 3/2 and 2 from a later grain region, under the pool; unstretched with
/// effects) primes their pre-rolls in budgeted steps that read exactly their wants, and its
/// renders are then the unprimed mix bit for bit; so are they after `Mixer::warm` ran part of
/// the pre-roll before the pool was made and lent (warm, then lend).
#[test]
fn primed_pre_rolls_are_the_warm() {
    let items = json!([
        clip(
            "c1",
            "st",
            "1",
            "8",
            "2",
            json!({"effects": [eq("fx1"), compressor("fx2", 80.0)]})
        ),
        clip(
            "c2",
            "mo",
            "2",
            "7",
            "1",
            json!({"speed": "3/2", "effects": [gate("fx4")]})
        ),
        clip("c3", "gap", "3/2", "7", "0", json!({"speed": "2"})),
    ]);
    let p = project(track(items), None);
    let plan = eval_audio(&p, "tl1", r("4"), r("5")).unwrap();
    assert!(
        plan.items
            .iter()
            .all(|it| it.pre_roll.as_ref().is_some_and(|pr| pr.from > pr.origin))
    );
    let want = mix(&plan, 48_000);
    for (warm_first, step) in [(0, 512), (0, 128), (777, 512), (5_000, 1_024)] {
        let log = Rc::new(std::cell::RefCell::new(Vec::new()));
        let srcs: BTreeMap<String, Box<dyn PcmSource>> = sources()
            .into_iter()
            .enumerate()
            .map(|(i, (a, s))| (a, Box::new(Logged(s, i, log.clone())) as Box<dyn PcmSource>))
            .collect();
        let mut m = Mixer::new(&plan, srcs).unwrap();
        if warm_first > 0 {
            for _ in 0..2 {
                assert!(
                    !m.warm(warm_first).unwrap(),
                    "a part of the pre-roll warmed"
                );
            }
        }
        m.prepare(128, step);
        let steps = prime_all(&mut m, &log, step);
        // Three pre-rolls of 24,000 to 24,512 frames (a stretched one's input more).
        assert!(steps > 24_000 / step, "{steps} steps of {step}");
        assert!(m.warm(step).unwrap(), "priming finished the pre-rolls");
        let mut got = Stereo::default();
        while got.l.len() < 48_000 {
            let mut b = Stereo::silence(128.min(48_000 - got.l.len()));
            m.render(&mut b).unwrap();
            got.l.extend_from_slice(&b.l);
            got.r.extend_from_slice(&b.r);
        }
        let same = |a: &[f32], b: &[f32]| a.iter().zip(b).all(|(x, y)| x.to_bits() == y.to_bits());
        assert!(
            same(&got.l, &want.l) && same(&got.r, &want.r),
            "warmed {warm_first}, primed in steps of {step}: not the unprimed mix"
        );
    }
}

/// #567 (the effects half of RENDER-9): a keyframed effect number crossing a fractional range
/// edge mixes exactly the full mix's slice. The plan keeps the full evaluation's own pieces of
/// each effect number where a range cuts them, as it does for gain and pan, so each piece is
/// read from its uncut samples. The ranges start where the pre-roll reaches the item's origin
/// (within 500 ms of it, or before it), so the effects' state is the full mix's.
#[test]
fn keyframed_effect_numbers_at_fractional_edges_are_exact() {
    let kf = |at: &str, value: f64, interp: Value| json!({"id": format!("k{at}"), "at": at, "value": value, "interp": interp});
    let bez = json!({"type": "bezier", "x1": 0.25, "y1": 0.1, "x2": 0.25, "y2": 1.0});
    let lin = json!({"type": "linear"});
    let p = project(
        track(json!([clip(
            "c1",
            "mo",
            "1",
            "6",
            "1",
            json!({"effects": [eq("fx1")], "keyframes": {
                "effects.fx1.band3Gain": [kf("0", -12.0, bez), kf("4", 9.0, lin.clone()),
                    kf("6", -3.0, lin.clone())],
                "effects.fx1.band3Freq": [kf("0", 200.0, lin.clone()), kf("2", 900.0, lin)]}})
        )])),
        None,
    );
    let whole = full(&p, "8");
    let mut bad = Vec::new();
    for (t, d) in [
        ("21/20", "1/7"),
        ("10/7", "4/7"),
        ("1001/1000", "1001/30000"),
        ("9601/9600", "1/3"),
        ("1", "1"),
        ("1/2", "29/30"),
        ("3/2", "11/7"),
        ("1/3", "47/10"),
    ] {
        let (e, at) = range_error(&p, &whole, t, d);
        if e != 0.0 {
            bad.push(format!("[{t}, +{d}): {e:e} at frame {at}"));
        }
    }
    assert!(
        bad.is_empty(),
        "ranges off the full mix:\n{}",
        bad.join("\n")
    );
}
