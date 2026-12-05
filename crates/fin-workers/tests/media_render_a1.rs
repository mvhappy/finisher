//! A1, the export's sound gate (6E plan Task 17; spec §13.2, §9.1, 6C Decision 18): the audio
//! track of a `media.render` export, decoded, against the mix the worker handed its encoder
//! (pass 2, rebuilt here from the same plan and decoded sources and checked against the
//! report's `mixDigest` before anything is compared):
//!
//! - **loudness:** the decoded track's integrated loudness within the encoder's A1 bound of pass
//!   2's ([`a1_lu`]: ±0.1 LU, ±0.15 LU for Media Foundation's AAC), with no loudness warning in
//!   the report, for Opus (`av1-web`), on Linux AAC-LC through vo-aacenc (`test-av1-aac`) and
//!   on Windows through Media Foundation's AAC encoder at 192, 256 and 320 kb/s;
//! - **lag 0:** the cross-correlation of each decoded channel with pass 2's peaks at lag 0 over
//!   the whole range (a priming cut one sample off moves both, one channel delayed moves one);
//! - **A/V start offset ≤ 1 ms** measured on flash/beep pairs (`fin_media::testing::sync`: a
//!   white frame and a 1 kHz beep at the same exact time): each flash's frame index × the frame
//!   duration against its beep's onset in the decoded audio, at the start, the middle and the
//!   end of the range, at 29.97 fps over a range that starts between samples;
//! - **no drift over an hour** at 29.97 fps (`ntsc_hour_no_drift`, run with `FIN_LONG_TESTS=1`;
//!   `FIN_LONG_TEST_SECS` shortens it);
//! - **`mixDigest` pinned** for a project of PCM sources only (WAV and FLAC): A0-exact, so equal
//!   on every OS given the same decoded sources (one value, measured equal on Linux x86_64,
//!   macOS arm64 and Windows x86_64 by 6E Task 22).
//!
//! The 10 min A/V range also runs only with `FIN_LONG_TESTS=1`; without it the same check runs
//! over three pairs in 6 s. Each row prints its measurements (`A1 <row>: …`).
// Tests build fixtures and read outputs by path (`clippy-allow.json`).
#![allow(clippy::disallowed_methods)]

use crate::media_support;
use crate::render_support;

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use fin_audio::Stereo;
use fin_audio::testing::signals::{pink, sine};
use fin_codecs::audio::testing::flac::flac;
use fin_codecs::audio::testing::wav::{WavFormat, wav};
use fin_core::{Op, Project, Rational, TrackAdd, TrackKind};
use fin_media::jobs::RenderParams;
use fin_media::jobs::render::{ExportReport, audio_sample_at};
use fin_media::testing::sync::{beep, beep_onsets, flash_frames, mean_luma, sync_picture};
use fin_media::{AudioCodec, Size};
use media_support::gpu_or_skip;
#[cfg(any(windows, target_os = "macos"))]
use media_support::platform_gpu_or_skip;
use render_support::{
    Media, asset_id, av1_clip, clip, decoded_audio, each_frame, integrated, long_tests, params,
    pass2, project, q, range, render,
};

const SIZE: Size = Size::new(320, 180);
/// A1's loudness tolerance and the A/V offset bound (spec §13.2).
const A1_LU: f64 = 0.1;
/// Media Foundation's AAC encoder's own A1 bound (owner decision, 2026-11-17): on Windows 11 it
/// decodes this programme 0.115 LU quiet at 192 kb/s, 0.105 at 256 and 0.085 at 320, its own
/// behaviour rather than the export's gain stage.
const A1_LU_MEDIAFOUNDATION_AAC: f64 = 0.15;
const AV_MAX_S: f64 = 0.001;

/// A1's loudness bound for the report's `audio.codec` and `audio.encoder`: a copy of the
/// worker's `render_verify::a1_lu`, which a test binary cannot import ([`a1`] checks through the
/// report's warnings that the worker's bound is not stricter; the worker's unit test pins its
/// values). Only Media Foundation's AAC is wider.
fn a1_lu(codec: AudioCodec, encoder: &str) -> f64 {
    match (codec, encoder) {
        (AudioCodec::Aac, "mediafoundation") => A1_LU_MEDIAFOUNDATION_AAC,
        _ => A1_LU,
    }
}
/// Lags searched either side of 0 (25 ms: wider than any codec's priming error).
const MAX_LAG: usize = 1200;

