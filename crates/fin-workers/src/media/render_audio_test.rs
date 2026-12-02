//! An export's audio (plan 6E Task 9): two passes that mix the same samples, the gain and the
//! limiter decided from the first and verified on the second, every template's loudness rule,
//! progress in both phases, cancel between blocks, a silent track for a silent timeline, the
//! encoders' priming cut exactly, and originals only (no cache entry; what cannot be read
//! refuses).
// Fixtures are written and opened by path (`clippy-allow.json`: `fin-workers/src` tests).
#![allow(clippy::disallowed_methods)]

use std::cell::{Cell, RefCell};
use std::collections::BTreeMap;
use std::io::Cursor;
use std::path::Path;
use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::Duration;

use fin_audio::Mixer;
use fin_audio::channels::Canonical;
use fin_audio::{PcmSource, SourceLayout, Stereo};
use fin_codecs::audio::testing::wav::{WavFormat, wav};
use fin_codecs::audio::{AudioLimits, AudioReader};
use fin_container::{AudioTrackConfig, CodecConfig, Mp4Options, Mp4Writer};
use fin_core::eval::{AudioEffectPlan, AudioItem, GainSegment, PanSegment};
use fin_core::{Interp, Rational};
use fin_media::export::severity::{self, Severity};
use fin_media::export::template::{FormatTemplate, LoudnessTarget, fixture};
use fin_media::jobs::render::audio_sample_at;
use fin_media::jobs::{
    BoundFile, InputName, MANIFEST_VERSION, ManifestAsset, ManifestFonts, ManifestPcm, PcmLayout,
    PcmRecipe, RenderManifest, pcm_key_input,
};
use serde_json::Value;

use super::*;
use crate::media::diag;
use crate::media::mix_sources::{Mode, Opener};

fn s(n: i64) -> Rational {
    Rational::from_int(n)
}

fn r(n: i64, d: i64) -> Rational {
    Rational::new(n, d).unwrap()
}

const NTSC: (i64, i64) = (30_000, 1_001);

// ---------------------------------------------------------------------------------------------
// Plans, synthetic sources, the job directory and the control

/// An item of `asset` over `[from, to)` playing the source from `from` (source time = timeline
/// time) at unity gain, centred.
fn item(asset: &str, from: Rational, to: Rational) -> AudioItem {
    AudioItem {
        item: format!("i-{asset}"),
        track: "t1".into(),
        via: vec![],
        asset: asset.into(),
        from,
        to,
        source_from: from,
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
        effects: vec![],
        pre_roll: None,
    }
}

fn plan(items: Vec<AudioItem>, from: Rational, to: Rational) -> AudioPlan {
    AudioPlan {
        timeline: "tl1".into(),
        from,
        to,
        items,
    }
}

/// One item of `a1` over the whole range.
fn one(from: Rational, to: Rational) -> AudioPlan {
    plan(vec![item("a1", from, to)], from, to)
}

fn range(from: Rational, to: Rational) -> RenderRange {
    RenderRange::of(from, to, r(NTSC.0, NTSC.1), to).unwrap()
}

/// The reads a source saw: `(at, frames)`.
type Reads = Rc<RefCell<Vec<(i64, usize)>>>;

/// A stereo signal by source sample index.
type Signal = Rc<dyn Fn(i64) -> [f32; 2]>;

fn sine(freq: f64, amp: f64) -> Signal {
    Rc::new(move |i| {
        let v = (amp * (std::f64::consts::TAU * freq * i as f64 / 48_000.0).sin()) as f32;
        [v, v]
    })
}

/// White noise from a hash of the index, at `amp` peak: a signal whose correlation peaks at one
/// lag only.
fn noise(amp: f32) -> Signal {
    Rc::new(move |i| {
        let h = |k: u64| {
            let mut x = (i as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15) ^ k;
            x ^= x >> 31;
            x = x.wrapping_mul(0xBF58_476D_1CE4_E5B9);
            x ^= x >> 29;
            (x >> 40) as f32 / (1u64 << 24) as f32 * 2.0 - 1.0
        };
        [amp * h(1), amp * h(2)]
    })
}

/// Synthetic sources, opened afresh for every mix. `drift`: from the second open on, every
/// sample is off by 1e-6 (a mix that is not A0). `clock`: each read advances the fake clock.
#[derive(Default)]
struct Synth {
    signals: BTreeMap<String, Signal>,
    opens: u32,
    drift: bool,
    clock: Option<(Rc<Cell<std::time::Instant>>, Duration)>,
    /// The first open's reads (`at`, frames).
    reads: Reads,
    /// One source per item, keyed and renamed `<asset>\0<k>` (as `mix_sources` pools a
    /// decoded original).
    pooled: bool,
}

impl Synth {
    fn of(signal: Signal) -> Synth {
        Synth {
            signals: BTreeMap::from([("a1".to_string(), signal)]),
            ..Synth::default()
        }
    }
}

struct SynthSource {
    sig: Signal,
    bias: f32,
    clock: Option<(Rc<Cell<std::time::Instant>>, Duration)>,
    reads: Option<Reads>,
}

impl PcmSource for SynthSource {
    fn layout(&self) -> SourceLayout {
        SourceLayout::Stereo
    }

    fn read(&mut self, at: i64, frames: usize, out: &mut Canonical) -> Result<(), CoreError> {
        if let Some((c, d)) = &self.clock {
            c.set(c.get() + *d);
        }
        if let Some(r) = &self.reads {
            r.borrow_mut().push((at, frames));
        }
        let mut st = Stereo::default();
        for k in 0..frames as i64 {
            let [l, r] = if at + k < 0 {
                [0.0, 0.0]
            } else {
                (self.sig)(at + k)
            };
            st.l.push(l + self.bias);
            st.r.push(r + self.bias);
        }
        *out = Canonical::Stereo(st);
        Ok(())
    }
}

impl MixSources for Synth {
    fn open(
        &mut self,
        plan: &AudioPlan,
    ) -> Result<(AudioPlan, BTreeMap<String, Box<dyn PcmSource>>), CoreError> {
        self.opens += 1;
        let bias = if self.drift && self.opens > 1 {
            1e-6
        } else {
            0.0
        };
        let mut out: BTreeMap<String, Box<dyn PcmSource>> = BTreeMap::new();
        let mut plan = plan.clone();
        for (k, it) in plan.items.iter_mut().enumerate() {
            if let Some(sig) = self.signals.get(&it.asset) {
                if self.pooled {
                    it.asset = format!("{}\0{k}", it.asset);
                }
                out.insert(
                    it.asset.clone(),
                    Box::new(SynthSource {
                        sig: sig.clone(),
                        bias,
                        clock: self.clock.clone(),
                        reads: (self.opens == 1).then(|| self.reads.clone()),
                    }),
                );
            }
        }
        Ok((plan, out))
    }
}

