//! The export's verification (plan 6E Task 12, Decision 15) over files the real pipeline writes
//! (SVT-AV1 and Opus, or vo-aacenc on Linux, over synthetic frames and a sine): the counts and
//! tags of a good file, every structural mismatch typed `ENCODE_FAILED {reason: verify, what}`,
//! a frame below T5 and a loudness off by more than the encoder's A1 bound as
//! `EXPORT_QUALITY_LOW` warnings (never failures), progress and cancel.
// Fixtures are written and opened by path (`clippy-allow.json`: `fin-workers/src` tests).
#![allow(clippy::disallowed_methods)]

use std::collections::BTreeMap;

use fin_audio::channels::Canonical;
use fin_audio::{PcmSource, SourceLayout, Stereo};
use fin_codecs::{EncoderConfig, ProbeResult};
use fin_compositor::Nv12Frame;
use fin_core::eval::{AudioItem, AudioPlan, GainSegment, PanSegment};
use fin_core::{CoreError, Interp, Rational};
use fin_jobs::JobError;
use fin_media::export::template::{FormatTemplate, fixture};
use fin_media::jobs::render::{RenderPurpose, RenderRange};
use fin_media::testing::pattern;
use fin_media::{AudioCodec, ColourTags, Size, VideoCodec};
use fin_shm::JobDir;

use super::*;
use crate::media::encode_pipeline::{Track, timing};
use crate::media::mix_sources::MixSources;
use crate::media::render_audio::{AudioCtl, AudioOut, AudioPhase, ExportAudio, export_audio};
use crate::media::render_encode::{ExportMux, export_config, open};
use crate::media::render_pipeline::{FrameSource, VideoCtl, VideoOut, run};

// ---------------------------------------------------------------------------------------------
// Fixtures

const SMALL: Size = Size {
    width: 256,
    height: 144,
};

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

fn range(secs: i64) -> RenderRange {
    let to = Rational::from_int(secs);
    RenderRange::of(Rational::zero(), to, Rational::from_int(30), to).unwrap()
}

/// A 1 kHz sine at `amp` (or silence for 0) for the whole range.
struct Sine(f64);

struct SineSource(f64);

impl PcmSource for SineSource {
    fn layout(&self) -> SourceLayout {
        SourceLayout::Stereo
    }

    fn read(&mut self, at: i64, frames: usize, out: &mut Canonical) -> Result<(), CoreError> {
        let mut st = Stereo::default();
        for k in 0..frames as i64 {
            let i = (at + k).max(0) as f64;
            let v = (self.0 * (std::f64::consts::TAU * 1000.0 * i / 48_000.0).sin()) as f32;
            st.l.push(v);
            st.r.push(v);
        }
        *out = Canonical::Stereo(st);
        Ok(())
    }
}

impl MixSources for Sine {
    fn open(
        &mut self,
        plan: &AudioPlan,
    ) -> Result<(AudioPlan, BTreeMap<String, Box<dyn PcmSource>>), CoreError> {
        let mut out: BTreeMap<String, Box<dyn PcmSource>> = BTreeMap::new();
        for it in &plan.items {
            out.insert(it.asset.clone(), Box::new(SineSource(self.0)));
        }
        Ok((plan.clone(), out))
    }
}

struct Quiet;

impl AudioCtl for Quiet {
    fn cancelled(&mut self) -> bool {
        false
    }
    fn progress(&mut self, _: AudioPhase, _: u64, _: u64) {}
}

fn plan(rg: &RenderRange, sound: bool) -> AudioPlan {
    let (from, to) = (rg.from, rg.to);
    let items = if sound {
        vec![AudioItem {
            item: "i1".into(),
            track: "t2".into(),
            via: vec![],
            asset: "a1".into(),
            from,
            to,
            source_from: from,
            speed: Rational::from_int(1),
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
        }]
    } else {
        vec![]
    };
    AudioPlan {
        timeline: "tl1".into(),
        from,
        to,
        items,
    }
}

/// Frame-id pattern frames, or per-pixel noise (`noise`: content no low bitrate holds).
struct Frames {
    n: u64,
    noise: bool,
}