fn dir() -> (tempfile::TempDir, PathBuf) {
    let d = tempfile::tempdir().unwrap();
    let root = std::fs::canonicalize(d.path()).unwrap();
    (d, root)
}

/// Interleaved stereo of planar `x`.
fn interleave(x: &Stereo) -> Vec<f32> {
    x.l.iter().zip(&x.r).flat_map(|(l, r)| [*l, *r]).collect()
}

/// `x` through a 4th-order Butterworth low-pass at `hz` (two RBJ biquads, Q 0.541 and 1.307).
fn low_pass(x: &[f32], hz: f64) -> Vec<f32> {
    let w = std::f64::consts::TAU * hz / 48_000.0;
    let mut y: Vec<f64> = x.iter().map(|v| f64::from(*v)).collect();
    for q in [0.541_196_1, 1.306_563] {
        let alpha = w.sin() / (2.0 * q);
        let a0 = 1.0 + alpha;
        let b1 = (1.0 - w.cos()) / a0;
        let (b0, a1, a2) = (b1 / 2.0, -2.0 * w.cos() / a0, (1.0 - alpha) / a0);
        let (mut x1, mut x2, mut y1, mut y2) = (0.0, 0.0, 0.0, 0.0);
        for v in &mut y {
            let out = b0 * *v + b1 * x1 + b0 * x2 - a1 * y1 - a2 * y2;
            (x2, x1, y2, y1) = (x1, *v, y1, out);
            *v = out;
        }
    }
    y.into_iter().map(|v| v as f32).collect()
}

/// A programme: pink noise at about −20 dBFS, a different seed on each channel, band-limited
/// at 16 kHz as programme material is (see `a1`: a codec's own band limit is not a loudness
/// error).
fn programme(secs: f64) -> Stereo {
    let x = full_band(secs);
    Stereo {
        l: low_pass(&x.l, 16_000.0),
        r: low_pass(&x.r, 16_000.0),
    }
}

/// [`programme`] before its low-pass: `fin-audio`'s pink noise (libm, fixed seeds: the same
/// samples on every OS) at about −20 dBFS.
fn full_band(secs: f64) -> Stereo {
    let scale = |v: Vec<f32>| v.into_iter().map(|s| s * 0.3).collect();
    Stereo {
        l: scale(pink(1, secs, 48_000)),
        r: scale(pink(2, secs, 48_000)),
    }
}

/// An audio-only asset over `path`.
fn audio_asset<'a>(handle: &'a str, path: &'a Path, duration: Rational) -> Op {
    Media {
        handle,
        path,
        duration,
        video: None,
        audio: true,
    }
    .op()
}

/// A second audio track, `$t3`.
fn audio_track() -> Op {
    TrackAdd {
        id: "$t3".into(),
        timeline: "tl1".into(),
        kind: TrackKind::Audio,
        index: None,
        name: None,
    }
    .into()
}

/// Each asset's decoded PCM (what the worker's `DecodedSource` reads: the same reader).
fn sources(p: &Project) -> BTreeMap<String, Stereo> {
    (p.assets.values())
        .filter(|a| a.audio.is_some())
        .map(|a| (a.id.clone(), decoded_audio(Path::new(&a.location.path))))
        .collect()
}

/// The lag in `-max..=max` at which `got` best matches `want` (`got[i + lag] ≈ want[i]`), by
/// their normalised cross-correlation over the whole range (one channel).
fn best_lag(want: &[f32], got: &[f32], max: usize) -> (i64, f64) {
    let n = want.len().min(got.len());
    let energy = |x: &[f32]| x.iter().map(|v| f64::from(*v).powi(2)).sum::<f64>();
    let norm = (energy(&want[..n]) * energy(&got[..n])).sqrt();
    let mut best = (0i64, f64::NEG_INFINITY);
    for lag in -(max as i64)..=max as i64 {
        let (a, b) = if lag >= 0 {
            (&want[..n - lag as usize], &got[lag as usize..n])
        } else {
            (&want[(-lag) as usize..n], &got[..n - (-lag) as usize])
        };
        let c: f64 = a.iter().zip(b).map(|(x, y)| f64::from(*x * *y)).sum();
        if c > best.1 {
            best = (lag, c);
        }
    }
    (best.0, best.1 / norm)
}