/// A job directory with an `out/` (its parent canonical: the checked opens refuse a link).
struct Job {
    _dir: tempfile::TempDir,
    job: JobDir,
}

fn job() -> Job {
    let dir = tempfile::tempdir().unwrap();
    let job = JobDir::resolve(&std::fs::canonicalize(dir.path()).unwrap().join("j")).unwrap();
    std::fs::create_dir_all(job.output()).unwrap();
    Job { _dir: dir, job }
}

#[derive(Default)]
struct Ctl {
    reports: Vec<(AudioPhase, u64, u64, std::time::Instant)>,
    cancel: Option<Arc<AtomicBool>>,
    clock: Option<Rc<Cell<std::time::Instant>>>,
    /// Cancel at this phase's first progress report.
    cancel_in: Option<AudioPhase>,
    cancelling: bool,
    /// Cancel at the `n`th cancel check (one per block) after this phase's first report.
    cancel_after: Option<(AudioPhase, u32)>,
    checks: u32,
    /// The stage timings (Task 16), on a fake clock of milliseconds that every `now()` moves a
    /// minute on, so consecutive blocks land in different `render.stats` windows.
    book: Option<diag::RenderBook>,
    ms: Option<Arc<AtomicU64>>,
}

impl AudioCtl for Ctl {
    fn cancelled(&mut self) -> bool {
        if let Some((phase, n)) = self.cancel_after
            && self.reports.iter().any(|r| r.0 == phase)
        {
            self.checks += 1;
            self.cancelling |= self.checks >= n;
        }
        self.cancelling
            || self
                .cancel
                .as_ref()
                .is_some_and(|c| c.load(Ordering::SeqCst))
    }

    fn progress(&mut self, phase: AudioPhase, done: u64, total: u64) {
        self.cancelling |= self.cancel_in == Some(phase);
        let now = self.now();
        self.reports.push((phase, done, total, now));
    }

    fn now(&self) -> std::time::Instant {
        if let Some(ms) = &self.ms {
            ms.fetch_add(diag::WINDOW_MS, Ordering::SeqCst);
        }
        self.clock
            .as_ref()
            .map_or_else(std::time::Instant::now, |c| c.get())
    }

    fn stats(&mut self) -> Option<&mut diag::RenderBook> {
        self.book.as_mut()
    }
}

/// A `Ctl` whose stage timings go to a book on the minute-a-`now()` clock.
fn timed() -> Ctl {
    let ms = Arc::new(AtomicU64::new(0));
    let clock = ms.clone();
    Ctl {
        book: Some(diag::RenderBook::with_clock(Arc::new(move || {
            clock.load(Ordering::SeqCst)
        }))),
        ms: Some(ms),
        ..Ctl::default()
    }
}

/// `(window start, count)` of every `phase` row the book holds.
fn rows(ctl: &mut Ctl, phase: RenderPhase) -> Vec<(u64, u64)> {
    let all = ctl.book.as_mut().unwrap().take();
    all.iter()
        .filter(|r| r.phase == phase)
        .map(|r| (r.histogram.start, r.histogram.count))
        .collect()
}

fn template(name: &str) -> FormatTemplate {
    fixture(name).unwrap().clone()
}

/// `t` with another loudness rule.
fn with_loudness(mut t: FormatTemplate, l: Option<LoudnessTarget>) -> FormatTemplate {
    t.loudness = l;
    t
}

fn export(
    p: &AudioPlan,
    rg: &RenderRange,
    t: &FormatTemplate,
    src: &mut dyn MixSources,
    ctl: &mut Ctl,
) -> (Job, Result<AudioOut, CoreError>) {
    let j = job();
    let a = ExportAudio {
        plan: p,
        range: rg,
        template: t,
        purpose: RenderPurpose::Export,
    };
    let out = export_audio(&a, src, &j.job, ctl);
    (j, out)
}

fn ok(p: &AudioPlan, t: &FormatTemplate, src: &mut dyn MixSources) -> (Job, AudioOut) {
    let rg = range(p.from, p.to);
    let (j, out) = export(p, &rg, t, src, &mut Ctl::default());
    (j, out.unwrap())
}

/// The mix of `p` read from `src` in blocks of `block`, interleaved.
fn reference(p: &AudioPlan, src: &mut dyn MixSources, block: usize) -> Vec<f32> {
    let (p2, sources) = src.open(p).unwrap();
    let mut m = Mixer::new(&p2, sources).unwrap();
    let (a, b) = (
        audio_sample_at(p.from).unwrap(),
        audio_sample_at(p.to).unwrap(),
    );
    let mut out = Vec::new();
    let mut at = a;
    while at < b {
        let n = (b - at).min(block as i64) as usize;
        let mut st = Stereo::default();
        st.l.resize(n, 0.0);
        m.render(&mut st).unwrap();
        out.extend(st.l.iter().zip(&st.r).flat_map(|(l, r)| [*l, *r]));
        at += n as i64;
    }
    out
}

/// BLAKE3 of interleaved `f32` samples, little-endian (the digests' format).
fn digest(pcm: &[f32]) -> String {
    let bytes: Vec<u8> = pcm.iter().flat_map(|v| v.to_le_bytes()).collect();
    blake3::hash(&bytes).to_hex().to_string()
}

fn has_warning(out: &AudioOut, code: &str) -> bool {
    out.warnings.iter().any(|w| w.code == code)
}

/// The packets muxed into an MP4 and decoded back (the edit list's priming and padding cut by
/// the reader), interleaved.
fn mux_and_decode(out: &AudioOut) -> Vec<f32> {
    let a = &out.packets;
    let mut w = Mp4Writer::new(Cursor::new(Vec::new()), Mp4Options::default()).unwrap();
    let t = w.add_audio(a.track.clone()).unwrap();
    let mut rd = a.reader().unwrap();
    let f = a.frame as i64;
    for i in 0..a.len() {
        let p = rd.next(i).unwrap().to_vec();
        w.write(t, &p, i as i64 * f, i as i64 * f, a.frame, true)
            .unwrap();
    }
    let bytes = w.finish().unwrap().into_inner();
    let mut rd = AudioReader::open(Cursor::new(bytes), &AudioLimits::default()).unwrap();
    let mut pcm = Vec::new();
    while let Some(d) = rd.next().unwrap() {
        assert_eq!(d.layout.channels(), 2);
        pcm.extend(d.interleaved);
    }
    pcm
}