fn pattern_frame(n: u64) -> Nv12Frame {
    let p = pattern(n as u32, SMALL.width, SMALL.height, 7);
    let uv = p.u.iter().zip(&p.v).flat_map(|(u, v)| [*u, *v]).collect();
    Nv12Frame {
        size: SMALL,
        y: p.y,
        uv,
    }
}

fn noise_frame(n: u64) -> Nv12Frame {
    let mut x = n.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1;
    let mut next = || {
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        (x >> 32) as u8
    };
    let luma = (SMALL.width * SMALL.height) as usize;
    let y = (0..luma).map(|_| 16 + next() % 220).collect();
    let uv = (0..luma / 2).map(|_| 16 + next() % 225).collect();
    Nv12Frame { size: SMALL, y, uv }
}

impl FrameSource for Frames {
    fn frames(&self) -> u64 {
        self.n
    }

    fn render(&mut self, n: u64) -> Result<Nv12Frame, JobError> {
        Ok(if self.noise {
            noise_frame(n)
        } else {
            pattern_frame(n)
        })
    }

    fn restart(&mut self) {}
}

struct NoCancel;

impl VideoCtl for NoCancel {
    fn cancelled(&mut self) -> bool {
        false
    }
    fn progress(&mut self, _: u64, _: u64) {}
}

/// What a test wrote: the file, its audio and video as the pipeline answered them.
struct Written {
    j: Job,
    rg: RenderRange,
    t: FormatTemplate,
    audio: AudioOut,
    video: VideoOut,
}

impl Written {
    fn path(&self) -> std::path::PathBuf {
        self.j.job.output().join("export.mp4")
    }

    /// The video track's `(timescale, ticks per frame)`.
    fn timing(&self) -> (u32, u32) {
        timing(self.rg.rate).unwrap()
    }

    /// What the render expects of its file.
    fn expected(&self) -> Expected<'_> {
        Expected {
            video: self.t.video.codec,
            audio: self.t.audio.codec,
            encoder: &self.audio.report.encoder,
            frames: self.rg.frames,
            size: SMALL,
            timescale: self.timing().0,
            tick: self.timing().1,
            samples: self.rg.samples,
            priming: self.audio.report.priming,
            first: &self.video.first,
            last: &self.video.last,
            loudness: self.audio.report.loudness.after.integrated,
        }
    }
}

/// `template` with its video at `bps` (a fixed rate, whatever the frame).
fn at_bps(name: &str, bps: u32) -> FormatTemplate {
    let mut v = serde_json::to_value(fixture(name).unwrap()).unwrap();
    v["video"]["rc"] = serde_json::json!({ "vbr": { "bps": bps } });
    v["video"]["size"] = serde_json::json!("timeline");
    fin_media::export::template::parse(&v.to_string()).unwrap()
}

/// Writes `secs` of frames (noise or the pattern) and a sine (`amp`, 0: no audio item) as `t`
/// says, through the export's own audio, encoder and muxer; `colour` tags the video track.
fn write(t: FormatTemplate, secs: i64, noise: bool, amp: f64, colour: ColourTags) -> Written {
    let j = job();
    let rg = range(secs);
    let p = plan(&rg, amp > 0.0);
    let a = ExportAudio {
        plan: &p,
        range: &rg,
        template: &t,
        purpose: RenderPurpose::Export,
    };
    let audio = export_audio(&a, &mut Sine(amp), &j.job, &mut Quiet).unwrap();
    let mut cfg: EncoderConfig = export_config(&t, SMALL, rg.rate, RenderPurpose::Export).unwrap();
    // Two threads: these encodes run beside the hang tests, whose deadlines are short.
    cfg.threads = 2;
    let (timescale, tick) = timing(rg.rate).unwrap();
    let mux = ExportMux {
        path: j.job.output().join("export.mp4"),
        track: Track {
            timescale,
            tick,
            colour,
            table: None,
        },
        reserve: ExportMux::reserve_for(rg.frames, Some(&audio.packets)),
        audio: Some(&audio.packets),

        qualified: &[],
    };
    let session = open(&cfg, &ProbeResult::software_only()).unwrap();
    let mut src = Frames {
        n: rg.frames,
        noise,
    };
    let video = run(&mut src, session, &cfg, &mux, &mut NoCancel).unwrap();
    Written {
        j,
        rg,
        t,
        audio,
        video,
    }
}