/// A1 on one export: the decoded track is the range's length, its loudness within the
/// encoder's bound ([`a1_lu`]) of pass 2's with no `EXPORT_QUALITY_LOW` loudness warning in the
/// report, and each channel's cross-correlation with pass 2's peaks at lag 0.
///
/// The programme is band-limited ([`programme`]): Opus codes nothing above 20 kHz, so pink
/// noise with its full band up to 24 kHz decodes 0.17–0.18 LU quieter at 160 kb/s (measured:
/// −14.180 against −14.002 LUFS; vo-aacenc at 192 kb/s −0.07 LU). That is the codec's band, not
/// the export's loudness, and programme material carries next to nothing there.
fn a1(row: &str, p: &Project, params: &RenderParams, out: &Path, report: &ExportReport) {
    let lu = a1_lu(report.audio.codec, &report.audio.encoder);
    let want = pass2(p, params, &sources(p), report);
    let got = decoded_audio(out);
    let samples = range(p, params.from, params.to).samples;
    assert_eq!(want.len() as u64, samples, "{row}: pass 2 is the range");
    assert_eq!(
        got.len() as u64,
        samples,
        "{row}: the decoded track is the range"
    );
    let (lw, lg) = (integrated(&want), integrated(&got));
    let after = report.audio.loudness.after.integrated.unwrap();
    assert!(
        (lw - after).abs() < 1e-9,
        "{row}: the report's pass 2 {after} vs {lw}"
    );
    assert!(
        (lg - lw).abs() <= lu,
        "{row}: decoded {lg:.3} LUFS vs pass 2 {lw:.3} (bound: ±{lu} LU)"
    );
    // Within this bound the worker's verify warns of nothing: its bound is not stricter.
    let warned: Vec<_> = (report.warnings.iter())
        .filter(|w| w.code == "EXPORT_QUALITY_LOW" && w.details["what"] == "loudness")
        .collect();
    assert!(warned.is_empty(), "{row}: {warned:?}");
    // Each channel on its own: a codec or muxer that moves one channel moves only its lag.
    let (lag_l, corr_l) = best_lag(&want.l, &got.l, MAX_LAG);
    let (lag_r, corr_r) = best_lag(&want.r, &got.r, MAX_LAG);
    assert_eq!(
        lag_l, 0,
        "{row}: the decoded left channel is {lag_l} samples off pass 2"
    );
    assert_eq!(
        lag_r, 0,
        "{row}: the decoded right channel is {lag_r} samples off pass 2"
    );
    eprintln!(
        "A1 {row}: {samples} samples, decoded {lg:.3} vs pass 2 {lw:.3} LUFS (Δ {:+.3} LU, \
         bound ±{lu} LU for {}), lag L {lag_l} R {lag_r}, correlation L {corr_l:.4} R {corr_r:.4}",
        lg - lw,
        report.audio.encoder
    );
}

/// A programme of pink noise on `t2` (from 1 s into its source) over 0–4 s.
fn noise_project(root: &Path) -> Project {
    let path = root.join("noise.wav");
    let pcm = interleave(&programme(5.0));
    std::fs::write(&path, wav(&pcm, 2, 48_000, WavFormat::F32, None)).unwrap();
    project(
        q("30"),
        SIZE,
        vec![
            audio_asset("$a", &path, q("5")),
            clip("$s", "t2", q("0"), q("4"), "$a", q("1")),
        ],
    )
}

#[test]
fn a1_opus() {
    if !gpu_or_skip("a1_opus") {
        return;
    }
    let (_d, root) = dir();
    let p = noise_project(&root);
    let params = params(&p, "av1-web", q("0"), q("3"));
    let (job, report) = render(&p, &params);
    assert_eq!(report.audio.encoder, "libopus");
    a1("opus", &p, &params, &job.out().join("export.mp4"), &report);
}