/// The lag in `[-max, max]` at which `b`'s left channel best matches `a`'s (normalised).
fn best_lag(a: &[f32], b: &[f32], max: i64) -> i64 {
    let left = |x: &[f32]| x.iter().step_by(2).map(|v| *v as f64).collect::<Vec<_>>();
    let (a, b) = (left(a), left(b));
    let n = a.len().min(b.len()) as i64;
    (-max..=max)
        .max_by(|&x, &y| {
            let c = |lag: i64| {
                let (mut s, mut ea, mut eb) = (0.0, 0.0, 0.0);
                for i in max..n - max {
                    let (p, q) = (a[i as usize], b[(i + lag) as usize]);
                    s += p * q;
                    ea += p * p;
                    eb += q * q;
                }
                s / (ea * eb).sqrt().max(1e-30)
            };
            c(x).total_cmp(&c(y))
        })
        .unwrap()
}

// ---------------------------------------------------------------------------------------------
// The two passes and the loudness rules

#[test]
fn two_passes_bit_identical_mix() {
    let (from, to) = (
        r(7 * NTSC.1, NTSC.0),
        (r(7 * NTSC.1, NTSC.0) + s(5)).unwrap(),
    );
    let p = one(from, to);
    let sig = noise(0.3);
    let t = template("av1-web");
    let (_j, out) = ok(&p, &t, &mut Synth::of(sig.clone()));
    // Pass 1 and pass 2 before the gain are the mix, whatever the block lengths (A0).
    assert_eq!(
        out.source_digest,
        digest(&reference(&p, &mut Synth::of(sig.clone()), 4_801))
    );
    assert_ne!(out.mix_digest, out.source_digest, "a gain was applied");
    // A second mix that is not the first fails the export instead of encoding it.
    let mut drifting = Synth::of(sig);
    drifting.drift = true;
    let rg = range(from, to);
    let (j, e) = export(&p, &rg, &t, &mut drifting, &mut Ctl::default());
    let e = e.unwrap_err();
    assert_eq!(
        (e.code.as_str(), &e.details["reason"]),
        ("INTERNAL", &"mixDiffers".into())
    );
    assert!(
        !j.job.output().join(SCRATCH).exists(),
        "nothing left behind"
    );
}

/// A 1 kHz tone at about −23 LUFS with a short burst every four seconds, peaking near
/// −9 dBTP: a +9 dB gain takes the bursts above −1 dBTP, +10 dB above full scale.
fn tone_with_bursts() -> Signal {
    let tone = sine(1000.0, 0.0708);
    Rc::new(move |i| {
        let [l, r] = tone(i);
        // 10 ms of 3 kHz under a Hann window, band-limited (the meter misreads content near
        // Nyquist, 6C's `limiter_holds_ceiling`).
        let k = i % 192_000;
        if k < 480 {
            let w = 0.5 - 0.5 * (std::f64::consts::TAU * k as f64 / 480.0).cos();
            let v =
                (0.32 * w * (std::f64::consts::TAU * 3000.0 * i as f64 / 48_000.0).sin()) as f32;
            [l + v, r + v]
        } else {
            [l, r]
        }
    })
}

#[test]
fn gain_and_limiter_then_verify() {
    // To −14 LUFS: the limiter holds the bursts, the loudness is the tone's.
    let p = one(s(0), s(12));
    let (_j, out) = ok(&p, &template("av1-web"), &mut Synth::of(tone_with_bursts()));
    let l = &out.report.loudness;
    let before = l.before.integrated.unwrap();
    assert!((before + 23.0).abs() < 1.0, "before {before}");
    assert!(l.gain_db > 8.0, "{}", l.gain_db);
    assert_eq!(
        l.gain_db,
        (l.gain_db * 100.0).round() / 100.0,
        "0.01 dB steps"
    );
    assert!(l.limited);
    let after = l.after.integrated.unwrap();
    assert!((after + 14.0).abs() <= 0.1, "after {after}");
    // The meter reads the limiter's ceiling to within 0.1 dB (6C's `limiter_holds_ceiling`:
    // `ebur128`'s 4× interpolator is not the limiter's detector).
    assert!(l.after.true_peak.unwrap() <= -0.9, "{:?}", l.after);
    assert!(out.warnings.is_empty(), "{:?}", out.warnings);
    assert_eq!(l.target, template("av1-web").loudness);
    assert_eq!(l.ceiling, Some(-1.0));
    assert_eq!(
        (out.report.codec, out.report.encoder.as_str()),
        (fin_media::AudioCodec::Opus, "libopus")
    );
    assert_eq!((out.report.rate, out.report.channels), (48_000, 2));
    assert_eq!(out.report.bitrate, 160_000);
    assert_eq!(out.report.priming, out.packets.track.priming);
}

#[test]
fn unreachable_is_warning() {
    // A full-scale square wave: its loudness is about its peak, so no ceiling 4 dB under the
    // target can hold it. (−14 LUFS / −1 dBTP is reachable for any signal: a gain down to −14
    // leaves a square's peak near −14 dBTP.)
    let sq: Signal = Rc::new(|i| {
        if (i / 240) % 2 == 0 {
            [1.0, 1.0]
        } else {
            [-1.0, -1.0]
        }
    });
    let t = with_loudness(
        template("av1-web"),
        Some(LoudnessTarget {
            integrated: Some(-5.0),
            true_peak: Some(-9.0),
        }),
    );
    let (_j, out) = ok(&one(s(0), s(6)), &t, &mut Synth::of(sq));
    assert!(
        has_warning(&out, "LOUDNESS_TARGET_UNREACHABLE"),
        "{:?}",
        out.warnings
    );
    let w = &out.warnings[0];
    assert_eq!(w.details["target"], -5.0);
    assert!(w.details["measured"].as_f64().unwrap() < -6.0, "{w:?}");
    assert!(out.report.loudness.limited);
}

#[test]
fn silence_reported_no_gain() {
    let p = one(s(0), s(4));
    let (_j, out) = ok(&p, &template("av1-web"), &mut Synth::of(sine(1000.0, 0.0)));
    let l = &out.report.loudness;
    assert_eq!((l.gain_db, l.limited), (0.0, false));
    assert_eq!((l.before.integrated, l.after.integrated), (None, None));
    assert!(has_warning(&out, "LOUDNESS_TARGET_UNREACHABLE"));
    assert_eq!(
        out.packets.track.presented,
        Some(range(p.from, p.to).samples)
    );
}