fn web(secs: i64) -> Written {
    write(
        fixture("av1-web").unwrap().clone(),
        secs,
        false,
        0.1,
        ColourTags::BT709,
    )
}

#[derive(Default)]
struct Ctl {
    reports: Vec<(VerifyUnit, u64, u64)>,
    cancel: bool,
    /// Cancel at the first progress report of the hash.
    cancel_in_hash: bool,
}

impl VerifyCtl for Ctl {
    fn cancelled(&mut self) -> bool {
        self.cancel
    }

    fn progress(&mut self, unit: VerifyUnit, done: u64, total: u64) {
        self.cancel |= self.cancel_in_hash && unit == VerifyUnit::Bytes;
        self.reports.push((unit, done, total));
    }
}

impl Ctl {
    fn of(&self, unit: VerifyUnit) -> Vec<(u64, u64)> {
        self.reports
            .iter()
            .filter(|r| r.0 == unit)
            .map(|r| (r.1, r.2))
            .collect()
    }
}

fn check(w: &Written, e: &Expected<'_>) -> Result<Verified, CoreError> {
    verify(
        &w.path(),
        &w.j.job,
        e,
        &ProbeResult::software_only(),
        &mut Ctl::default(),
    )
}

fn mismatch(r: Result<Verified, CoreError>, what: &str) {
    let e = r.expect_err(what);
    assert_eq!(e.code, "ENCODE_FAILED", "{what}: {e:?}");
    assert_eq!(e.details["reason"], "verify", "{what}: {e:?}");
    assert_eq!(e.details["what"], what, "{e:?}");
}

// ---------------------------------------------------------------------------------------------
// A good file

#[test]
fn verify_counts_and_tags() {
    let w = web(2);
    let mut ctl = Ctl::default();
    let v = verify(
        &w.path(),
        &w.j.job,
        &w.expected(),
        &ProbeResult::software_only(),
        &mut ctl,
    )
    .unwrap();
    assert_eq!(v.report.frames, 60);
    assert_eq!(v.report.samples, 96_000);
    for q in [v.report.first, v.report.last] {
        assert!(q.psnr.is_none_or(|p| p >= 38.0), "{q:?}");
        assert!(q.ssim >= 0.97, "{q:?}");
    }
    let lu = v.report.loudness_lu.expect("a sine has a loudness");
    assert!(lu.abs() <= 0.1, "A1: {lu} LU");
    assert!(v.warnings.is_empty(), "{:?}", v.warnings);
    // The file's size and BLAKE3, read once.
    let bytes = std::fs::read(w.path()).unwrap();
    assert_eq!(v.bytes, bytes.len() as u64);
    assert_eq!(v.blake3, blake3::hash(&bytes).to_hex().to_string());
    // Progress: the hash in bytes, then the decoded audio in samples, each monotonic and
    // ending at its total.
    let n = bytes.len() as u64;
    for (unit, end) in [(VerifyUnit::Bytes, n), (VerifyUnit::Samples, 96_000)] {
        let r = ctl.of(unit);
        assert!(!r.is_empty(), "{unit:?}");
        assert!(r.windows(2).all(|p| p[1].0 >= p[0].0), "{unit:?}: {r:?}");
        assert_eq!(r.last(), Some(&(end, end)), "{unit:?}");
    }
    let first_samples = ctl
        .reports
        .iter()
        .position(|r| r.0 == VerifyUnit::Samples)
        .unwrap();
    assert!(
        ctl.reports[first_samples..]
            .iter()
            .all(|r| r.0 == VerifyUnit::Samples),
        "the hash comes first"
    );
}

#[cfg(target_os = "linux")]
#[test]
fn verify_aac_counts() {
    let w = write(
        fixture("test-av1-aac").unwrap().clone(),
        1,
        false,
        0.1,
        ColourTags::BT709,
    );
    // `test-av1-aac` is a fixed 1080 × 1920 frame; this file is the small one.
    let mut e = w.expected();
    e.size = SMALL;
    let v = check(&w, &e).unwrap();
    assert_eq!(v.report.samples, 48_000);
    assert_eq!(w.audio.report.priming, 1600, "vo-aacenc's delay");
    let lu = v.report.loudness_lu.unwrap();
    assert!(lu.abs() <= 0.1, "A1: {lu} LU");
}