/// vo-aacenc (Linux's AAC encoder; macOS and Windows have their own rows below), whose priming
/// is 1600 samples (6C §27 decision 12 as corrected by 6E Task 9).
#[test]
fn a1_aac_linux() {
    if !cfg!(target_os = "linux") {
        eprintln!("a1_aac_linux: skipped, vo-aacenc is Linux's AAC encoder");
        return;
    }
    if !gpu_or_skip("a1_aac_linux") {
        return;
    }
    let (_d, root) = dir();
    let p = noise_project(&root);
    let params = params(&p, "test-av1-aac", q("1/3"), q("2"));
    let (job, report) = render(&p, &params);
    assert_eq!(report.audio.encoder, "vo-aacenc");
    assert_eq!(report.audio.priming, 1600);
    a1("aac", &p, &params, &job.out().join("export.mp4"), &report);
}

/// Two sources overlapping on two tracks at times that are not frame times, at 29.97 fps over
/// a range that starts between samples (`from × 48000 = 11 211.2`): the decoded track matches
/// pass 2 at lag 0, never a sample either way.
#[test]
fn a1_lag_zero() {
    if !gpu_or_skip("a1_lag_zero") {
        return;
    }
    let (_d, root) = dir();
    let (wav_path, flac_path) = (root.join("a.wav"), root.join("b.flac"));
    let a = programme(4.0);
    std::fs::write(
        &wav_path,
        wav(&interleave(&a), 2, 48_000, WavFormat::Pcm24, None),
    )
    .unwrap();
    let b = Stereo {
        l: a.r.clone(),
        r: a.l.clone(),
    };
    std::fs::write(&flac_path, flac(&interleave(&b), 2, 48_000, 16, 4096)).unwrap();
    let ntsc = q("30000/1001");
    let p = project(
        ntsc,
        SIZE,
        vec![
            audio_asset("$a", &wav_path, q("4")),
            audio_asset("$b", &flac_path, q("4")),
            audio_track(),
            clip("$s1", "t2", q("0"), q("7/2"), "$a", q("0")),
            clip("$s2", "$t3", q("21/10"), q("8/5"), "$b", q("1/7")),
        ],
    );
    let from = Rational::new(7 * 1001, 30_000).unwrap();
    assert_eq!(audio_sample_at(from).unwrap(), 11_211);
    let params = params(&p, "av1-web", from, q("37/10"));
    let (job, report) = render(&p, &params);
    assert!((report.av_offset_samples - 0.2).abs() < 1e-9, "{report:?}");
    a1(
        "lag_zero",
        &p,
        &params,
        &job.out().join("export.mp4"),
        &report,
    );
}

/// A sync programme: `units` back-to-back copies of a clip of `unit_frames` frames at `rate`
/// whose frame `flash_at` is white (all others black), with a WAV of the same length whose
/// 1 kHz beep starts at `sample_at(flash_at / rate)`, on `t1` and `t2`. Every unit is a whole
/// number of frames and of samples, so every flash is on the output's frame grid.
struct Sync {
    rate: Rational,
    unit_frames: u32,
    units: u32,
    flash_at: u32,
}

impl Sync {
    fn unit(&self) -> Rational {
        Rational::from_int(i64::from(self.unit_frames))
            .checked_div(self.rate)
            .unwrap()
    }

    fn unit_samples(&self) -> usize {
        let s = self.unit().checked_mul(Rational::from_int(48_000)).unwrap();
        assert_eq!(s.den(), 1, "a unit is a whole number of samples");
        s.num() as usize
    }

    /// The clip: AV1 in MP4.
    fn clip_file(&self, path: &Path) {
        av1_clip(path, SIZE, self.rate, self.unit_frames, |i| {
            sync_picture(SIZE.width, SIZE.height, i == self.flash_at)
        });
    }

    /// The beep's first sample in a unit.
    fn beep_sample(&self) -> usize {
        let t = Rational::from_int(i64::from(self.flash_at))
            .checked_div(self.rate)
            .unwrap();
        audio_sample_at(t).unwrap() as usize
    }

    fn wav_file(&self, path: &Path) {
        let mut pcm = vec![0f32; 2 * self.unit_samples()];
        beep(&mut pcm, 2, self.beep_sample(), 4_800, 48_000, 0.25);
        std::fs::write(path, wav(&pcm, 2, 48_000, WavFormat::F32, None)).unwrap();
    }