#[test]
fn peak_only_template_limits_without_gain() {
    let t = template("master-16x9-1080p");
    assert_eq!(
        t.loudness,
        Some(LoudnessTarget {
            integrated: None,
            true_peak: Some(-1.0)
        })
    );
    // Peaking at +0.5 dBTP: limited to the ceiling, no gain.
    let hot = sine(997.0, 10f64.powf(0.5 / 20.0));
    let (_j, out) = ok(&one(s(0), s(5)), &t, &mut Synth::of(hot));
    let l = &out.report.loudness;
    assert_eq!(l.gain_db, 0.0);
    assert!(l.limited);
    assert_eq!(l.ceiling, Some(-1.0));
    assert!(l.before.true_peak.unwrap() > 0.0, "{:?}", l.before);
    assert!(l.after.true_peak.unwrap() <= -0.9, "{:?}", l.after);
    assert!(out.warnings.is_empty(), "{:?}", out.warnings);
    // AAC-LC: vo-aacenc on Linux, AudioToolbox on macOS (6C Task 15), Media Foundation on
    // Windows (#492).
    let aac = if cfg!(target_os = "macos") {
        "audiotoolbox"
    } else if cfg!(windows) {
        "mediafoundation"
    } else {
        "vo-aacenc"
    };
    assert_eq!(out.report.encoder, aac);
    // Peaking at −3 dBTP: untouched, sample for sample.
    let quiet = sine(997.0, 10f64.powf(-3.0 / 20.0));
    let (_j, out) = ok(&one(s(0), s(5)), &t, &mut Synth::of(quiet));
    let l = &out.report.loudness;
    assert_eq!((l.gain_db, l.limited), (0.0, false));
    assert_eq!(l.before, l.after);
    assert_eq!(out.mix_digest, out.source_digest);
}

#[test]
fn no_loudness_template_measures_only() {
    let t = with_loudness(template("av1-web"), None);
    let (_j, out) = ok(&one(s(0), s(5)), &t, &mut Synth::of(sine(440.0, 1.2)));
    let l = &out.report.loudness;
    assert_eq!((l.target, l.gain_db, l.limited), (None, 0.0, false));
    assert_eq!(l.ceiling, None, "no limiter: no ceiling");
    assert!(l.before.integrated.is_some());
    assert_eq!(l.before, l.after);
    assert_eq!(out.mix_digest, out.source_digest);
    assert!(out.warnings.is_empty(), "{:?}", out.warnings);
}

#[test]
fn target_without_peak_ceiling_is_0_dbtp() {
    // A target with no `truePeak`: the gain may not clip, so the limiter holds 0 dBTP, and the
    // report says so. The bursts peak near −9 dBTP: +10 dB takes them above full scale.
    let t = with_loudness(
        template("av1-web"),
        Some(LoudnessTarget {
            integrated: Some(-13.0),
            true_peak: None,
        }),
    );
    let (_j, out) = ok(&one(s(0), s(12)), &t, &mut Synth::of(tone_with_bursts()));
    let l = &out.report.loudness;
    assert_eq!(l.ceiling, Some(0.0));
    assert!(l.limited, "{l:?}");
    let peak = l.after.true_peak.unwrap();
    assert!(
        peak <= 0.1 && peak > -0.9,
        "held at 0 dBTP, not −1: {:?}",
        l.after
    );
    let wire = serde_json::to_value(l).unwrap();
    assert_eq!(wire["ceiling"], 0.0);
}

// ---------------------------------------------------------------------------------------------
// What the mixer would skip (Decision 11: every skip refuses or warns)

#[test]
fn unknown_effect_refuses() {
    let mut it = item("a1", s(0), s(2));
    it.effects = vec![AudioEffectPlan {
        id: "fx1".into(),
        kind: "futureReverb".into(),
        numbers: BTreeMap::new(),
        values: BTreeMap::new(),
    }];
    let p = plan(vec![it], s(0), s(2));
    let rg = range(p.from, p.to);
    let mut src = Synth::of(sine(440.0, 0.1));
    let (j, e) = export(&p, &rg, &template("av1-web"), &mut src, &mut Ctl::default());
    let e = e.unwrap_err();
    assert_eq!(e.code, "AUDIO_EFFECT_UNAVAILABLE", "{e:?}");
    assert_eq!(
        e.details,
        serde_json::json!({ "items": [{ "item": "i-a1", "effect": "fx1", "kind": "futureReverb" }] })
    );
    assert_eq!(src.opens, 1, "refused before anything was mixed twice");
    assert!(!j.job.output().join(SCRATCH).exists());
}

#[test]
fn extreme_stretch_warns() {
    let mut fast = item("a1", s(0), s(2));
    fast.speed = s(8);
    let mut slow = item("a1", s(2), s(4));
    (slow.item, slow.speed) = ("i-slow".into(), r(1, 8));
    let mut fine = item("a1", s(4), s(6));
    (fine.item, fine.speed) = ("i-fine".into(), s(4));
    let p = plan(vec![fast, slow, fine], s(0), s(6));
    let t = with_loudness(template("av1-web"), None);
    let (_j, out) = ok(&p, &t, &mut Synth::of(sine(440.0, 0.1)));
    let got: Vec<_> = out
        .warnings
        .iter()
        .map(|w| (w.code.as_str(), w.details.clone()))
        .collect();
    assert_eq!(
        got,
        [
            (
                "AUDIO_STRETCH_EXTREME",
                serde_json::json!({ "item": "i-a1", "speed": s(8) })
            ),
            (
                "AUDIO_STRETCH_EXTREME",
                serde_json::json!({ "item": "i-slow", "speed": r(1, 8) })
            ),
        ]
    );
}

/// `sig` with `bad` at the given `(source sample, channel)`s.
fn spoiled(sig: Signal, bad: Vec<(i64, usize, f32)>) -> Signal {
    Rc::new(move |i| {
        let mut v = sig(i);
        for &(at, ch, x) in &bad {
            if at == i {
                v[ch] = x;
            }
        }
        v
    })
}

#[test]
fn non_finite_samples_warn_by_asset() {
    // RENDER-8: what the mixer heard as silence is one warning per asset, counted once (pass 1;
    // pass 2 mixes the same samples).
    let p = plan(
        vec![item("a1", s(0), s(2)), item("a2", s(0), s(2))],
        s(0),
        s(2),
    );
    let t = with_loudness(template("av1-web"), None);
    let mut src = Synth::of(spoiled(
        sine(440.0, 0.1),
        vec![(100, 0, f32::NAN), (30_000, 1, f32::INFINITY)],
    ));
    src.signals.insert(
        "a2".into(),
        spoiled(sine(220.0, 0.1), vec![(60_000, 0, f32::NEG_INFINITY)]),
    );
    let (_j, out) = ok(&p, &t, &mut src);
    let got: Vec<_> = out
        .warnings
        .iter()
        .map(|w| (w.code.as_str(), w.details.clone()))
        .collect();
    assert_eq!(
        got,
        [
            (
                "AUDIO_NON_FINITE",
                serde_json::json!({ "asset": "a1", "samples": 2 })
            ),
            (
                "AUDIO_NON_FINITE",
                serde_json::json!({ "asset": "a2", "samples": 1 })
            ),
        ]
    );
    assert_eq!(severity::of("AUDIO_NON_FINITE"), Severity::Warn);
    // The same mix with clean sources warns of nothing.
    let mut clean = Synth::of(sine(440.0, 0.1));
    clean.signals.insert("a2".into(), sine(220.0, 0.1));
    let (_j, out) = ok(&p, &t, &mut clean);
    assert!(out.warnings.is_empty(), "{:?}", out.warnings);
}