#[test]
fn verify_silence_has_no_loudness() {
    let w = write(
        fixture("av1-web").unwrap().clone(),
        1,
        false,
        0.0,
        ColourTags::BT709,
    );
    let v = check(&w, &w.expected()).unwrap();
    assert_eq!(v.report.loudness_lu, None);
    assert!(v.warnings.is_empty(), "{:?}", v.warnings);
}

// ---------------------------------------------------------------------------------------------
// Structural mismatches

#[test]
fn verify_structural_mismatches_fail() {
    let w = web(1);
    let base = w.expected();
    mismatch(
        check(
            &w,
            &Expected {
                frames: base.frames + 1,
                ..w.expected()
            },
        ),
        "frames",
    );
    mismatch(
        check(
            &w,
            &Expected {
                samples: base.samples - 1,
                ..w.expected()
            },
        ),
        "samples",
    );
    mismatch(
        check(
            &w,
            &Expected {
                video: VideoCodec::H264,
                ..w.expected()
            },
        ),
        "videoCodec",
    );
    mismatch(
        check(
            &w,
            &Expected {
                audio: AudioCodec::Aac,
                ..w.expected()
            },
        ),
        "audioCodec",
    );
    mismatch(
        check(
            &w,
            &Expected {
                priming: base.priming + 1,
                ..w.expected()
            },
        ),
        "editList",
    );
    mismatch(
        check(
            &w,
            &Expected {
                size: Size::new(320, 180),
                ..w.expected()
            },
        ),
        "size",
    );
}

#[test]
fn verify_colr_mismatch_fails() {
    let w = write(
        fixture("av1-web").unwrap().clone(),
        1,
        false,
        0.1,
        ColourTags {
            primaries: fin_media::Primaries::Bt601_525,
            matrix: fin_media::Matrix::Bt601,
            ..ColourTags::BT709
        },
    );
    mismatch(check(&w, &w.expected()), "colr");
}

#[test]
fn verify_not_an_mp4_fails() {
    let w = web(1);
    std::fs::write(w.path(), b"not an mp4 at all").unwrap();
    mismatch(check(&w, &w.expected()), "boxes");
}

// ---------------------------------------------------------------------------------------------
// Quality: warnings, never failures

#[test]
fn verify_quality_low_warns() {
    // Per-pixel noise at 100 kb/s: no encoder holds it, so the first and last frames are far
    // below T5. The export still succeeds.
    let w = write(at_bps("av1-web", 100_000), 1, true, 0.1, ColourTags::BT709);
    let v = check(&w, &w.expected()).unwrap();
    let low: Vec<&CoreError> = v
        .warnings
        .iter()
        .filter(|e| e.code == "EXPORT_QUALITY_LOW" && e.details["what"] == "video")
        .collect();
    assert_eq!(
        low.len(),
        2,
        "the first and the last frame: {:?}",
        v.warnings
    );
    assert_eq!(low[0].details["frame"], 0);
    assert_eq!(low[1].details["frame"], 29);
    for e in low {
        let psnr = e.details["psnr"].as_f64().unwrap();
        assert!(psnr < 38.0, "{e:?}");
        assert!(e.details["ssim"].as_f64().is_some(), "{e:?}");
    }
    assert!(v.report.first.psnr.unwrap() < 38.0);
}

#[test]
fn verify_loudness_off_warns() {
    let w = web(1);
    let after = w.audio.report.loudness.after.integrated.unwrap();
    let v = check(
        &w,
        &Expected {
            loudness: Some(after + 0.5),
            ..w.expected()
        },
    )
    .unwrap();
    let e = v
        .warnings
        .iter()
        .find(|e| e.code == "EXPORT_QUALITY_LOW")
        .expect("a loudness warning");
    assert_eq!(e.details["what"], "loudness");
    let lu = e.details["lu"].as_f64().unwrap();
    assert!((lu + 0.5).abs() < 0.1, "{lu}");
    assert_eq!(v.report.loudness_lu, Some(lu));
}

