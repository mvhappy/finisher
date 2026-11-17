//! Subnormal states (readiness audit RENDER-7): after the audio stops, biquad and one-pole
//! states decay towards zero through the `f32` subnormals (a CPU cliff on x86). At each grid
//! block's start a smoother below 1e-30 is flushed to zero, and a biquad once both its states
//! are (one alone would make a resonant band ring at 1e-28 instead of decaying), so the tail
//! ends at exactly zero and the output still does not depend on how a render is cut.

use fin_audio::channels::Canonical;
use fin_audio::effects::Chain;
use fin_audio::effects::biquad::{BandKind, Biquad, design};
use fin_audio::effects::detector::Smoother;
use fin_audio::testing::signals::sine;
use fin_audio::{RATE, SourceLayout, Stereo, sample_at};
use fin_core::eval::{
    AudioEffectPlan, AudioItem, GainSegment, PanSegment, ParamSegment, PlanValue,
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

fn fx(kind: &str, numbers: &[(&str, f64)]) -> AudioEffectPlan {
    AudioEffectPlan {
        id: format!("fx-{kind}"),
        kind: kind.to_string(),
        numbers: numbers
            .iter()
            .map(|&(k, v)| (k.to_string(), constant(v)))
            .collect(),
        values: Default::default(),
    }
}

/// A resonant low band (a slow decay), a compressor, a gate and a de-esser.
fn effects() -> Vec<AudioEffectPlan> {
    let mut eq = fx("eq", &[]);
    for b in 1..=8 {
        let ty = if b == 1 { "peak" } else { "off" };
        eq.values
            .insert(format!("band{b}Type"), PlanValue::Text(ty.to_string()));
        for (k, v) in [("Freq", 60.0), ("Gain", 12.0), ("Q", 8.0)] {
            eq.numbers.insert(format!("band{b}{k}"), constant(v));
        }
    }
    let comp = fx(
        "compressor",
        &[
            ("threshold", -30.0),
            ("ratio", 8.0),
            ("knee", 0.0),
            ("attack", 1.0),
            ("release", 50.0),
            ("makeup", 0.0),
        ],
    );
    vec![eq, comp, fx("gate", &[]), fx("deEsser", &[])]
}

fn item() -> AudioItem {
    let (from, to) = (s(0), s(100));
    AudioItem {
        item: "i1".to_string(),
        track: "t1".to_string(),
        via: vec![],
        asset: "a".to_string(),
        from,
        to,
        source_from: s(0),
        speed: s(1),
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
    }
}

/// `(l, r)` through the chain in calls of `call` frames.
fn run(l: &[f32], r: &[f32], call: usize) -> Stereo {
    let it = item();
    let start = sample_at(it.from).unwrap();
    let mut chain = Chain::new(&it, SourceLayout::Stereo, start, start).unwrap();
    let mut out = Stereo::default();
    for (k, (l, r)) in l.chunks(call).zip(r.chunks(call)).enumerate() {
        let mut buf = Canonical::Stereo(Stereo {
            l: l.to_vec(),
            r: r.to_vec(),
        });
        chain.process(start + (k * call) as i64, &mut buf);
        let Canonical::Stereo(y) = buf else {
            panic!("the chain changed the layout")
        };
        out.l.extend_from_slice(&y.l);
        out.r.extend_from_slice(&y.r);
    }
    out
}

fn subnormal(v: f32) -> bool {
    v != 0.0 && v.abs() < f32::MIN_POSITIVE
}

/// A loud burst, then 12 s of silence: the decaying tail never goes subnormal and ends at
/// exactly zero; cutting the render differently gives the same bits.
#[test]
fn decaying_tails_flush_to_zero() {
    let mut l = sine(60.0, -1.0, 0.5, RATE);
    let mut r = sine(7000.0, -3.0, 0.5, RATE);
    let silence = 12 * RATE as usize;
    l.resize(l.len() + silence, 0.0);
    r.resize(r.len() + silence, 0.0);
    let a = run(&l, &r, 1_000);
    assert!(
        !a.l.iter().chain(&a.r).any(|&v| subnormal(v)),
        "a subnormal sample came out"
    );
    let n = a.l.len();
    assert!(a.l[n - RATE as usize..].iter().all(|&v| v == 0.0));
    assert!(a.r[n - RATE as usize..].iter().all(|&v| v == 0.0));
    let b = run(&l, &r, 777);
    let bits = |x: &[f32]| x.iter().map(|v| v.to_bits()).collect::<Vec<_>>();
    assert_eq!(bits(&a.l), bits(&b.l));
    assert_eq!(bits(&a.r), bits(&b.r));
}

/// The states themselves: a biquad and a smoother left alone decay to exactly 0 after a
/// flush, never through the subnormals; states at or above 1e-30 are kept, and a biquad's
/// two are flushed together or not at all.
#[test]
fn flush_zeroes_states_below_1e_30() {
    let c = design(BandKind::Peak, 60.0, 12.0, 8.0, f64::from(RATE));
    let mut q = Biquad::default();
    q.tick(&c, 1.0);
    for k in 0..(20 * RATE as usize) {
        q.tick(&c, 0.0);
        if k % 64 == 63 {
            q.flush();
        }
        assert!(!q.state().iter().any(|&v| subnormal(v)), "sample {k}");
    }
    assert_eq!(q.state(), [0.0, 0.0]);
    // One state still above 1e-30, the other below: neither is touched.
    let mut q = Biquad::default();
    let c1 = fin_audio::effects::biquad::Coeffs::IDENTITY;
    let c2 = fin_audio::effects::biquad::Coeffs {
        b1: 1.0,
        b2: 1e-4,
        ..c1
    };
    q.tick(&c2, 1e-27);
    let st = q.state();
    assert!(st[0] >= 1e-30 && st[1] != 0.0 && st[1] < 1e-30, "{st:?}");
    q.flush();
    assert_eq!(q.state(), st);
    let mut g = Smoother { g: -1e-30 };
    g.flush();
    assert_eq!(g.g, -1e-30, "1e-30 is kept");
    let mut g = Smoother { g: -9e-31 };
    g.flush();
    assert_eq!(g.g.to_bits(), 0, "positive zero");
}