    fn project(&self, root: &Path) -> Project {
        let (v, a) = (root.join("flash.mp4"), root.join("beep.wav"));
        self.clip_file(&v);
        self.wav_file(&a);
        let u = self.unit();
        let mut ops = vec![
            Media {
                handle: "$v",
                path: &v,
                duration: u,
                video: Some((SIZE, self.rate, None)),
                audio: false,
            }
            .op(),
            audio_asset("$a", &a, u),
        ];
        for k in 0..self.units {
            let at = u.checked_mul(Rational::from_int(i64::from(k))).unwrap();
            ops.push(clip(&format!("$v{k}"), "t1", at, u, "$v", q("0")));
            ops.push(clip(&format!("$a{k}"), "t2", at, u, "$a", q("0")));
        }
        let p = project(self.rate, SIZE, ops);
        assert!(!asset_id(&p, &v).is_empty());
        p
    }

    /// The end of the programme.
    fn end(&self) -> Rational {
        self.unit()
            .checked_mul(Rational::from_int(i64::from(self.units)))
            .unwrap()
    }
}

/// One flash/beep pair as decoded.
#[derive(Debug)]
struct Pair {
    frame: usize,
    onset: usize,
    /// The beep's onset minus the flash frame's start, in seconds.
    offset: f64,
}

/// Renders `s` from `from` frames into it to its end and measures every pair: the flash frames
/// and the beep onsets each exactly one per unit, in order; answers the pairs.
fn sync_pairs(row: &str, s: &Sync, from_frames: u32) -> Vec<Pair> {
    let (_d, root) = dir();
    let p = s.project(&root);
    let from = Rational::from_int(i64::from(from_frames))
        .checked_div(s.rate)
        .unwrap();
    let params = params(&p, "av1-web", from, s.end());
    let (job, report) = render(&p, &params);
    let out = job.out().join("export.mp4");
    let r = range(&p, from, s.end());
    let mut means = Vec::new();
    let n = each_frame(&out, |_, f| means.push(mean_luma(&f.y)));
    assert_eq!(n as u64, r.frames, "{row}: N frames");
    let flashes = flash_frames(&means);
    let audio = decoded_audio(&out);
    assert_eq!(audio.len() as u64, r.samples, "{row}: the range's samples");
    let onsets = beep_onsets(&audio.l, s.unit_samples() / 2);
    assert_eq!(flashes.len(), s.units as usize, "{row}: one flash a unit");
    assert_eq!(
        onsets.len(),
        s.units as usize,
        "{row}: one beep a unit: {onsets:?}"
    );
    let frame = Rational::from_int(1).checked_div(s.rate).unwrap();
    let frame_s = frame.num() as f64 / frame.den() as f64;
    let pairs: Vec<Pair> = flashes
        .iter()
        .zip(&onsets)
        .enumerate()
        .map(|(k, (&f, &o))| {
            let want = k * s.unit_frames as usize + s.flash_at as usize - from_frames as usize;
            assert_eq!(f, want, "{row}: unit {k}'s flash frame");
            Pair {
                frame: f,
                onset: o,
                offset: o as f64 / 48_000.0 - f as f64 * frame_s,
            }
        })
        .collect();
    let worst = pairs.iter().map(|p| p.offset.abs()).fold(0.0, f64::max);
    let ms = |p: &Pair| p.offset * 1e3;
    eprintln!(
        "A1 {row}: {} pairs over {} frames, offset start {:+.4} ms, middle {:+.4} ms, end \
         {:+.4} ms, worst {:.4} ms (report avOffsetSamples {})",
        pairs.len(),
        r.frames,
        ms(&pairs[0]),
        ms(&pairs[pairs.len() / 2]),
        ms(&pairs[pairs.len() - 1]),
        worst * 1e3,
        report.av_offset_samples
    );
    pairs
}

/// Asserts the start, middle and end pairs (and every other) within 1 ms.
fn within_1ms(row: &str, pairs: &[Pair]) {
    for (k, p) in pairs.iter().enumerate() {
        assert!(
            p.offset.abs() <= AV_MAX_S,
            "{row}: pair {k} (frame {}, onset {}): A/V offset {:.4} ms (≤ 1 ms)",
            p.frame,
            p.onset,
            p.offset * 1e3
        );
    }
}