/// A1's bound is the encoder's (owner decision, 2026-11-17): ±0.15 LU for Media Foundation's
/// AAC only, ±0.1 LU for every other encoder and codec.
#[test]
fn a1_bound_per_encoder() {
    assert_eq!(a1_lu(AudioCodec::Aac, "mediafoundation"), 0.15);
    for (codec, encoder) in [
        (AudioCodec::Aac, "vo-aacenc"),
        (AudioCodec::Aac, "audiotoolbox"),
        (AudioCodec::Opus, "libopus"),
        (AudioCodec::Opus, "mediafoundation"),
    ] {
        assert_eq!(a1_lu(codec, encoder), 0.1, "{codec:?} {encoder}");
    }
}

/// The verify's loudness warning takes the encoder's bound: the same AAC file 0.125 LU off
/// either way (Media Foundation's own miss is quiet) warns when vo-aacenc wrote it and not
/// when Media Foundation's encoder did (±0.15 LU), and 0.16 LU off warns for both.
#[cfg(target_os = "linux")]
#[test]
fn verify_loudness_bound_is_the_encoders() {
    let w = write(
        fixture("test-av1-aac").unwrap().clone(),
        1,
        false,
        0.1,
        ColourTags::BT709,
    );
    let base = w.expected();
    let after = base.loudness.unwrap();
    let decoded = after + check(&w, &base).unwrap().report.loudness_lu.unwrap();
    let warns = |encoder: &str, off: f64| {
        let e = Expected {
            encoder,
            loudness: Some(decoded - off),
            ..base
        };
        let v = check(&w, &e).unwrap();
        let lu = v.report.loudness_lu.unwrap();
        assert!((lu - off).abs() < 1e-6, "{encoder}: {lu} LU for {off}");
        v.warnings
            .iter()
            .any(|e| e.code == "EXPORT_QUALITY_LOW" && e.details["what"] == "loudness")
    };
    assert!(warns("vo-aacenc", 0.125), "vo-aacenc: ±0.1 LU");
    assert!(warns("vo-aacenc", -0.125), "vo-aacenc: ±0.1 LU");
    assert!(
        !warns("mediafoundation", -0.125),
        "mediafoundation: ±0.15 LU"
    );
    assert!(
        !warns("mediafoundation", 0.125),
        "mediafoundation: ±0.15 LU"
    );
    assert!(warns("mediafoundation", 0.16), "mediafoundation: ±0.15 LU");
}

#[test]
fn verify_cancel_is_typed() {
    let w = web(1);
    let mut ctl = Ctl {
        cancel: true,
        ..Ctl::default()
    };
    let e = verify(
        &w.path(),
        &w.j.job,
        &w.expected(),
        &ProbeResult::software_only(),
        &mut ctl,
    )
    .unwrap_err();
    assert_eq!(e.code, "JOB_CANCELLED");
}

/// A cancel while the whole file is hashed lands at the next chunk (1 MiB): nothing is decoded.
#[test]
fn verify_cancel_during_hash() {
    let w = web(1);
    let mut ctl = Ctl {
        cancel_in_hash: true,
        ..Ctl::default()
    };
    let e = verify(
        &w.path(),
        &w.j.job,
        &w.expected(),
        &ProbeResult::software_only(),
        &mut ctl,
    )
    .unwrap_err();
    assert_eq!(e.code, "JOB_CANCELLED");
    assert!(ctl.of(VerifyUnit::Samples).is_empty(), "{:?}", ctl.reports);
}

// ---------------------------------------------------------------------------------------------
// Presentation timing and edit lists

