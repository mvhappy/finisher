//! Non-finite source samples (readiness audit RENDER-2): a NaN or ±inf a source answers is
//! silence at the mixer's read boundary and counted (`Mixer::non_finite`), so it never reaches
//! an item's IIR effect state (which it latched: the rest of the item was NaN), the loudness
//! meter reads the mix, and loudness normalisation and the limiter still run on it.

use std::collections::BTreeMap;

use fin_audio::channels::Canonical;
use fin_audio::loudness::{Meter, normalise_pcm};
use fin_audio::testing::{signals::sine, source::MemSource};
use fin_audio::{Mixer, PcmSource, RATE, Stereo};
use fin_core::eval::{
    AudioEffectPlan, AudioItem, AudioPlan, GainSegment, PanSegment, ParamSegment, PlanValue,
};
use fin_core::{Interp, Rational};

fn s(n: i64) -> Rational {
    Rational::from_int(n)
}

fn constant(v: f64) -> Vec<ParamSegment> {
    vec![ParamSegment {
        from: s(0),
        to: s(100),
        v: [v, v],
        interp: Interp::Linear,
        u: [0.0, 1.0],
    }]
}

fn fx(id: &str, kind: &str, numbers: &[(&str, f64)], values: &[(&str, &str)]) -> AudioEffectPlan {
    AudioEffectPlan {
        id: id.to_string(),
        kind: kind.to_string(),
        numbers: numbers
            .iter()
            .map(|&(k, v)| (k.to_string(), constant(v)))
            .collect(),
        values: values
            .iter()
            .map(|&(k, v)| (k.to_string(), PlanValue::Text(v.to_string())))
            .collect(),
    }
}

/// An EQ (one peaking band, IIR) then a compressor (its detector a one-pole): both latch NaN.
fn effects() -> Vec<AudioEffectPlan> {
    let mut eq = fx("fx-eq", "eq", &[], &[]);
    for b in 1..=8 {
        let ty = if b == 1 { "peak" } else { "off" };
        eq.values
            .insert(format!("band{b}Type"), PlanValue::Text(ty.to_string()));
        for (k, v) in [("Freq", 1000.0), ("Gain", 6.0), ("Q", 0.707)] {
            eq.numbers.insert(format!("band{b}{k}"), constant(v));
        }
    }
    let comp = fx(
        "fx-comp",
        "compressor",
        &[
            ("threshold", -20.0),
            ("ratio", 4.0),
            ("knee", 0.0),
            ("attack", 10.0),
            ("release", 100.0),
            ("makeup", 0.0),
        ],
        &[("detector", "rms")],
    );
    vec![eq, comp]
}

fn plan(secs: i64, speed: Rational) -> AudioPlan {
    let (from, to) = (s(0), s(secs));
    AudioPlan {
        timeline: "tl1".to_string(),
        from,
        to,
        items: vec![AudioItem {
            item: "i1".to_string(),
            track: "t1".to_string(),
            via: vec![],
            asset: "a1".to_string(),
            from,
            to,
            source_from: s(0),
            speed,
            gain: vec![GainSegment {
                from,
                to,
                db: [0.0, 0.0],
                interp: Interp::Linear,
                u: [0.0, 1.0],
                shapes: vec![],
                add: vec![],
            }],
            pan: vec![PanSegment {
                from,
                to,
                pan: [0.0, 0.0],
                interp: Interp::Linear,
                u: [0.0, 1.0],
                add: vec![],
            }],
            effects: effects(),
            pre_roll: None,
        }],
    }
}

/// The mix of `plan(secs, 1)` over `src` in 1 s blocks, and the mixer after it.
fn mix(secs: i64, src: Canonical) -> (Stereo, Mixer) {
    mix_at(secs, s(1), src)
}