#[test]
fn non_finite_pooled_keys_fold_into_their_asset() {
    // Two items of one asset under distinct pooled keys, in a range that starts and ends inside
    // them: one warning for the asset, its keys' counts summed; a bad sample the range never
    // reads counts for nothing.
    let mut second = item("a1", s(2), s(4));
    second.item = "i-a1b".into();
    let p = plan(vec![item("a1", s(0), s(2)), second], s(1), s(3));
    let t = with_loudness(template("av1-web"), None);
    let mut src = Synth::of(spoiled(
        sine(440.0, 0.1),
        vec![
            (10_000, 0, f32::NAN),
            (50_000, 0, f32::NAN),
            (120_000, 1, f32::INFINITY),
            (130_000, 0, f32::NEG_INFINITY),
            (160_000, 1, f32::NAN),
        ],
    ));
    src.pooled = true;
    let (_, keys) = src.open(&p).unwrap();
    assert_eq!(
        keys.keys().collect::<Vec<_>>(),
        ["a1\u{0}0", "a1\u{0}1"],
        "distinct pooled keys"
    );
    let (_j, out) = ok(&p, &t, &mut src);
    let got: Vec<_> = out
        .warnings
        .iter()
        .map(|w| (w.code.as_str(), w.details.clone()))
        .collect();
    assert_eq!(
        got,
        [(
            "AUDIO_NON_FINITE",
            serde_json::json!({ "asset": "a1", "samples": 3 })
        )]
    );
}

#[test]
fn missing_source_refuses() {
    // A source the mixer is not given would be silent: an export refuses it.
    let p = plan(
        vec![item("a1", s(0), s(2)), item("a2", s(0), s(2))],
        s(0),
        s(2),
    );
    let rg = range(p.from, p.to);
    let mut src = Synth::of(sine(440.0, 0.1));
    let (j, e) = export(&p, &rg, &template("av1-web"), &mut src, &mut Ctl::default());
    let e = e.unwrap_err();
    assert_eq!(e.code, "ORIGINALS_MISSING", "{e:?}");
    assert_eq!(
        e.details,
        serde_json::json!({ "assets": [{ "asset": "a2", "reason": "notInManifest" }] })
    );
    assert!(!j.job.output().join(SCRATCH).exists());
}

// ---------------------------------------------------------------------------------------------
// Progress, cancel, blocks

#[test]
fn audio_phases_report_progress() {
    // Two minutes on a mixer whose every read takes 70 ms of a fake clock (121 blocks a pass,
    // about 30 reports each, one every four blocks: 121 is no multiple of four, so the report
    // at the end is the phase's own; longer programmes only add reports, and cost minutes in a
    // debug build).
    let clock = Rc::new(Cell::new(std::time::Instant::now()));
    let mut src = Synth::of(sine(440.0, 0.1));
    src.clock = Some((clock.clone(), Duration::from_millis(70)));
    let p = one(s(0), s(121));
    let rg = range(p.from, p.to);
    let mut ctl = Ctl {
        clock: Some(clock),
        ..Ctl::default()
    };
    let (_j, out) = export(&p, &rg, &template("av1-web"), &mut src, &mut ctl);
    out.unwrap();
    assert_eq!(
        [AudioPhase::MixMeasure.name(), AudioPhase::MixEncode.name()],
        ["mixMeasure", "mixEncode"]
    );
    for phase in [AudioPhase::MixMeasure, AudioPhase::MixEncode] {
        let rs: Vec<_> = ctl.reports.iter().filter(|r| r.0 == phase).collect();
        assert!(rs.len() > 10, "{phase:?}: {} reports", rs.len());
        assert_eq!(rs[0].1, 0, "{phase:?} reports at its start");
        let last = rs.last().unwrap();
        assert_eq!(last.1, rg.samples, "{phase:?} reports its end");
        assert_eq!(
            rs.iter().filter(|r| r.1 == rg.samples).count(),
            1,
            "{phase:?}: one report at done = total"
        );
        for (k, w) in rs.windows(2).enumerate() {
            let gap = w[1].3 - w[0].3;
            // The end's report comes whenever the phase ends.
            let at_end = k + 2 == rs.len();
            assert!(
                (at_end || gap >= Duration::from_millis(250)) && gap <= Duration::from_secs(1),
                "{phase:?}: {gap:?} between reports"
            );
            assert!(w[1].1 >= w[0].1, "{phase:?}: done went back");
        }
        assert!(rs.iter().all(|r| r.2 == rg.samples && r.1 <= r.2));
    }
    // The phases in order: every measure report before the first encode report.
    let first_encode = ctl
        .reports
        .iter()
        .position(|r| r.0 == AudioPhase::MixEncode)
        .unwrap();
    assert!(
        ctl.reports[first_encode..]
            .iter()
            .all(|r| r.0 == AudioPhase::MixEncode)
    );
}

#[test]
fn cancel_between_blocks_within_2s() {
    let cancel = Arc::new(AtomicBool::new(false));
    let flag = cancel.clone();
    let set_at = Arc::new(std::sync::Mutex::new(None));
    let set = set_at.clone();
    let t = std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(300));
        *set.lock().unwrap() = Some(std::time::Instant::now());
        flag.store(true, Ordering::SeqCst);
    });
    let p = one(s(0), s(3_600));
    let rg = range(p.from, p.to);
    let mut ctl = Ctl {
        cancel: Some(cancel),
        ..Ctl::default()
    };
    let (j, out) = export(
        &p,
        &rg,
        &template("av1-web"),
        &mut Synth::of(sine(440.0, 0.1)),
        &mut ctl,
    );
    let ended = std::time::Instant::now();
    t.join().unwrap();
    assert_eq!(out.unwrap_err().code, "JOB_CANCELLED");
    let at = set_at.lock().unwrap().unwrap();
    assert!(ended - at < Duration::from_secs(2), "{:?}", ended - at);
    assert!(
        !j.job.output().join(SCRATCH).exists(),
        "nothing left behind"
    );
}