/// 29.97 fps, units of 60 frames (2.002 s, 96 096 samples), the flash on frame 13 of each, the
/// range from frame 7: three pairs in 6 s, or 300 (10 min) with `FIN_LONG_TESTS=1`.
#[test]
fn av_start_offset_le_1ms() {
    if !gpu_or_skip("av_start_offset_le_1ms") {
        return;
    }
    let units = if long_tests() { 300 } else { 3 };
    let s = Sync {
        rate: q("30000/1001"),
        unit_frames: 60,
        units,
        flash_at: 13,
    };
    let pairs = sync_pairs("av_start_offset", &s, 7);
    within_1ms("av_start_offset", &pairs);
}

/// An hour at 29.97 fps (units of 300 frames, 10.01 s): every pair within 1 ms, the last as
/// the first. `FIN_LONG_TESTS=1` runs it; `FIN_LONG_TEST_SECS` sets a shorter programme.
#[test]
fn ntsc_hour_no_drift() {
    if !long_tests() {
        eprintln!("ntsc_hour_no_drift: skipped, set FIN_LONG_TESTS=1 (Task 22 runs it)");
        return;
    }
    if !gpu_or_skip("ntsc_hour_no_drift") {
        return;
    }
    let secs: f64 = std::env::var("FIN_LONG_TEST_SECS")
        .map(|v| v.parse().unwrap())
        .unwrap_or(3600.0);
    let s = Sync {
        rate: q("30000/1001"),
        unit_frames: 300,
        units: (secs / 10.01).ceil() as u32,
        flash_at: 13,
    };
    let pairs = sync_pairs("ntsc_hour", &s, 7);
    within_1ms("ntsc_hour", &pairs);
    let (first, last) = (&pairs[0], &pairs[pairs.len() - 1]);
    assert!(
        (last.offset - first.offset).abs() <= AV_MAX_S,
        "drift {:.4} ms",
        (last.offset - first.offset) * 1e3
    );
}

/// `mixDigest` (BLAKE3 over the post-limiter `f32` handed to the encoder) of a programme of PCM
/// sources only: a 24-bit WAV and a 16-bit FLAC overlapping on two tracks, normalised to
/// −14 LUFS by `av1-web`. The mix is A0-exact given the same decoded sources, so the value is
/// pinned (the test's own rebuild of pass 2 gives the same digest, so the value is the mix, not an
/// artefact of the worker). 6E Task 22 measured the same value on Linux x86_64, macOS arm64 and
/// Windows x86_64, so one pin covers all three; another target only prints its digest.
#[test]
fn mix_digest_equal_for_pcm_sources() {
    const PINNED: &str = "f4636d184dc31345235827d5ccd58ff5d2833d029f645f32f6923d76f7e7025e";
    if !gpu_or_skip("mix_digest_equal_for_pcm_sources") {
        return;
    }
    let (_d, root) = dir();
    let (wav_path, flac_path) = (root.join("tone.wav"), root.join("noise.flac"));
    // Both generated with libm (`fin-audio`'s signals), so the files are the same bytes on
    // every OS and only the mix is under test.
    let tone: Vec<f32> = (sine(440.0, -14.0, 3.0, 48_000).into_iter())
        .flat_map(|v| [v, -v])
        .collect();
    std::fs::write(&wav_path, wav(&tone, 2, 48_000, WavFormat::Pcm24, None)).unwrap();
    let noise = interleave(&full_band(3.0));
    std::fs::write(&flac_path, flac(&noise, 2, 48_000, 16, 4096)).unwrap();
    let p = project(
        q("30"),
        SIZE,
        vec![
            audio_asset("$a", &wav_path, q("3")),
            audio_asset("$b", &flac_path, q("3")),
            audio_track(),
            clip("$s1", "t2", q("0"), q("3"), "$a", q("0")),
            clip("$s2", "$t3", q("1"), q("2"), "$b", q("1/2")),
        ],
    );
    let params = params(&p, "av1-web", q("1/3"), q("3"));
    let (_job, report) = render(&p, &params);
    // The rebuild asserts the report's digest is the mix it computes.
    let mix = pass2(&p, &params, &sources(&p), &report);
    assert_eq!(mix.len(), 128_000);
    eprintln!("A1 mix_digest: {}", report.digests.mix);
    let measured = cfg!(any(
        all(target_os = "linux", target_arch = "x86_64"),
        all(target_os = "macos", target_arch = "aarch64"),
        all(windows, target_arch = "x86_64"),
    ));
    if measured {
        assert_eq!(report.digests.mix, PINNED);
    } else {
        eprintln!("mix_digest_equal_for_pcm_sources: no measured value for this target yet");
    }
}