fn mix_at(secs: i64, speed: Rational, src: Canonical) -> (Stereo, Mixer) {
    let sources: BTreeMap<String, Box<dyn PcmSource>> =
        [("a1".to_string(), MemSource::boxed(src))].into();
    let mut m = Mixer::new(&plan(secs, speed), sources).unwrap();
    let mut out = Stereo::default();
    for _ in 0..secs {
        let mut b = Stereo::silence(RATE as usize);
        m.render(&mut b).unwrap();
        out.l.extend_from_slice(&b.l);
        out.r.extend_from_slice(&b.r);
    }
    (out, m)
}

fn tone(secs: i64) -> (Vec<f32>, Vec<f32>) {
    let l = sine(1000.0, -12.0, secs as f64, RATE);
    let r = sine(440.0, -18.0, secs as f64, RATE);
    (l, r)
}

fn bits(x: &[f32]) -> Vec<u32> {
    x.iter().map(|v| v.to_bits()).collect()
}

#[test]
fn non_finite_samples_are_silence_and_counted() {
    let (l, r) = tone(3);
    let (mut bad_l, mut bad_r) = (l.clone(), r.clone());
    bad_l[100] = f32::NAN;
    bad_r[30_000] = f32::INFINITY;
    bad_l[60_000] = f32::NEG_INFINITY;
    let (mut zero_l, mut zero_r) = (l.clone(), r.clone());
    zero_l[100] = 0.0;
    zero_r[30_000] = 0.0;
    zero_l[60_000] = 0.0;
    let (got, m) = mix(3, Canonical::Stereo(Stereo { l: bad_l, r: bad_r }));
    assert!(got.l.iter().chain(&got.r).all(|v| v.is_finite()));
    let (want, clean) = mix(
        3,
        Canonical::Stereo(Stereo {
            l: zero_l,
            r: zero_r,
        }),
    );
    // Exactly the mix of the same source with zeros there: the effect state never saw them.
    assert_eq!(bits(&got.l), bits(&want.l));
    assert_eq!(bits(&got.r), bits(&want.r));
    assert_eq!(m.non_finite(), vec![("a1".to_string(), 3)]);
    assert!(clean.non_finite().is_empty());
    // A mono source too.
    let mut mono = l.clone();
    mono[5] = f32::NAN;
    let (got, m) = mix(1, Canonical::Mono(mono));
    assert!(got.l.iter().chain(&got.r).all(|v| v.is_finite()));
    assert_eq!(m.non_finite(), vec![("a1".to_string(), 1)]);
    // Through the time stretch (speed 2): the same boundary.
    let mut fast = l.clone();
    fast[50_000] = f32::NAN;
    let (got, m) = mix_at(1, s(2), Canonical::Mono(fast));
    assert!(got.l.iter().chain(&got.r).all(|v| v.is_finite()));
    assert_eq!(m.non_finite(), vec![("a1".to_string(), 1)]);
}

/// The meter reads the mix (it read silence once one NaN got in) and normalisation still
/// applies its gain and the limiter.
#[test]
fn loudness_still_measures_normalises_and_limits() {
    let (l, r) = tone(4);
    let (mut bad_l, bad_r) = (l, r);
    bad_l[1_000] = f32::NAN;
    let (got, _) = mix(4, Canonical::Stereo(Stereo { l: bad_l, r: bad_r }));
    let mut meter = Meter::new(2);
    meter.push(&got);
    let m = meter.measured();
    let integrated = m.integrated.expect("the mix is not silent");
    assert!(integrated > -40.0, "{integrated}");
    assert!(m.true_peak.is_some());
    // +20 dB towards −6 LUFS needs the limiter at −1 dBTP; both run.
    let (out, d, _) = normalise_pcm(&got, integrated + 20.0, -1.0);
    assert!(d.gain_db > 19.0 && d.limit, "{d:?}");
    let mut after = Meter::new(2);
    after.push(&out);
    let tp = after.measured().true_peak.expect("not silent");
    assert!(tp <= -0.9, "the limiter held the ceiling: {tp}");
}