#[test]
fn cancel_in_second_pass_removes_scratch() {
    // Cancelled at pass 2's first report: the scratch file is open by then.
    let p = one(s(0), s(10));
    let rg = range(p.from, p.to);
    let mut ctl = Ctl {
        cancel_in: Some(AudioPhase::MixEncode),
        ..Ctl::default()
    };
    let t = template("av1-web");
    let (j, out) = export(&p, &rg, &t, &mut Synth::of(sine(440.0, 0.1)), &mut ctl);
    assert_eq!(out.unwrap_err().code, "JOB_CANCELLED");
    assert!(ctl.reports.iter().any(|r| r.0 == AudioPhase::MixEncode));
    assert!(
        !j.job.output().join(SCRATCH).exists(),
        "nothing left behind"
    );
    assert_eq!(std::fs::read_dir(j.job.output()).unwrap().count(), 0);
}

#[test]
fn audio_block_boundaries_rational() {
    // From frame 7 at 29.97 fps, 17,982 frames (just under 10 minutes): one-second blocks from
    // the rational start, the last one short.
    let from = r(7 * NTSC.1, NTSC.0);
    let to = (from + r(17_982 * NTSC.1, NTSC.0)).unwrap();
    let rg = range(from, to);
    let mut k = 0u64;
    let mut sum = 0u64;
    let mut starts = Vec::new();
    while let Some((at, n)) = block(&rg, k).unwrap() {
        let t = (from + s(k as i64)).unwrap();
        assert_eq!(at, audio_sample_at(t).unwrap(), "block {k}");
        let end = audio_sample_at((t + s(1)).unwrap().min(to)).unwrap();
        assert_eq!(at + n as i64, end, "block {k}");
        starts.push((at, n));
        sum += n as u64;
        k += 1;
    }
    assert_eq!(k, 600);
    assert_eq!(sum, rg.samples);
    assert_eq!(starts[0].0, rg.first_sample);
    // The mixer reads exactly those blocks (one item, source time = timeline time), over the
    // first 899 frames (just under 30 s, so the last block is short too: a mix of the whole
    // range is a slow test in a debug build).
    let to = (from + r(899 * NTSC.1, NTSC.0)).unwrap();
    let (p, rg) = (one(from, to), range(from, to));
    let want: Vec<_> = (0..).map_while(|k| block(&rg, k).unwrap()).collect();
    assert_eq!((want.len(), &want[..29]), (30, &starts[..29]));
    let src = Synth::of(sine(440.0, 0.1));
    let reads = src.reads.clone();
    let mut src = src;
    let t = with_loudness(template("av1-web"), None);
    let (_j, out) = export(&p, &rg, &t, &mut src, &mut Ctl::default());
    out.unwrap();
    assert_eq!(*reads.borrow(), want);
}

// ---------------------------------------------------------------------------------------------
// The track: silence, priming

#[test]
fn no_audio_items_writes_silent_track() {
    let (from, to) = (r(NTSC.1, NTSC.0), (s(3) + r(1, 7)).unwrap());
    let p = plan(vec![], from, to);
    let (_j, out) = ok(&p, &template("av1-web"), &mut Synth::default());
    let n = range(from, to).samples;
    assert_eq!(out.packets.track.presented, Some(n));
    assert!(has_warning(&out, "LOUDNESS_TARGET_UNREACHABLE"));
    let pcm = mux_and_decode(&out);
    assert_eq!(pcm.len() as u64, 2 * n);
    assert!(pcm.iter().all(|v| v.abs() < 1e-4));
}

/// `from` at a third of a second, `samples` long; the decoded track is the mix, from its first
/// sample, exactly as long.
fn priming_exact(t: &FormatTemplate, samples: i64) {
    let t = with_loudness(t.clone(), None);
    let from = r(1, 3);
    let to = (from + r(samples, 48_000)).unwrap();
    let p = one(from, to);
    let rg = range(from, to);
    assert_eq!(rg.samples, samples as u64);
    let sig = noise(0.25);
    let (_j, out) = ok(&p, &t, &mut Synth::of(sig.clone()));
    assert_eq!(out.packets.track.presented, Some(samples as u64));
    // Media Foundation's AAC encoder reports priming 0 by design (6C Task 16); every other
    // encoder primes.
    if out.report.encoder == "mediafoundation" {
        assert_eq!(out.packets.track.priming, 0);
    } else {
        assert!(out.packets.track.priming > 0, "{}", out.report.encoder);
    }
    let decoded = mux_and_decode(&out);
    assert_eq!(decoded.len() as u64, 2 * samples as u64, "length exact");
    let mix = reference(&p, &mut Synth::of(sig), 48_000);
    // Wide enough to see a codec delay mistaken by a block-switching look-ahead (576).
    assert_eq!(
        best_lag(&mix, &decoded, 700),
        0,
        "sample 0 is the mix's first"
    );
}

#[test]
fn opus_export_priming_exact() {
    let t = template("av1-web");
    priming_exact(&t, 50 * 960);
    priming_exact(&t, 50 * 960 + 77);
}

/// AAC export encoding: vo-aacenc on Linux, AudioToolbox on macOS (6C Task 15), Media
/// Foundation on Windows (#492; priming 0).
#[test]
fn aac_export_priming_exact() {
    let t = template("test-av1-aac");
    priming_exact(&t, 47 * 1024);
    priming_exact(&t, 47 * 1024 + 77);
}

// ---------------------------------------------------------------------------------------------
// Originals only

/// `name` in `dir` holding `bytes`, as the manifest's original (the facts the library's native
/// source lists).
fn original_file(dir: &Path, name: &str, bytes: &[u8]) -> BoundFile {
    let dir = std::fs::canonicalize(dir).unwrap();
    let path = dir.join(name);
    std::fs::write(&path, bytes).unwrap();
    use fin_library::Source;
    let src = fin_library::source::NativeSource::new(&dir);
    let root = src.open_dir(&fin_library::RawRel::root()).unwrap();
    let e = src
        .stat_child(&root, name.as_bytes())
        .unwrap()
        .expect("listed");
    let expect = fin_library::Expect {
        size: e.size,
        mtime_ns: e.mtime_ns,
        file_id: e.file_id,
        dev: None,
    };
    let wire = serde_json::to_value(&expect).unwrap();
    BoundFile {
        path: path.to_str().unwrap().into(),
        size: wire["size"].as_u64().unwrap(),
        mtime_ns: wire["mtimeNs"].as_str().unwrap().into(),
        file_id: wire
            .get("fileId")
            .and_then(Value::as_str)
            .map(str::to_owned),
    }
}