/// Media Foundation's AAC (Windows) at the stereo bitrates from the test template's 192 kb/s
/// up to the master templates' 320 kb/s, each within its own bound, ±0.15 LU.
#[cfg(windows)]
#[test]
fn a1_aac_mf() {
    if !platform_gpu_or_skip("a1_aac_mf") {
        return;
    }
    let (_d, root) = dir();
    let p = noise_project(&root);
    for kbps in [192, 256, 320] {
        let mut params = params(&p, "test-av1-aac", q("1/3"), q("2"));
        params.template.audio.bitrate = kbps * 1000;
        let (job, report) = render(&p, &params);
        assert_eq!(report.audio.encoder, "mediafoundation");
        assert_eq!(report.audio.bitrate, kbps * 1000);
        let row = format!("aac_mf {kbps} kb/s");
        a1(&row, &p, &params, &job.out().join("export.mp4"), &report);
    }
}

/// Every other encoder keeps A1's ±0.1 LU; only Media Foundation's AAC is wider.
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

/// The export's AAC priming is Media Foundation's measured one (0: the MFT's first packet holds
/// the first samples), the edit list says so, and the decoded track is the range exactly.
#[cfg(windows)]
#[test]
fn aac_mf_priming_exact() {
    if !platform_gpu_or_skip("aac_mf_priming_exact") {
        return;
    }
    priming_exact("mediafoundation", 0);
}

/// AudioToolbox's AAC (macOS, 6C Task 15) at the test template's 192 kb/s and the master
/// templates' 320 kb/s, each within A1's ±0.1 LU: only Media Foundation's AAC is wider.
#[cfg(target_os = "macos")]
#[test]
fn a1_aac_audiotoolbox() {
    if !platform_gpu_or_skip("a1_aac_audiotoolbox") {
        return;
    }
    let (_d, root) = dir();
    let p = noise_project(&root);
    for kbps in [192, 320] {
        let mut params = params(&p, "test-av1-aac", q("1/3"), q("2"));
        params.template.audio.bitrate = kbps * 1000;
        let (job, report) = render(&p, &params);
        assert_eq!(report.audio.encoder, "audiotoolbox");
        assert_eq!(report.audio.bitrate, kbps * 1000);
        assert_eq!(a1_lu(report.audio.codec, &report.audio.encoder), A1_LU);
        let row = format!("aac_audiotoolbox {kbps} kb/s");
        a1(&row, &p, &params, &job.out().join("export.mp4"), &report);
    }
}

/// The export's AAC priming is AudioToolbox's 2112 samples (`kAudioConverterPrimeInfo`'s
/// leading frames, the AAC-LC encoder's whole delay), the edit list starts the track there,
/// and the decoded track is the range exactly.
#[cfg(target_os = "macos")]
#[test]
fn aac_audiotoolbox_priming_exact() {
    if !platform_gpu_or_skip("aac_audiotoolbox_priming_exact") {
        return;
    }
    priming_exact("audiotoolbox", 2112);
}

/// An export of the test template's AAC through `encoder`: its priming is `priming` in the
/// report and in the edit list's media time, the padding under one packet, the decoded track
/// the range exactly.
#[cfg(any(windows, target_os = "macos"))]
fn priming_exact(encoder: &str, priming: u32) {
    let (_d, root) = dir();
    let p = noise_project(&root);
    let params = params(&p, "test-av1-aac", q("0"), q("1"));
    let (job, report) = render(&p, &params);
    assert_eq!(
        (report.audio.encoder.as_str(), report.audio.priming),
        (encoder, priming)
    );
    let out = job.out().join("export.mp4");
    let d = fin_container::Demuxer::open(std::fs::File::open(&out).unwrap(), &Default::default())
        .unwrap();
    let a = d.info().audio.clone().unwrap();
    assert_eq!(a.priming, priming, "the edit's media time");
    assert!(a.padding < 1024, "{a:?}");
    let samples = range(&p, params.from, params.to).samples;
    assert_eq!(
        decoded_audio(&out).len() as u64,
        samples,
        "the decoded track is the range"
    );
}