/// The good file `w` muxed again, sample for sample, with `video`/`audio` knobs and every
/// video sample `stretch` ticks long; `moov` first.
fn remux(
    w: &Written,
    video: fin_container::mux::knobs::TrackKnobs,
    audio: fin_container::mux::knobs::TrackKnobs,
    stretch: u32,
) {
    use fin_container::{
        AudioTrackConfig, Demuxer, Limits, Mp4Options, Mp4Writer, VideoTrackConfig,
    };
    let bytes = std::fs::read(w.path()).unwrap();
    let mut d = Demuxer::open(std::io::Cursor::new(bytes), &Limits::default()).unwrap();
    let (timescale, tick) = w.timing();
    let vt = d.video().unwrap().clone();
    let at = d.audio().unwrap().clone();
    let opts = Mp4Options {
        moov_reserve: 1 << 16,
        ..Mp4Options::default()
    };
    let mut out = Mp4Writer::new(std::io::Cursor::new(Vec::new()), opts).unwrap();
    let v = out
        .add_video(VideoTrackConfig {
            config: vt.config.clone(),
            coded: SMALL,
            timescale,
            rotation: fin_media::Rotation::R0,
            pixel_aspect: Rational::from_int(1),
            colour: ColourTags::BT709,
            hdr: None,
        })
        .unwrap();
    let a = out
        .add_audio(AudioTrackConfig {
            config: at.config.clone(),
            sample_rate: 48_000,
            channels: 2,
            priming: w.audio.report.priming,
            presented: Some(w.rg.samples),
        })
        .unwrap();
    out.set_knobs(v, video);
    out.set_knobs(a, audio);
    let mut buf = Vec::new();
    let step = i64::from(tick) * i64::from(stretch);
    for i in 0..vt.sample_count() {
        let s = vt.sample(i).unwrap();
        d.read_sample(vt.track, i as u32, &mut buf).unwrap();
        let t = i as i64 * step;
        out.write(v, &buf, t, t, tick * stretch, s.keyframe)
            .unwrap();
    }
    for i in 0..at.sample_count() {
        let s = at.sample(i).unwrap();
        d.read_sample(at.track, i as u32, &mut buf).unwrap();
        out.write(a, &buf, s.dts, s.dts, s.duration, true).unwrap();
    }
    std::fs::write(w.path(), out.finish().unwrap().into_inner()).unwrap();
}

#[test]
fn verify_remux_unchanged_passes() {
    // The control: the same samples muxed again with no knob verify.
    let w = web(1);
    remux(&w, Default::default(), Default::default(), 1);
    check(&w, &w.expected()).unwrap();
}

#[test]
fn verify_empty_edit_before_video_fails() {
    // A 1 s empty edit before the video keeps every count but starts the picture 1 s late.
    let w = web(1);
    let (timescale, _) = w.timing();
    let movie = timescale as u64 / gcd(timescale as u64, 48_000) * 48_000;
    let late = fin_container::mux::knobs::TrackKnobs {
        empty_edit: Some(movie),
        ..Default::default()
    };
    remux(&w, late, Default::default(), 1);
    mismatch(check(&w, &w.expected()), "editList");
}

#[test]
fn verify_empty_edit_before_audio_fails() {
    let w = web(1);
    let (timescale, _) = w.timing();
    let movie = timescale as u64 / gcd(timescale as u64, 48_000) * 48_000;
    let late = fin_container::mux::knobs::TrackKnobs {
        empty_edit: Some(movie),
        ..Default::default()
    };
    remux(&w, Default::default(), late, 1);
    mismatch(check(&w, &w.expected()), "editList");
}

#[test]
fn verify_frame_timing_fails() {
    // Every frame twice as long: the counts and the edit lists hold, the timing does not.
    let w = web(1);
    remux(&w, Default::default(), Default::default(), 2);
    mismatch(check(&w, &w.expected()), "frameTiming");
}

fn gcd(mut a: u64, mut b: u64) -> u64 {
    while b != 0 {
        (a, b) = (b, a % b);
    }
    a
}

#[test]
fn nv12_of_decoded_is_tight() {
    // A decoded picture with padded strides (I420) becomes tight NV12 planes.
    let w = web(1);
    let mut r = fin_codecs::FrameReader::open(
        std::fs::File::open(w.path()).unwrap(),
        &fin_container::Limits::default(),
        &ProbeResult::software_only(),
    )
    .unwrap();
    let f = r.frame(0).unwrap();
    let n = nv12_of(f).unwrap();
    assert_eq!(n.size, SMALL);
    assert_eq!(n.y.len(), (SMALL.width * SMALL.height) as usize);
    assert_eq!(n.uv.len(), n.y.len() / 2);
}