/// A 6 s stereo 1 kHz WAV.
fn tone_wav() -> Vec<u8> {
    let pcm: Vec<f32> = (0..6 * 48_000)
        .flat_map(|i| {
            let v = (0.1 * (std::f64::consts::TAU * 1000.0 * i as f64 / 48_000.0).sin()) as f32;
            [v, v]
        })
        .collect();
    wav(&pcm, 2, 48_000, WavFormat::Pcm16, None)
}

/// The manifest of `a1` (its original `o`, its `pcm48` entry and that entry's directory), and
/// its inputs.
fn manifest(
    o: BoundFile,
    pcm: Option<(ManifestPcm, std::path::PathBuf)>,
) -> (RenderManifest, crate::media::bound::Inputs) {
    let a = ManifestAsset {
        asset: "a1".into(),
        kind: fin_core::AssetKind::Media,
        fingerprint: "fp".into(),
        input: InputName::asset("a1").unwrap(),
        proxies: Vec::new(),
    };
    let mut inputs = crate::media::bound::inputs_for(&[(a.clone(), Some(o))]);
    if let Some((p, dir)) = &pcm {
        inputs = inputs.with_dir(&p.input, dir);
    }
    let m = RenderManifest {
        version: MANIFEST_VERSION,
        assets: vec![a],
        fonts: ManifestFonts::default(),
        pcm: pcm
            .into_iter()
            .map(|(p, _)| ("a1".to_string(), p))
            .collect(),
    };
    (m, inputs)
}

/// A valid `pcm48` entry of `a1` (fingerprint `fp`) holding silence, in `dir/entry`.
fn silent_entry(dir: &Path, frames: usize) -> (ManifestPcm, std::path::PathBuf) {
    use fin_media::backend::VendorClass;
    use fin_media::cache::{CacheKey, EntryFile, EntryMeta, META_FILE};
    use fin_media::jobs::{CHUNK_BYTES, chunk_name};
    let entry = std::fs::canonicalize(dir).unwrap().join("entry");
    std::fs::create_dir(&entry).unwrap();
    let input = pcm_key_input(
        "fp",
        PcmRecipe::Pcm48,
        PcmLayout::Stereo,
        VendorClass::Software,
    );
    let samples = vec![0f32; frames * 2];
    let mut files = Vec::new();
    for (i, chunk) in samples.chunks(CHUNK_BYTES as usize / 4).enumerate() {
        let bytes: Vec<u8> = chunk.iter().flat_map(|s| s.to_le_bytes()).collect();
        std::fs::write(entry.join(chunk_name(i)), &bytes).unwrap();
        files.push(EntryFile {
            name: chunk_name(i),
            bytes: bytes.len() as u64,
            blake3: blake3::hash(&bytes).to_hex().to_string(),
        });
    }
    let meta = EntryMeta {
        key: CacheKey::compute(&input).to_string(),
        fingerprint: input.fingerprint.clone(),
        recipe: input.recipe.clone(),
        recipe_version: input.recipe_version,
        params: input.params.clone(),
        render_version: input.render_version,
        decoder_class: input.decoder_class,
        encoder: None,
        files,
        media: None,
        tone_mapped: None,
        created_at: 0,
    };
    std::fs::write(entry.join(META_FILE), serde_json::to_vec(&meta).unwrap()).unwrap();
    let key = CacheKey::compute(&input).to_string();
    let pcm = ManifestPcm {
        input: InputName::cache(&key).unwrap(),
        key,
    };
    (pcm, entry)
}

#[test]
fn render_mode_reads_no_cache() {
    let tmp = tempfile::tempdir().unwrap();
    let o = original_file(tmp.path(), "tone.wav", &tone_wav());
    let path = o.path.clone();
    let (m, inputs) = manifest(o, Some(silent_entry(tmp.path(), 6 * 48_000)));
    let p = one(s(0), s(5));
    // A listen reads the (silent) entry: the fixture is a valid one.
    let mut listen = Opener::new(&m, &inputs, Mode::Listen);
    listen.sources(&p).unwrap();
    assert_eq!((listen.count(true), listen.count(false)), (1, 0));
    // An export ignores it and decodes the original.
    let mut render = Opener::new(&m, &inputs, Mode::Render);
    let t = with_loudness(template("av1-web"), None);
    let (_j, out) = ok(&p, &t, &mut render);
    assert!(
        out.report.loudness.before.integrated.is_some(),
        "the tone, not the entry"
    );
    assert_eq!((render.count(true), render.count(false)), (0, 1));
    // With the original gone the export fails, naming it, although the entry is still there.
    std::fs::remove_file(&path).unwrap();
    let mut render = Opener::new(&m, &inputs, Mode::Render);
    let rg = range(p.from, p.to);
    let (_j, e) = export(&p, &rg, &t, &mut render, &mut Ctl::default());
    let e = e.unwrap_err();
    assert_eq!(e.code, "ORIGINALS_MISSING");
    assert_eq!(
        e.details,
        serde_json::json!({ "assets": [{ "asset": "a1", "reason": "notFound" }] }),
        "Global Constraints' shape, no stray top-level asset"
    );
    // `sources` answers the error in an export too, never a silent mix.
    let mut render = Opener::new(&m, &inputs, Mode::Render);
    let e = render.sources(&p).err().expect("an error");
    assert_eq!(e.code, "ORIGINALS_MISSING");
}

/// The mix's sources from `inner`, then `then` run (between the open and the first read).
struct Then<'a, F: FnMut()> {
    inner: Opener<'a>,
    then: F,
}

impl<F: FnMut()> MixSources for Then<'_, F> {
    fn open(
        &mut self,
        plan: &AudioPlan,
    ) -> Result<(AudioPlan, BTreeMap<String, Box<dyn PcmSource>>), CoreError> {
        let v = self.inner.open(plan)?;
        (self.then)();
        Ok(v)
    }
}

#[test]
fn decoder_failing_mid_mix_names_asset() {
    // The original decodes when the asset is decided, and is damaged (same size, mtime and
    // file) before the item's decoder opens at its first read: the decoder's code, naming it.
    let tmp = tempfile::tempdir().unwrap();
    let o = original_file(tmp.path(), "tone.wav", &tone_wav());
    let path = std::path::PathBuf::from(&o.path);
    let (m, inputs) = manifest(o, None);
    let p = one(s(0), s(2));
    let rg = range(p.from, p.to);
    let damage = || {
        use std::io::{Seek, SeekFrom, Write};
        let mtime = std::fs::metadata(&path).unwrap().modified().unwrap();
        let mut f = std::fs::OpenOptions::new().write(true).open(&path).unwrap();
        f.seek(SeekFrom::Start(0)).unwrap();
        f.write_all(&[0xA5; 64]).unwrap();
        f.set_modified(mtime).unwrap();
    };
    let mut src = Then {
        inner: Opener::new(&m, &inputs, Mode::Render),
        then: damage,
    };
    let (j, e) = export(&p, &rg, &template("av1-web"), &mut src, &mut Ctl::default());
    let e = e.unwrap_err();
    assert_ne!(e.code, "ORIGINALS_MISSING", "{e:?}");
    assert_eq!(e.details["asset"], "a1", "{e:?}");
    assert!(!j.job.output().join(SCRATCH).exists());
}

#[test]
fn undecodable_audio_refuses() {
    // ALAC in MP4: the demuxer hands out no `alac` box, so this build cannot decode it.
    let mut w = Mp4Writer::new(Cursor::new(Vec::new()), Mp4Options::default()).unwrap();
    let t = w
        .add_audio(AudioTrackConfig {
            config: CodecConfig::Other { fourcc: *b"alac" },
            sample_rate: 48_000,
            channels: 2,
            priming: 0,
            presented: None,
        })
        .unwrap();
    for i in 0..10i64 {
        w.write(t, &[0x55; 200], i * 4096, i * 4096, 4096, true)
            .unwrap();
    }
    let bytes = w.finish().unwrap().into_inner();
    let tmp = tempfile::tempdir().unwrap();
    let (m, inputs) = manifest(original_file(tmp.path(), "a.m4a", &bytes), None);
    let p = one(s(0), s(1));
    // A listen plays it silent and notes it.
    let mut listen = Opener::new(&m, &inputs, Mode::Listen);
    listen.sources(&p).unwrap();
    assert_eq!(
        listen.missing().get("a1").map(String::as_str),
        Some("CODEC_UNAVAILABLE")
    );
    // An export refuses.
    let mut render = Opener::new(&m, &inputs, Mode::Render);
    let rg = range(p.from, p.to);
    let (j, e) = export(
        &p,
        &rg,
        &template("av1-web"),
        &mut render,
        &mut Ctl::default(),
    );
    let e = e.unwrap_err();
    assert_eq!(e.code, "CODEC_UNAVAILABLE", "{e:?}");
    assert_eq!(
        (&e.details["asset"], &e.details["direction"]),
        (&"a1".into(), &"decode".into())
    );
    assert!(!j.job.output().join(SCRATCH).exists());
}

/// Task 16 review: each encoder call of pass 2 is a `render.stats` sample in the window it
/// ended in, not the window pass 2 ended in: a pass over several windows spreads its samples.
#[test]
fn encode_samples_land_in_their_own_windows() {
    let p = one(s(0), s(3));
    let rg = range(p.from, p.to);
    let mut ctl = timed();
    let (_j, out) = export(
        &p,
        &rg,
        &template("av1-web"),
        &mut Synth::of(sine(440.0, 0.1)),
        &mut ctl,
    );
    out.unwrap();
    let encode = rows(&mut ctl, RenderPhase::EncodeAudio);
    // Three one-second blocks and the end of the stream, each in a window of its own.
    assert_eq!(encode.len(), 4, "{encode:?}");
    assert!(encode.iter().all(|&(_, n)| n == 1), "{encode:?}");
}

/// Task 16 review: a pass 2 that fails (here cancelled after two blocks) still reports the
/// encoder calls it made; the end of the stream never came.
#[test]
fn failed_second_pass_keeps_its_encode_samples() {
    let p = one(s(0), s(5));
    let rg = range(p.from, p.to);
    let mut ctl = Ctl {
        cancel_after: Some((AudioPhase::MixEncode, 3)),
        ..timed()
    };
    let (_j, out) = export(
        &p,
        &rg,
        &template("av1-web"),
        &mut Synth::of(sine(440.0, 0.1)),
        &mut ctl,
    );
    assert_eq!(out.unwrap_err().code, "JOB_CANCELLED");
    let encode = rows(&mut ctl, RenderPhase::EncodeAudio);
    let n: u64 = encode.iter().map(|&(_, n)| n).sum();
    assert_eq!(n, 2, "{encode:?}");
}

// ---------------------------------------------------------------------------------------------
// Range exports (readiness audit RENDER-3, D6)

/// A range export mixes what the full mix plays there: a compressor (2 s release) on a clip at
/// 1 s, a stretched clip (3/2) with an EQ at 6/5 s, and a range from 3/2 s, inside both items'
/// pre-roll reach. Its mix (before the gain) is the full mix's slice bit for bit; before
/// RENDER-3 both items restarted at the range start.
#[test]
fn range_export_mixes_the_full_mix_slice() {
    let project = fin_core::upcast_snapshot(serde_json::json!({"id": "p1", "name": "range",
    "schemaVersion": 6, "rate": "30",
    "assets": {"a1": {"id": "a1", "kind": "media", "path": "a1.bin", "fingerprint": "fp-a1",
        "duration": "600", "audio": {"sampleRate": 48000, "channels": 2}}},
    "timelines": [{"id": "tl1", "name": "tl1", "rate": "30",
        "resolution": {"width": 1920, "height": 1080},
        "tracks": [
            {"id": "t1", "kind": "audio", "name": "A1", "items": [
                {"id": "c1", "kind": "clip", "asset": "a1", "start": "1", "duration": "4",
                 "sourceIn": "2", "effects": [{"id": "fx1", "kind": "compressor", "params":
                    {"threshold": -30.0, "ratio": 8.0, "attack": 5.0, "release": 2000.0}}]}
            ]},
            {"id": "t2", "kind": "audio", "name": "A2", "items": [
                {"id": "c2", "kind": "clip", "asset": "a1", "start": "6/5", "duration": "4",
                 "sourceIn": "7", "speed": "3/2", "effects": [{"id": "fx2", "kind": "eq",
                    "params": {"band3Type": "peak", "band3Freq": 300.0, "band3Gain": 9.0,
                        "band3Q": 8.0}}]}
            ]}
        ]}]}))
    .unwrap();
    let eval = |from: Rational, to: Rational| {
        fin_core::eval::eval_audio(&project, "tl1", from, to).unwrap()
    };
    let sig = || Synth::of(noise(0.5));
    let full = reference(&eval(s(0), s(6)), &mut sig(), 1_000);
    let (from, to) = (r(3, 2), r(7, 2));
    let p = eval(from, to);
    assert!(p.items.iter().all(|i| i.pre_roll.is_some()), "{p:?}");
    let t = with_loudness(template("av1-web"), None);
    let (_j, out) = ok(&p, &t, &mut sig());
    let (a, b) = (
        audio_sample_at(from).unwrap() as usize,
        audio_sample_at(to).unwrap() as usize,
    );
    assert_eq!(out.source_digest, digest(&full[2 * a..2 * b]));
    assert_eq!(out.mix_digest, out.source_digest);
}
