//! The export's encode pipeline (plan 6E Task 11) over synthetic frames: SVT-AV1 for real (the
//! file's structure, `moov` first, the interleave, frame ids after a restart) and
//! `fin-codecs`' fakes for what a real encoder cannot be made to do (hang, run on a GPU,
//! reorder, be slow).
// Fixtures are written and opened by path (`clippy-allow.json`: `fin-workers/src` tests).
#![allow(clippy::disallowed_methods)]

use std::collections::BTreeMap;
use std::io::Cursor;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use fin_audio::PcmSource;
use fin_codecs::audio::{AudioLimits, AudioReader};
use fin_codecs::av1::SvtBackend;
use fin_codecs::testing::fake::{EncodeBehaviour, FakeEncoderBackend, H264Script};
use fin_codecs::{DecoderBackend, EncoderBackend, FrameReader};
use fin_compositor::Nv12Frame;
use fin_container::{Demuxer, Limits};
use fin_core::eval::AudioPlan;
use fin_jobs::JobError;
use fin_media::VideoCodec;
use fin_media::colour::{Matrix, Primaries, Range, Transfer};
use fin_media::export::template::find;
use fin_media::jobs::render::RenderRange;
use fin_media::jobs::{QUALITY_CHECK_VERSION, QualifiedAdapter};
use fin_media::testing::{pattern, read_id_y};
use fin_shm::JobDir;

use super::*;
use crate::media::encode_pipeline::timing;
use crate::media::job_error;
use crate::media::mix_sources::MixSources;
use crate::media::render_audio::{AudioCtl, AudioPhase, ExportAudio, export_audio};
use crate::media::render_pipeline::{FrameSource, QUEUE, VideoCtl, VideoOut, run};

// ---------------------------------------------------------------------------------------------
// Fixtures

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

/// `[0, secs)` of a 30 fps timeline.
fn range(secs: i64) -> RenderRange {
    let to = Rational::from_int(secs);
    RenderRange::of(Rational::zero(), to, Rational::from_int(30), to).unwrap()
}

/// A silent timeline's audio for `range`, encoded as `t` says (Task 9's path).
fn audio(j: &JobDir, t: &FormatTemplate, range: &RenderRange) -> AudioPackets {
    struct Silent;
    impl MixSources for Silent {
        fn open(
            &mut self,
            plan: &AudioPlan,
        ) -> Result<(AudioPlan, BTreeMap<String, Box<dyn PcmSource>>), CoreError> {
            Ok((plan.clone(), BTreeMap::new()))
        }
    }
    struct Quiet;
    impl AudioCtl for Quiet {
        fn cancelled(&mut self) -> bool {
            false
        }
        fn progress(&mut self, _: AudioPhase, _: u64, _: u64) {}
    }
    let plan = AudioPlan {
        timeline: "tl1".into(),
        from: range.from,
        to: range.to,
        items: vec![],
    };
    let a = ExportAudio {
        plan: &plan,
        range,
        template: t,
        purpose: RenderPurpose::Export,
    };
    export_audio(&a, &mut Silent, j, &mut Quiet)
        .unwrap()
        .packets
}

fn mux<'a>(j: &JobDir, range: &RenderRange, audio: Option<&'a AudioPackets>) -> ExportMux<'a> {
    let (timescale, tick) = timing(range.rate).unwrap();
    ExportMux {
        path: j.output().join("export.mp4"),
        track: Track {
            timescale,
            tick,
            colour: ColourTags::BT709,
            table: None,
        },
        reserve: ExportMux::reserve_for(range.frames, audio),
        audio,
        qualified: &[],
    }
}

/// Frame-id pattern frames (or one constant frame, `flat`), counted.
struct Pattern {
    size: Size,
    n: u64,
    flat: bool,
    rendered: Vec<u64>,
    restarts: u32,
}

impl Pattern {
    fn new(size: Size, n: u64) -> Pattern {
        Pattern {
            size,
            n,
            flat: false,
            rendered: Vec::new(),
            restarts: 0,
        }
    }
}

fn nv12(n: u64, size: Size) -> Nv12Frame {
    let p = pattern(n as u32, size.width, size.height, 7);
    let uv = p.u.iter().zip(&p.v).flat_map(|(u, v)| [*u, *v]).collect();
    Nv12Frame { size, y: p.y, uv }
}

impl FrameSource for Pattern {
    fn frames(&self) -> u64 {
        self.n
    }

    fn render(&mut self, n: u64) -> Result<Nv12Frame, JobError> {
        self.rendered.push(n);
        if self.flat {
            let (w, h) = (self.size.width as usize, self.size.height as usize);
            return Ok(Nv12Frame {
                size: self.size,
                y: vec![16; w * h],
                uv: vec![128; w * h / 2],
            });
        }
        Ok(nv12(n, self.size))
    }

    fn restart(&mut self) {
        self.restarts += 1;
    }
}

#[derive(Default)]
struct Ctl {
    reports: Vec<(u64, u64, Instant)>,
    cancel: Option<Arc<AtomicBool>>,
}

impl VideoCtl for Ctl {
    fn cancelled(&mut self) -> bool {
        self.cancel
            .as_ref()
            .is_some_and(|c| c.load(Ordering::SeqCst))
    }

    fn progress(&mut self, done: u64, total: u64) {
        self.reports.push((done, total, Instant::now()));
    }
}

fn probe(encoders: Vec<Arc<dyn EncoderBackend>>) -> ProbeResult {
    ProbeResult::new(Vec::<Arc<dyn DecoderBackend>>::new(), encoders)
}

/// Opens the export's encoder (`deadline`: a shorter `ENCODER_HUNG` deadline, for the fakes)
/// and runs the pipeline.
fn export(
    caps: &ProbeResult,
    cfg: &EncoderConfig,
    mux: &ExportMux<'_>,
    src: &mut Pattern,
    ctl: &mut Ctl,
    deadline: Option<Duration>,
) -> Result<VideoOut, JobError> {
    let mut s = open(cfg, caps).map_err(job_error)?;
    if let Some(d) = deadline {
        s = s.with_hang_deadline(d);
    }
    run(src, s, cfg, mux, ctl)
}

/// The top-level boxes of an MP4, in file order.
fn top_boxes(bytes: &[u8]) -> Vec<String> {
    let mut at = 0usize;
    let mut out = Vec::new();
    while at + 8 <= bytes.len() {
        let size = u32::from_be_bytes(bytes[at..at + 4].try_into().unwrap()) as usize;
        out.push(String::from_utf8_lossy(&bytes[at + 4..at + 8]).into_owned());
        let size = if size == 1 {
            u64::from_be_bytes(bytes[at + 8..at + 16].try_into().unwrap()) as usize
        } else {
            size
        };
        assert!(size >= 8, "a box of {size} bytes");
        at += size;
    }
    out
}

fn moov_first(bytes: &[u8]) {
    let top = top_boxes(bytes);
    assert_eq!(top[0], "ftyp", "{top:?}");
    let moov = top.iter().position(|b| b == "moov").expect("a moov");
    let mdat = top.iter().position(|b| b == "mdat").expect("an mdat");
    assert!(moov < mdat, "moov before mdat: {top:?}");
    assert_eq!(top.iter().filter(|b| *b == "moov").count(), 1, "{top:?}");
}

/// The decoded frame ids, in presentation order.
fn frame_ids(bytes: &[u8]) -> Vec<Option<u32>> {
    let mut r = FrameReader::open(
        Cursor::new(bytes.to_vec()),
        &Limits::default(),
        &ProbeResult::software_only(),
    )
    .unwrap();
    let n = r.table().len();
    (0..n)
        .map(|i| {
            let f = r.frame(i).unwrap();
            let p = &f.planes[0];
            let y: Vec<u8> = (0..p.height as usize)
                .flat_map(|row| p.data[row * p.stride..row * p.stride + p.width as usize].to_vec())
                .collect();
            read_id_y(&y, p.width, p.height)
        })
        .collect()
}

/// Decoded interleaved samples of the file's audio track (its edit list applied).
fn decoded_audio(bytes: &[u8]) -> usize {
    let mut rd = AudioReader::open(Cursor::new(bytes.to_vec()), &AudioLimits::default()).unwrap();
    let mut n = 0;
    while let Some(d) = rd.next().unwrap() {
        assert_eq!(d.layout.channels(), 2);
        n += d.interleaved.len();
    }
    n
}

const SMALL: Size = Size {
    width: 256,
    height: 144,
};

// ---------------------------------------------------------------------------------------------
// The configuration

#[test]
fn export_config_is_the_templates() {
    let t = find("av1-web").unwrap();
    let c = export_config(t, SMALL, Rational::from_int(30), RenderPurpose::Export).unwrap();
    assert_eq!(c.codec, VideoCodec::Av1);
    assert_eq!(c.purpose, EncodePurpose::Export);
    assert_eq!(c.gop.key_every_frames, 60, "2 s at 30 fps");
    assert!(c.gop.closed && !c.gop.b_frames && !c.gop.intra_only);
    assert_eq!(
        c.rc,
        RateControl::Vbr {
            bps: fit::bitrate(t, SMALL, Rational::from_int(30))
        }
    );
    assert_eq!(c.preset, Some(EXPORT_PRESET));
    assert_eq!(c.colour, ColourTags::BT709);
    assert!(c.threads >= 1);
    let q = export_config(t, SMALL, Rational::from_int(30), RenderPurpose::QaRender).unwrap();
    assert_eq!(q.purpose, EncodePurpose::QaRender);
    // A longer deadline than a proxy's (Task 4: 4 s at 30 fps trips under load).
    assert_eq!(c.hang_deadline(), fin_codecs::EXPORT_HANG_FLOOR);
    // round(seconds × rate), halves up, at least 1.
    let ntsc = Rational::new(30_000, 1_001).unwrap();
    assert_eq!(gop_frames(1000, ntsc).unwrap(), 30);
    assert_eq!(gop_frames(2000, ntsc).unwrap(), 60);
    assert_eq!(gop_frames(500, Rational::from_int(25)).unwrap(), 13);
    assert_eq!(gop_frames(1, Rational::from_int(24)).unwrap(), 1);
}

/// Review finding 2 (6E Task 33; the judge's ruling: an export never signals a level its stream
/// breaks): the mux holds every H.264 export to the level its own `avcC` record signals, at the
/// mux's decode times, whatever the encoder (a scripted one here, as Media Foundation's or
/// VideoToolbox's). A second of the social template (1080 × 1920 at 30 fps, High 4.0): small
/// packets are written whole; an IDR of 7 Mbit (past 4.0's MinCR limit of 6,266,880 bits for
/// access unit 0) fails `ENCODE_FAILED {reason: level, limit: minCr}` with 4.1 as the level that
/// fits, and packets of 2 Mbit (60 Mbit in a second, past 25 Mb/s through 31.25 Mbit) fail on the
/// reference decoder (`limit: hrd`); each stops where it breaks the level and leaves no file.
#[test]
fn an_h264_export_past_its_level_fails_at_the_mux() {
    let t = find("social-9x16-1080p").unwrap();
    let size = Size::new(1080, 1920);
    let cfg = export_config(t, size, Rational::from_int(30), RenderPurpose::Export).unwrap();
    let (j, r) = (job(), range(1));
    let m = mux(&j.job, &r, None);
    let export_of = |sizes: Vec<usize>| {
        let script = H264Script {
            profile_idc: 100,
            level_idc: 40,
            sizes,
        };
        let fake = FakeEncoderBackend::new("mf-ms", false, &[VideoCodec::H264]).scripting(script);
        let sent = fake.frames.clone();
        let caps = probe(vec![fake.arc()]);
        let r = export(
            &caps,
            &cfg,
            &m,
            &mut Pattern::new(size, 30),
            &mut Ctl::default(),
            None,
        );
        (r, sent.load(Ordering::SeqCst))
    };
    let (r, sent) = export_of(vec![6_250]);
    r.unwrap();
    assert_eq!(sent, 30);
    assert!(m.path.exists(), "a stream within 4.0 is written");
    // Review of e9887ebe5, finding 2: the export stops at the access unit that breaks the level
    // (the first), not at the end of the stream: the encoder's own thread may take a frame or
    // two before that packet is back (`hung.rs`), where the check at the end sent all 30.
    let (r, sent) = export_of(vec![875_000, 6_250]);
    let e = r.unwrap_err();
    assert!(sent < 10, "stopped at access unit 0, {sent} frames sent");
    assert_eq!(
        (
            e.code.as_str(),
            &e.details["reason"],
            &e.details["level"],
            &e.details["limit"]
        ),
        (
            "ENCODE_FAILED",
            &json!("level"),
            &json!("4.0"),
            &json!("minCr")
        ),
        "{e:?}"
    );
    assert_eq!(
        (&e.details["fits"], &e.details["accessUnit"]),
        (&json!("4.1"), &json!(0))
    );
    assert!(
        e.details["fix"].as_str().unwrap_or("").contains("av1-web"),
        "{e:?}"
    );
    assert!(!m.path.exists(), "no file claiming 4.0");
    let (r, sent) = export_of(vec![250_000]);
    let e = r.unwrap_err();
    assert_eq!(e.details["accessUnit"], json!(26), "{e:?}");
    assert!(sent < 30, "stopped at the underflow, {sent} frames sent");
    assert_eq!(
        (&e.details["reason"], &e.details["limit"]),
        (&json!("level"), &json!("hrd"))
    );
    assert!(
        e.details["worstSecondBits"].as_u64().unwrap() >= 50_000_000,
        "{e:?}"
    );
    assert!(!m.path.exists(), "no file claiming 4.0");
}

// ---------------------------------------------------------------------------------------------
// SVT-AV1

fn av1_export(
    template: &str,
    reserve: Option<u64>,
    threads: Option<u32>,
    secs: i64,
) -> (Vec<u8>, u64, u64) {
    let j = job();
    let t = find(template).unwrap();
    let rg = range(secs);
    let a = audio(&j.job, t, &rg);
    let mut cfg = export_config(t, SMALL, rg.rate, RenderPurpose::Export).unwrap();
    if let Some(n) = threads {
        cfg.threads = n;
    }
    let mut m = mux(&j.job, &rg, Some(&a));
    if let Some(r) = reserve {
        m.reserve = r;
    }
    let mut src = Pattern::new(SMALL, rg.frames);
    let out = export(
        &ProbeResult::software_only(),
        &cfg,
        &m,
        &mut src,
        &mut Ctl::default(),
        None,
    )
    .unwrap();
    assert_eq!(out.encoded.entry.name, "svt-av1");
    assert!(out.encoded.fell_back.is_empty());
    assert_eq!(out.encoded.passes, 1);
    assert_eq!(out.encoded.frames, rg.frames);
    // The first and last frames sent are kept for verification (Task 12).
    assert_eq!(out.first, nv12(0, SMALL));
    assert_eq!(out.last, nv12(rg.frames - 1, SMALL));
    (std::fs::read(&m.path).unwrap(), rg.frames, rg.samples)
}

fn structure(template: &str) {
    let (bytes, n, samples) = av1_export(template, None, None, 1);
    moov_first(&bytes);
    let d = Demuxer::open(Cursor::new(bytes.clone()), &Limits::default()).unwrap();
    let v = d.video().unwrap();
    assert_eq!(v.params.codec, VideoCodec::Av1);
    assert_eq!(v.coded, SMALL);
    assert_eq!(v.table.len() as u64, n);
    assert!(
        v.table
            .frames()
            .iter()
            .enumerate()
            .all(|(i, f)| f.pts == i as i64 * 1000),
        "frame i at i / rate"
    );
    let c = v.colour;
    assert_eq!(
        (c.primaries, c.transfer, c.matrix, c.range),
        (
            Primaries::Bt709,
            Transfer::Bt709,
            Matrix::Bt709,
            Range::Limited
        ),
        "colr nclx 1/1/1, limited"
    );
    assert_eq!(d.audio().unwrap().timescale, 48_000);
    // The edit list presents exactly the range's samples after the priming.
    assert_eq!(decoded_audio(&bytes) as u64, 2 * samples);
    let ids = frame_ids(&bytes);
    assert_eq!(ids, (0..n as u32).map(Some).collect::<Vec<_>>());
}

#[test]
fn export_av1_opus_mp4_structure() {
    structure("av1-web");
}

/// The Linux AAC path (`test-av1-aac`, Decision 4) muxes the same way. Linux only: vo-aacenc
/// is in no other build (macOS and Windows encode AAC through the OS, 6C Tasks 15–17), as
/// `fin-codecs/tests/audio_aac_linux.rs` is.
#[cfg(target_os = "linux")]
#[test]
fn export_av1_aac_mp4_structure() {
    structure("test-av1-aac");
}

#[test]
fn moov_reserve_overflow_moves_media() {
    // One thread: SVT-AV1's output then depends on its input only, so the two files carry the
    // same samples.
    let (roomy, ..) = av1_export("av1-web", None, Some(1), 1);
    let (tight, ..) = av1_export("av1-web", Some(64), Some(1), 1);
    moov_first(&tight);
    let samples = |bytes: &[u8]| {
        let mut d = Demuxer::open(Cursor::new(bytes.to_vec()), &Limits::default()).unwrap();
        let (v, a) = (d.video().unwrap().clone(), d.audio().unwrap().clone());
        let mut out = Vec::new();
        let mut buf = Vec::new();
        for i in 0..v.table.len() as u32 {
            d.read_sample(v.track, i, &mut buf).unwrap();
            out.push(buf.clone());
        }
        for i in 0..a.sample_count() as u32 {
            d.read_sample(a.track, i, &mut buf).unwrap();
            out.push(buf.clone());
        }
        out
    };
    assert_eq!(samples(&roomy), samples(&tight));
}

/// The packets reach the muxer interleaved by time (each audio packet once the video has
/// reached its start, `AudioMux`), and the muxer writes one chunk a second per track (spec
/// §6.1, unchanged: proxies stay byte-identical), so in file order an audio packet is never
/// further than one chunk and one video frame from the video before it.
#[test]
fn interleave_by_time() {
    let (bytes, n, _) = av1_export("av1-web", None, None, 3);
    let d = Demuxer::open(Cursor::new(bytes), &Limits::default()).unwrap();
    let v = d.video().unwrap();
    let a = d.audio().unwrap();
    let offsets: Vec<u64> = (0..v.sample_count())
        .map(|i| v.sample(i).unwrap().offset)
        .collect();
    // In 48 kHz samples: a video frame is 1600, a chunk 48,000.
    let (frame, chunk) = (1600i64, 48_000i64);
    let mut chunks_seen = std::collections::BTreeSet::new();
    for k in 0..a.sample_count() {
        let s = a.sample(k).unwrap();
        if s.dts >= n as i64 * frame {
            continue; // the tail after the last frame
        }
        let before = offsets.iter().filter(|o| **o < s.offset).count() as i64;
        chunks_seen.insert(before);
        let lead = before * frame - s.dts;
        assert!(
            (-frame..=chunk + frame + i64::from(s.duration)).contains(&lead),
            "audio packet {k} at {} sits after {before} video frames",
            s.dts
        );
    }
    // Three seconds: the audio is in three places between the video, not all at the end.
    assert!(chunks_seen.len() >= 3, "{chunks_seen:?}");
}

/// A fake **AV1** encoder that hangs, tried first (as a hardware one), then SVT-AV1: the
/// render starts over and the file is SVT-AV1's alone. `fin_media::backend::BACKENDS` lists no
/// `os` AV1 encoder, so the fake takes SVT-AV1's entry (software) and ranks first as hardware.
/// An H.264 encoder in the probe is never a fallback for AV1.
#[test]
fn hang_restarts_from_zero_with_next_candidate() {
    let j = job();
    let t = find("av1-web").unwrap();
    let rg = range(1);
    let a = audio(&j.job, t, &rg);
    let cfg = export_config(t, SMALL, rg.rate, RenderPurpose::Export).unwrap();
    let hung = FakeEncoderBackend::new("svt-av1", true, &[VideoCodec::Av1])
        .behaving(EncodeBehaviour::HangAfter(5))
        .arc();
    let h264 = FakeEncoderBackend::new("mf-ms", false, &[VideoCodec::H264]).arc();
    let caps = probe(vec![h264.clone(), Arc::new(SvtBackend), hung.clone()]);
    let plan = [QualifiedEncoder {
        codec: VideoCodec::Av1,
        ..qualified("svt-av1")
    }];
    let mut m = mux(&j.job, &rg, Some(&a));
    // The hardware fake is the plan's (a pass on unlisted hardware is refused, `vouch`).
    m.qualified = &plan;
    let mut src = Pattern::new(SMALL, rg.frames);
    let out = export(
        &caps,
        &cfg,
        &m,
        &mut src,
        &mut Ctl::default(),
        Some(Duration::from_secs(5)),
    )
    .unwrap();
    assert_eq!(hung.opened.load(Ordering::SeqCst), 1);
    assert_eq!(
        h264.opened.load(Ordering::SeqCst),
        0,
        "never crosses codecs"
    );
    assert_eq!(out.encoded.entry.name, "svt-av1");
    assert!(!out.encoded.hw, "the real SVT-AV1 wrote the file");
    assert_eq!(
        out.encoded.fell_back,
        vec![FellBack {
            from: "svt-av1".into(),
            to: "svt-av1".into(),
            code: "ENCODER_HUNG".into(),
        }]
    );
    assert_eq!(out.encoded.passes, 2);
    assert_eq!(src.restarts, 1);
    let n = rg.frames;
    assert_eq!(
        src.rendered[src.rendered.len() - n as usize..],
        (0..n).collect::<Vec<_>>()[..],
        "rendered again from frame 0"
    );
    let bytes = std::fs::read(&m.path).unwrap();
    moov_first(&bytes);
    let d = Demuxer::open(Cursor::new(bytes.clone()), &Limits::default()).unwrap();
    assert_eq!(d.video().unwrap().params.codec, VideoCodec::Av1);
    assert_eq!(d.audio().unwrap().sample_count(), a.len(), "the audio once");
    assert_eq!(decoded_audio(&bytes) as u64, 2 * rg.samples);
    assert_eq!(
        frame_ids(&bytes),
        (0..n as u32).map(Some).collect::<Vec<_>>()
    );
}

/// The same move between two H.264 encoders (fakes): `fellBack` names both.
#[test]
fn hang_falls_back_within_h264() {
    let j = job();
    let t = find("social-9x16-1080p").unwrap();
    let rg = range(1);
    let size = Size::new(64, 64);
    let cfg = export_config(t, size, rg.rate, RenderPurpose::Export).unwrap();
    let vt = FakeEncoderBackend::new("videotoolbox", true, &[VideoCodec::H264])
        .behaving(EncodeBehaviour::HangAfter(3))
        .arc();
    let ms = FakeEncoderBackend::new("mf-ms", false, &[VideoCodec::H264]).arc();
    let caps = probe(vec![ms, vt]);
    let plan = [QualifiedEncoder {
        codec: VideoCodec::H264,
        ..qualified("videotoolbox")
    }];
    let mut m = mux(&j.job, &rg, None);
    // The hardware fake is the plan's (a pass on unlisted hardware is refused, `vouch`).
    m.qualified = &plan;
    let mut src = Pattern::new(size, rg.frames);
    src.flat = true;
    let out = export(
        &caps,
        &cfg,
        &m,
        &mut src,
        &mut Ctl::default(),
        Some(Duration::from_secs(2)),
    )
    .unwrap();
    assert_eq!(out.encoded.entry.name, "mf-ms");
    assert_eq!(out.encoded.fell_back[0].from, "videotoolbox");
    assert_eq!(out.encoded.fell_back[0].to, "mf-ms");
    assert_eq!(out.encoded.fell_back[0].code, "ENCODER_HUNG");
    let d = Demuxer::open(
        Cursor::new(std::fs::read(&m.path).unwrap()),
        &Limits::default(),
    )
    .unwrap();
    assert_eq!(d.video().unwrap().table.len() as u64, rg.frames);
}

#[test]
fn hang_without_candidate_fails_encoder_hung() {
    let j = job();
    let t = find("av1-web").unwrap();
    let rg = range(1);
    let cfg = export_config(t, SMALL, rg.rate, RenderPurpose::Export).unwrap();
    let hung = FakeEncoderBackend::new("svt-av1", true, &[VideoCodec::Av1])
        .behaving(EncodeBehaviour::HangAfter(5))
        .arc();
    let plan = [QualifiedEncoder {
        codec: VideoCodec::Av1,
        ..qualified("svt-av1")
    }];
    let mut m = mux(&j.job, &rg, None);
    // The hardware fake is the plan's (a pass on unlisted hardware is refused, `vouch`).
    m.qualified = &plan;
    let mut src = Pattern::new(SMALL, rg.frames);
    let e = export(
        &probe(vec![hung]),
        &cfg,
        &m,
        &mut src,
        &mut Ctl::default(),
        Some(Duration::from_secs(2)),
    )
    .unwrap_err();
    assert_eq!(e.code, "ENCODER_HUNG");
    assert_eq!(e.details["backend"], "svt-av1");
    assert!(!m.path.exists(), "no partial export left in out/");
}

/// macOS (6E Task 20): VideoToolbox is the only H.264 encoder this machine's export may open,
/// so a hang in it has nowhere to go: `ENCODER_HUNG`, never another codec (an export never
/// switches codec). The machine's own encoders, VideoToolbox's replaced by a fake under its
/// name that hangs and SVT-AV1's by one that counts its opens.
#[cfg(target_os = "macos")]
#[test]
fn vt_hang_falls_back_none_left() {
    use fin_media::backend::encoder_allowed;
    use fin_media::jobs::Profile;
    let machine = fin_codecs::probe::backends();
    let h264: Vec<&str> = (machine.encoder_candidates(VideoCodec::H264, Some(Profile::High), None))
        .iter()
        .filter(|e| {
            encoder_allowed(e.entry().class, VideoCodec::H264, EncodePurpose::Export).is_ok()
        })
        .map(|e| e.entry().name)
        .collect();
    assert_eq!(
        h264,
        ["videotoolbox"],
        "the H.264 encoders an export may open here"
    );
    let hung = FakeEncoderBackend::new("videotoolbox", true, &[VideoCodec::H264])
        .behaving(EncodeBehaviour::HangAfter(3))
        .arc();
    let av1 = FakeEncoderBackend::new("svt-av1", false, &[VideoCodec::Av1]).arc();
    let mut encoders: Vec<Arc<dyn EncoderBackend>> = (machine.encoders().iter())
        .filter(|e| !matches!(e.entry().name, "videotoolbox" | "svt-av1"))
        .cloned()
        .collect();
    encoders.extend([hung.clone() as Arc<dyn EncoderBackend>, av1.clone()]);
    let j = job();
    let t = find("social-9x16-1080p").unwrap();
    let rg = range(1);
    let size = Size::new(64, 64);
    let cfg = export_config(t, size, rg.rate, RenderPurpose::Export).unwrap();
    let plan = [QualifiedEncoder {
        codec: VideoCodec::H264,
        ..qualified("videotoolbox")
    }];
    let mut m = mux(&j.job, &rg, None);
    // The hardware fake is the plan's (a pass on unlisted hardware is refused, `vouch`).
    m.qualified = &plan;
    let mut src = Pattern::new(size, rg.frames);
    src.flat = true;
    let e = export(
        &probe(encoders),
        &cfg,
        &m,
        &mut src,
        &mut Ctl::default(),
        Some(Duration::from_secs(2)),
    )
    .unwrap_err();
    assert_eq!(e.code, "ENCODER_HUNG", "{e:?}");
    assert_eq!(e.details["backend"], "videotoolbox");
    assert_eq!(hung.opened.load(Ordering::SeqCst), 1);
    assert_eq!(av1.opened.load(Ordering::SeqCst), 0, "never AV1");
    assert!(!m.path.exists(), "no partial export left in out/");
}

// ---------------------------------------------------------------------------------------------
// The policy, the order, memory, cancel and progress (fakes)

fn h264(size: Size, purpose: RenderPurpose) -> EncoderConfig {
    export_config(
        find("social-9x16-1080p").unwrap(),
        size,
        Rational::from_int(30),
        purpose,
    )
    .unwrap()
}

/// The environment these tests' worker reads (`qualified_only_in`): the fakes' plans hold on
/// every OS (on Windows an unbound encoder has none of its own, #392).
const HERE: &str = "0123456789abcdef";

/// [`qualified_only_in`] under [`HERE`].
fn qualified_only(
    caps: &ProbeResult,
    codec: VideoCodec,
    qualified: &[QualifiedEncoder],
    software: Option<&[String]>,
    software_only: bool,
) -> Result<ProbeResult, fin_core::CoreError> {
    let env = |_: Option<fin_codecs::AdapterBinding>| Some(HERE.to_string());
    qualified_only_in(caps, codec, qualified, software, software_only, &env)
}

/// [`qualified_only_in`] under this machine's own environment (`fin_codecs::quality_env`).
fn live_qualified_only(
    caps: &ProbeResult,
    qualified: &[QualifiedEncoder],
) -> Result<ProbeResult, fin_core::CoreError> {
    let env = fin_codecs::quality_env;
    qualified_only_in(caps, VideoCodec::H264, qualified, None, false, &env)
}

/// A qualified hardware encoder's entry, as the host's chooser hands it (6E Task 31).
fn qualified(backend: &str) -> QualifiedEncoder {
    QualifiedEncoder {
        backend: backend.into(),
        codec: VideoCodec::H264,
        check_version: QUALITY_CHECK_VERSION,
        adapter: None,
        // The environment the plan was kept under: this worker's (#285).
        env_id: Some(HERE.into()),
        psnr: 50.4,
        ssim: 0.997,
    }
}

/// Replaces Task 3's `gpu_candidate_never_opened_for_export`: the worker opens a hardware
/// encoder only when the host listed it as qualified, with this worker's check (OD4).
#[test]
fn worker_refuses_unlisted_hardware() {
    for purpose in [RenderPurpose::Export, RenderPurpose::QaRender] {
        let gpu = FakeEncoderBackend::new("mf-hw", true, &[VideoCodec::H264]).arc();
        let ms = FakeEncoderBackend::new("mf-ms", false, &[VideoCodec::H264]).arc();
        let j = job();
        let rg = range(1);
        let size = Size::new(64, 64);
        let cfg = h264(size, purpose);
        let m = mux(&j.job, &rg, None);
        let caps = probe(vec![gpu.clone(), ms.clone()]);
        // Unlisted: never opened, the software encoder takes it.
        let only = qualified_only(&caps, VideoCodec::H264, &[], None, false).unwrap();
        let mut src = Pattern::new(size, rg.frames);
        src.flat = true;
        let out = export(&only, &cfg, &m, &mut src, &mut Ctl::default(), None).unwrap();
        assert_eq!(out.encoded.entry.name, "mf-ms");
        assert_eq!(gpu.opened.load(Ordering::SeqCst), 0, "never opened");
        // Listed: opened first (and vouched for: the plan lists it).
        let plan = [qualified("mf-hw")];
        let listed = qualified_only(&caps, VideoCodec::H264, &plan, None, false).unwrap();
        let mut src = Pattern::new(size, rg.frames);
        src.flat = true;
        let mut m = mux(&j.job, &rg, None);
        m.qualified = &plan;
        let out = export(&listed, &cfg, &m, &mut src, &mut Ctl::default(), None).unwrap();
        assert_eq!((out.encoded.entry.name, out.encoded.hw), ("mf-hw", true));
        // Listed under another check version, or on another GPU: the plan does not hold.
        let mut other = qualified("mf-hw");
        other.check_version += 1;
        let e = qualified_only(&caps, VideoCodec::H264, &[other], None, false)
            .err()
            .unwrap();
        assert_eq!(e.code, "PLAN_MISMATCH");
        assert_eq!(e.details["reason"], "encoderQuality");
        assert_eq!(e.details["backend"], "mf-hw");
        assert_eq!(e.details["stale"], "checkVersion");
        let mut moved = qualified("mf-hw");
        moved.adapter = Some(QualifiedAdapter {
            vendor_id: 0x10de,
            device_id: 1,
        });
        let e = qualified_only(&caps, VideoCodec::H264, &[moved], None, false)
            .err()
            .unwrap();
        assert_eq!(e.details["reason"], "encoderQuality");
        // A software template: never the hardware one, listed or not.
        let soft =
            qualified_only(&caps, VideoCodec::H264, &[qualified("mf-hw")], None, true).unwrap();
        let names: Vec<_> = soft.encoders().iter().map(|e| e.entry().name).collect();
        assert_eq!(names, ["mf-ms"]);
        // Nothing left: the policy's own `CODEC_UNAVAILABLE`, nothing opened.
        let none = qualified_only(
            &probe(vec![gpu.clone()]),
            VideoCodec::H264,
            &[],
            None,
            false,
        )
        .unwrap();
        assert_eq!(open(&cfg, &none).err().unwrap().code, "CODEC_UNAVAILABLE");
        assert_eq!(
            gpu.opened.load(Ordering::SeqCst),
            1,
            "only the listed run opened it"
        );
    }
}

/// "Hardware" is the plan's, from the probe row the preflight read: VideoToolbox's backend asks
/// for hardware (`hw()`), but on a machine whose session is software (a VM, a CI runner) its row
/// says `hw: false`, the chooser took it as software and the plan lists it so; the worker opens
/// it without a check. Without the plan's list (an older host) the backend's own `hw()` decides.
#[test]
fn software_session_by_the_plan_needs_no_check() {
    let j = job();
    let rg = range(1);
    let size = Size::new(64, 64);
    let cfg = h264(size, RenderPurpose::Export);
    let vt = FakeEncoderBackend::new("videotoolbox", true, &[VideoCodec::H264])
        .held_to_software()
        .arc();
    let caps = probe(vec![vt.clone()]);
    let software = ["videotoolbox".to_string()];
    let kept = qualified_only(&caps, VideoCodec::H264, &[], Some(&software), false).unwrap();
    let m = mux(&j.job, &rg, None);
    let mut src = Pattern::new(size, rg.frames);
    src.flat = true;
    let out = export(&kept, &cfg, &m, &mut src, &mut Ctl::default(), None).unwrap();
    assert_eq!(
        (out.encoded.entry.name, out.encoded.hw),
        ("videotoolbox", false)
    );
    // A software template keeps it too: the plan says software.
    let soft = qualified_only(&caps, VideoCodec::H264, &[], Some(&software), true).unwrap();
    assert_eq!(soft.encoders().len(), 1);
    // Not in the plan's software list and not qualified: hardware, never opened.
    let none = qualified_only(&caps, VideoCodec::H264, &[], Some(&[]), false).unwrap();
    assert!(none.encoders().is_empty());
    let old = qualified_only(&caps, VideoCodec::H264, &[], None, false).unwrap();
    assert!(old.encoders().is_empty());
    // A GPU vendor's encoder is hardware whatever the list says.
    let gpu = FakeEncoderBackend::new("mf-hw", true, &[VideoCodec::H264]).arc();
    let named = ["mf-hw".to_string()];
    let kept = qualified_only(
        &probe(vec![gpu]),
        VideoCodec::H264,
        &[],
        Some(&named),
        false,
    );
    assert!(kept.unwrap().encoders().is_empty());
}

/// 6E Batch J review (VideoToolbox session mode): a backend the plan takes as software that
/// prefers hardware is opened through its software-held variant, never asking for hardware.
#[test]
fn a_software_listed_backend_is_held_to_software() {
    let j = job();
    let rg = range(1);
    let size = Size::new(64, 64);
    let cfg = h264(size, RenderPurpose::Export);
    let vt = FakeEncoderBackend::new("videotoolbox", true, &[VideoCodec::H264])
        .held_to_software()
        .arc();
    let held = vt.held.clone().unwrap();
    let software = ["videotoolbox".to_string()];
    let kept = qualified_only(
        &probe(vec![vt.clone()]),
        VideoCodec::H264,
        &[],
        Some(&software),
        false,
    )
    .unwrap();
    assert_eq!(kept.encoders().len(), 1);
    assert!(!kept.encoders()[0].hw(), "the held variant");
    let m = mux(&j.job, &rg, None);
    let mut src = Pattern::new(size, rg.frames);
    src.flat = true;
    let out = export(&kept, &cfg, &m, &mut src, &mut Ctl::default(), None).unwrap();
    assert_eq!(
        (out.encoded.entry.name, out.encoded.hw),
        ("videotoolbox", false)
    );
    assert_eq!(
        vt.opened.load(Ordering::SeqCst),
        0,
        "never asked for hardware"
    );
    assert_eq!(held.opened.load(Ordering::SeqCst), 1);
    // A backend that is software by itself is kept as it is.
    let ms = FakeEncoderBackend::new("mf-ms", false, &[VideoCodec::H264]).arc();
    let named = ["mf-ms".to_string()];
    let kept = qualified_only(&probe(vec![ms]), VideoCodec::H264, &[], Some(&named), false);
    assert_eq!(kept.unwrap().encoders().len(), 1);
}

/// A backend the plan takes as software that prefers hardware and has no software-held mode is
/// left out: nothing it opens could be held to software.
#[test]
fn a_software_listed_backend_without_a_software_mode_is_dropped() {
    let vt = FakeEncoderBackend::new("videotoolbox", true, &[VideoCodec::H264]).arc();
    let software = ["videotoolbox".to_string()];
    let kept = qualified_only(
        &probe(vec![vt.clone()]),
        VideoCodec::H264,
        &[],
        Some(&software),
        false,
    )
    .unwrap();
    assert!(kept.encoders().is_empty());
    let cfg = h264(Size::new(64, 64), RenderPurpose::Export);
    assert_eq!(open(&cfg, &kept).err().unwrap().code, "CODEC_UNAVAILABLE");
    assert_eq!(vt.opened.load(Ordering::SeqCst), 0);
}

/// A session that runs on hardware on a backend the host did not qualify fails the export
/// (`ENCODE_FAILED {reason: unqualifiedHardware}`), and the output is removed; a qualified one
/// is vouched for.
#[test]
fn a_hardware_session_on_an_unqualified_backend_fails_the_export() {
    let j = job();
    let rg = range(1);
    let size = Size::new(64, 64);
    let cfg = h264(size, RenderPurpose::Export);
    // The OS ignored the hold: the software-held session still reports hardware.
    let leaky = FakeEncoderBackend::new("videotoolbox", false, &[VideoCodec::H264])
        .reporting_hw(Some(true));
    let vt = FakeEncoderBackend::new("videotoolbox", true, &[VideoCodec::H264])
        .with_software(leaky)
        .arc();
    let software = ["videotoolbox".to_string()];
    let kept = qualified_only(
        &probe(vec![vt]),
        VideoCodec::H264,
        &[],
        Some(&software),
        false,
    )
    .unwrap();
    let m = mux(&j.job, &rg, None);
    let mut src = Pattern::new(size, rg.frames);
    src.flat = true;
    let e = export(&kept, &cfg, &m, &mut src, &mut Ctl::default(), None)
        .err()
        .unwrap();
    assert_eq!(e.code, "ENCODE_FAILED");
    assert_eq!(e.details["reason"], "unqualifiedHardware");
    assert_eq!(e.details["backend"], "videotoolbox");
    assert!(!m.path.exists(), "the output is removed");
    // The check the render makes right after the open.
    let entry = fin_media::backend::backend("videotoolbox").unwrap();
    let refused = vouch(entry, (true, Some(true)), &[], VideoCodec::H264)
        .err()
        .unwrap();
    assert_eq!(refused.details["reason"], "unqualifiedHardware");
    let mut q = qualified("videotoolbox");
    vouch(
        entry,
        (true, Some(true)),
        std::slice::from_ref(&q),
        VideoCodec::H264,
    )
    .unwrap();
    vouch(entry, (false, Some(false)), &[], VideoCodec::H264).unwrap();
    // A session that does not say is hardware on the OS's backend, unqualified: refused; a
    // software backend that does not say (SVT-AV1) is software.
    let unknown = vouch(entry, (false, None), &[], VideoCodec::H264)
        .err()
        .unwrap();
    assert_eq!(unknown.details["reason"], "unqualifiedHardware");
    let svt = fin_media::backend::backend("svt-av1").unwrap();
    vouch(svt, (false, None), &[], VideoCodec::Av1).unwrap();
    q.codec = VideoCodec::Hevc;
    assert!(vouch(entry, (true, Some(true)), &[q], VideoCodec::H264).is_err());
}

/// 6E Batch J re-review: a restart is vouched for before its pass encodes: a qualified
/// hardware encoder that hangs, falling back to a software-held one the OS still ran on
/// hardware, fails the export before a frame reaches the fallback; the output is removed.
#[test]
fn a_hardware_fallback_is_refused_before_it_encodes() {
    let j = job();
    let rg = range(1);
    let size = Size::new(64, 64);
    let cfg = h264(size, RenderPurpose::Export);
    let gpu = FakeEncoderBackend::new("mf-hw", true, &[VideoCodec::H264])
        .behaving(EncodeBehaviour::HangAfter(3))
        .arc();
    let leaky = FakeEncoderBackend::new("videotoolbox", false, &[VideoCodec::H264])
        .reporting_hw(Some(true))
        .behaving(EncodeBehaviour::FailAfter(0));
    let vt = FakeEncoderBackend::new("videotoolbox", true, &[VideoCodec::H264])
        .with_software(leaky)
        .arc();
    let plan = [qualified("mf-hw")];
    let software = ["videotoolbox".to_string()];
    let caps = qualified_only(
        &probe(vec![gpu, vt]),
        VideoCodec::H264,
        &plan,
        Some(&software),
        false,
    )
    .unwrap();
    let mut m = mux(&j.job, &rg, None);
    m.qualified = &plan;
    let mut src = Pattern::new(size, rg.frames);
    src.flat = true;
    let e = export(
        &caps,
        &cfg,
        &m,
        &mut src,
        &mut Ctl::default(),
        Some(Duration::from_secs(2)),
    )
    .err()
    .unwrap();
    // The fallback fails any frame it is sent (`FailAfter(0)`): the refusal came first.
    assert_eq!(e.code, "ENCODE_FAILED", "{e:?}");
    assert_eq!(e.details["reason"], "unqualifiedHardware", "{e:?}");
    assert_eq!(e.details["backend"], "videotoolbox");
    assert!(!m.path.exists(), "the output is removed");
}

/// 6E Batch J review (Windows dual GPU): the plan's check must be of the encoder's own adapter;
/// a check that names none does not vouch for an encoder bound to a GPU.
#[test]
fn a_plan_without_an_adapter_does_not_vouch_for_a_bound_encoder() {
    use fin_media::jobs::AdapterId;
    let binding = fin_codecs::AdapterBinding {
        id: AdapterId {
            vendor_id: 0x10de,
            device_id: 0x2684,
            driver_major: Some(32),
        },
        luid: Some(7),
    };
    let gpu = FakeEncoderBackend::new("mf-hw", true, &[VideoCodec::H264])
        .on_adapter(binding)
        .arc();
    let caps = probe(vec![gpu]);
    let e = qualified_only(&caps, VideoCodec::H264, &[qualified("mf-hw")], None, false)
        .err()
        .unwrap();
    assert_eq!(e.code, "PLAN_MISMATCH");
    assert_eq!(e.details["reason"], "encoderQuality");
    assert_eq!(e.details["stale"], "adapter");
    // The same adapter's check vouches, under that adapter's environment.
    let mut on = qualified("mf-hw");
    on.adapter = Some(QualifiedAdapter {
        vendor_id: 0x10de,
        device_id: 0x2684,
    });
    let kept = qualified_only(&caps, VideoCodec::H264, &[on], None, false).unwrap();
    assert_eq!(kept.encoders().len(), 1);
}

/// #285, #392, #393: the worker holds the plan's `envId` against the environment it reads now
/// (the encoder adapter's driver build and the OS build): another digest, or none, is a stale
/// check, the same `PLAN_MISMATCH` as another check version, and no digest reaches the error.
#[test]
fn a_plan_of_another_environment_does_not_vouch() {
    let gpu = FakeEncoderBackend::new("mf-hw", true, &[VideoCodec::H264]).arc();
    let caps = probe(vec![gpu]);
    let here = HERE.to_string();
    let other = fin_media::jobs::env_id(Some("32.0.32015.7030"), "another build");
    assert_ne!(here, other);
    for env in [Some(other.clone()), None] {
        let mut q = qualified("mf-hw");
        q.env_id = env.clone();
        let e = qualified_only(&caps, VideoCodec::H264, &[q], None, false)
            .err()
            .unwrap();
        assert_eq!(e.code, "PLAN_MISMATCH", "{env:?}");
        assert_eq!(e.details["reason"], "encoderQuality");
        assert_eq!(e.details["backend"], "mf-hw");
        assert_eq!(e.details["stale"], "environment");
        assert_eq!(
            e.details["workerCheckVersion"],
            serde_json::json!(QUALITY_CHECK_VERSION)
        );
        assert_eq!(
            e.fix.as_deref(),
            Some("run `fin media caps --requalify`, then `fin render` again")
        );
        let text = format!("{e:?} {}", e.details);
        assert!(!text.contains(&here) && !text.contains(&other), "{text}");
        assert!(!text.contains("envId"), "{text}");
    }
    // The check version is named first.
    let mut old = qualified("mf-hw");
    old.check_version -= 1;
    old.env_id = None;
    let e = qualified_only(&caps, VideoCodec::H264, &[old], None, false)
        .err()
        .unwrap();
    assert_eq!(e.details["stale"], "checkVersion");
    // This machine's environment: opened.
    let mut q = qualified("mf-hw");
    q.env_id = Some(here);
    let kept = qualified_only(&caps, VideoCodec::H264, &[q], None, false).unwrap();
    assert_eq!(kept.encoders().len(), 1);
}

/// The export's own backstop reads the environment live (`fin_codecs::quality_env`): a plan of
/// this machine's opens, any other is stale. On Windows an encoder bound to no adapter has
/// none (#392): never vouched for.
#[test]
fn the_backstop_reads_this_machines_environment() {
    let gpu = FakeEncoderBackend::new("mf-hw", true, &[VideoCodec::H264]).arc();
    let caps = probe(vec![gpu]);
    let live = fin_codecs::quality_env(None);
    assert_eq!(live.is_none(), cfg!(windows), "{live:?}");
    let mut q = qualified("mf-hw");
    q.env_id = live.clone();
    let got = live_qualified_only(&caps, &[q]);
    match live {
        Some(_) => assert_eq!(got.unwrap().encoders().len(), 1),
        None => assert_eq!(got.err().unwrap().details["stale"], "environment"),
    }
    let mut stale = qualified("mf-hw");
    stale.env_id = Some(HERE.into());
    let e = live_qualified_only(&caps, &[stale]).err().unwrap();
    assert_eq!(e.details["stale"], "environment");
}

/// 6E Batch J review (Windows dual GPU): an export binds the compositor's GPU before it narrows
/// the encoders, so what it may open carries that adapter (on Windows, the backends are remade
/// on it). Lavapipe here (`FIN_GPU`).
#[test]
fn export_backends_binds_the_gpu_before_choosing() {
    let mut family = crate::media::MediaFamily::new(true);
    let warm = &mut family.state;
    assert!(warm.gpu.is_none());
    let p: fin_media::jobs::RenderParams = serde_json::from_value(serde_json::json!({
        "projectId": "p1",
        "branch": "main",
        "rev": 1,
        "factsDigest": "0".repeat(64),
        "timeline": "tl1",
        "from": "0",
        "to": "1",
        "template": find("social-9x16-1080p").unwrap(),
        "purpose": "export",
        "outName": "export.mp4",
    }))
    .unwrap();
    let allowed = match crate::media::render::export_backends(&p, warm) {
        Ok(a) => a,
        Err(e) if std::env::var("FIN_REQUIRE_GPU").as_deref() != Ok("1") => {
            eprintln!("notice: no GPU here ({}); skipped", e.code);
            return;
        }
        Err(e) => panic!("FIN_REQUIRE_GPU=1 but {e:?}"),
    };
    let gpu = warm.gpu.as_ref().expect("the GPU is open");
    let binding = crate::media::adapter_binding(&gpu.gpu);
    assert_eq!(
        allowed.adapter(),
        Some(binding),
        "chosen on the bound backends"
    );
    assert_eq!(warm.backends.adapter(), Some(binding));
}

/// A qualified hardware encoder that hangs gives way to the software one (Decision 5).
#[test]
fn hung_hardware_falls_back_to_software() {
    let j = job();
    let rg = range(1);
    let size = Size::new(64, 64);
    let cfg = h264(size, RenderPurpose::Export);
    let gpu = FakeEncoderBackend::new("mf-hw", true, &[VideoCodec::H264])
        .behaving(EncodeBehaviour::HangAfter(3))
        .arc();
    let ms = FakeEncoderBackend::new("mf-ms", false, &[VideoCodec::H264]).arc();
    let caps = qualified_only(
        &probe(vec![ms, gpu]),
        VideoCodec::H264,
        &[qualified("mf-hw")],
        None,
        false,
    )
    .unwrap();
    let plan = [QualifiedEncoder {
        codec: VideoCodec::H264,
        ..qualified("mf-hw")
    }];
    let mut m = mux(&j.job, &rg, None);
    // The hardware fake is the plan's (a pass on unlisted hardware is refused, `vouch`).
    m.qualified = &plan;
    let mut src = Pattern::new(size, rg.frames);
    src.flat = true;
    let out = export(
        &caps,
        &cfg,
        &m,
        &mut src,
        &mut Ctl::default(),
        Some(Duration::from_secs(2)),
    )
    .unwrap();
    assert_eq!(out.encoded.entry.name, "mf-ms");
    assert_eq!(out.encoded.fell_back[0].from, "mf-hw");
    assert_eq!(out.encoded.fell_back[0].code, "ENCODER_HUNG");
}

#[test]
fn only_export_purposes_and_no_b_frames_open() {
    let ms = FakeEncoderBackend::new("mf-ms", false, &[VideoCodec::H264]).arc();
    let caps = probe(vec![ms.clone()]);
    let mut c = h264(Size::new(64, 64), RenderPurpose::Export);
    c.gop.b_frames = true;
    assert_eq!(open(&c, &caps).err().unwrap().code, "INTERNAL");
    let mut c = h264(Size::new(64, 64), RenderPurpose::Export);
    c.purpose = EncodePurpose::Matte;
    assert_eq!(open(&c, &caps).err().unwrap().code, "INTERNAL");
    assert_eq!(ms.opened.load(Ordering::SeqCst), 0);
}

#[test]
fn reordered_packet_fails() {
    let j = job();
    let rg = range(1);
    let size = Size::new(64, 64);
    let cfg = h264(size, RenderPurpose::Export);
    let caps = probe(vec![
        FakeEncoderBackend::new("mf-ms", false, &[VideoCodec::H264])
            .behaving(EncodeBehaviour::Reorder)
            .arc(),
    ]);
    let m = mux(&j.job, &rg, None);
    let mut src = Pattern::new(size, rg.frames);
    src.flat = true;
    let e = export(&caps, &cfg, &m, &mut src, &mut Ctl::default(), None).unwrap_err();
    assert_eq!(e.code, "ENCODE_FAILED");
    assert_eq!(e.details["backend"], "mf-ms");
    assert!(!m.path.exists(), "no partial export left in out/");
}

/// Resident memory and its peak so far, in bytes (Linux), else `None`.
fn rss() -> Option<(u64, u64)> {
    let status = std::fs::read_to_string("/proc/self/status").ok()?;
    let kb = |key: &str| -> Option<u64> {
        let line = status.lines().find_map(|l| l.strip_prefix(key))?;
        let kb: u64 = line.trim().trim_end_matches("kB").trim().parse().ok()?;
        Some(kb << 10)
    };
    Some((kb("VmRSS:")?, kb("VmHWM:")?))
}

/// The export holds back the frames it has not encoded: at most `QUEUE + 2` in flight, and its
/// memory peak far below the 830 MB of all 600 frames. The peak is the process's own, so the test
/// measures it in a process where it runs alone: here, other tests' threads would count (#364).
#[test]
fn pipeline_memory_bounded() {
    if rss().is_some() && !crate::test_alone::is_child() {
        let (_, path) = module_path!().split_once("::").unwrap();
        let log = crate::test_alone::run(&format!("{path}::pipeline_memory_bounded"));
        eprintln!("{}", log.lines().find(|l| l.contains("grew")).unwrap_or(""));
        return;
    }
    let j = job();
    let size = Size::new(1280, 720);
    let rg = range(20); // 600 frames, 1.4 MB each: 830 MB if nothing held them back
    let cfg = h264(size, RenderPurpose::Export);
    let caps = probe(vec![
        FakeEncoderBackend::new("mf-ms", false, &[VideoCodec::H264])
            .behaving(EncodeBehaviour::Slow(2))
            .arc(),
    ]);
    let m = mux(&j.job, &rg, None);
    let mut src = Pattern::new(size, rg.frames);
    src.flat = true;
    let before = rss();
    let out = export(&caps, &cfg, &m, &mut src, &mut Ctl::default(), None).unwrap();
    assert_eq!(out.encoded.frames, 600);
    // At most `QUEUE` frames in the channel, plus the one being rendered and the one being
    // handed to the encoder.
    assert!(
        out.max_in_flight <= QUEUE + 2,
        "{} frames in flight",
        out.max_in_flight
    );
    if let (Some((b, _)), Some((_, peak))) = (before, rss()) {
        let grew = peak.saturating_sub(b) >> 20;
        eprintln!("pipeline_memory_bounded: the peak RSS grew by {grew} MB");
        assert!(grew < 300, "the peak RSS grew by {grew} MB");
    }
}

#[test]
fn cancel_within_2s() {
    let j = job();
    let size = Size::new(64, 64);
    let rg = range(20);
    let cfg = h264(size, RenderPurpose::Export);
    let caps = probe(vec![
        FakeEncoderBackend::new("mf-ms", false, &[VideoCodec::H264])
            .behaving(EncodeBehaviour::Slow(20))
            .arc(),
    ]);
    let m = mux(&j.job, &rg, None);
    let mut src = Pattern::new(size, rg.frames);
    src.flat = true;
    let flag = Arc::new(AtomicBool::new(false));
    let mut ctl = Ctl {
        cancel: Some(flag.clone()),
        ..Ctl::default()
    };
    let set = std::thread::spawn({
        let flag = flag.clone();
        move || {
            std::thread::sleep(Duration::from_millis(400));
            flag.store(true, Ordering::SeqCst);
            Instant::now()
        }
    });
    let e = export(&caps, &cfg, &m, &mut src, &mut ctl, None).unwrap_err();
    let ended = Instant::now();
    let at = set.join().unwrap();
    assert_eq!(e.code, "JOB_CANCELLED");
    assert!(!m.path.exists(), "no partial export left in out/");
    assert!(
        ended.duration_since(at) < Duration::from_secs(2),
        "cancelled after {:?}",
        ended.duration_since(at)
    );
    assert!((src.rendered.len() as u64) < rg.frames);
}

/// Cancels the export `after` it starts; the error, and how long after the cancel it came.
fn cancelled_after(
    caps: &ProbeResult,
    cfg: &EncoderConfig,
    m: &ExportMux<'_>,
    src: &mut Pattern,
    after: Duration,
) -> (JobError, Duration) {
    let flag = Arc::new(AtomicBool::new(false));
    let mut ctl = Ctl {
        cancel: Some(flag.clone()),
        ..Ctl::default()
    };
    let set = std::thread::spawn(move || {
        std::thread::sleep(after);
        flag.store(true, Ordering::SeqCst);
        Instant::now()
    });
    let e = export(caps, cfg, m, src, &mut ctl, None).unwrap_err();
    let ended = Instant::now();
    (e, ended.saturating_duration_since(set.join().unwrap()))
}

/// A cancel once every frame is queued, while the encoder still works through them (review
/// finding 1): the encode thread would finish the file; the export removes it.
#[test]
fn cancel_after_the_last_frame_leaves_no_file() {
    let j = job();
    let size = Size::new(64, 64);
    let rg = range(1); // 30 frames at 100 ms: the last is queued at about 2.6 s
    let cfg = h264(size, RenderPurpose::Export);
    let caps = probe(vec![
        FakeEncoderBackend::new("mf-ms", false, &[VideoCodec::H264])
            .behaving(EncodeBehaviour::Slow(100))
            .arc(),
    ]);
    let m = mux(&j.job, &rg, None);
    let mut src = Pattern::new(size, rg.frames);
    src.flat = true;
    let (e, took) = cancelled_after(&caps, &cfg, &m, &mut src, Duration::from_millis(2700));
    assert_eq!(e.code, "JOB_CANCELLED");
    assert_eq!(src.rendered.len() as u64, rg.frames, "every frame was sent");
    assert!(took < Duration::from_secs(2), "cancelled after {took:?}");
    assert!(!m.path.exists(), "no export left in out/");
}

/// A cancel while the encoder is stuck in a call (review finding 2): answered within 2 s, not
/// after the export's 30 s `ENCODER_HUNG` deadline; the stuck call's thread is left behind.
#[test]
fn cancel_during_a_hung_encoder_call_within_2s() {
    let j = job();
    let size = Size::new(64, 64);
    let rg = range(1);
    let cfg = h264(size, RenderPurpose::Export);
    assert_eq!(cfg.hang_deadline(), fin_codecs::EXPORT_HANG_FLOOR);
    let caps = probe(vec![
        FakeEncoderBackend::new("mf-ms", false, &[VideoCodec::H264])
            .behaving(EncodeBehaviour::HangAfter(5))
            .arc(),
    ]);
    let m = mux(&j.job, &rg, None);
    let mut src = Pattern::new(size, rg.frames);
    src.flat = true;
    let (e, took) = cancelled_after(&caps, &cfg, &m, &mut src, Duration::from_millis(400));
    assert_eq!(e.code, "JOB_CANCELLED");
    assert!(took < Duration::from_secs(2), "cancelled after {took:?}");
    assert!(!m.path.exists(), "no export left in out/");
}

#[test]
fn progress_throttled() {
    let j = job();
    let size = Size::new(64, 64);
    let rg = range(10); // 300 frames at 5 ms: 1.5 s
    let cfg = h264(size, RenderPurpose::Export);
    let caps = probe(vec![
        FakeEncoderBackend::new("mf-ms", false, &[VideoCodec::H264])
            .behaving(EncodeBehaviour::Slow(5))
            .arc(),
    ]);
    let m = mux(&j.job, &rg, None);
    let mut src = Pattern::new(size, rg.frames);
    src.flat = true;
    let mut ctl = Ctl::default();
    export(&caps, &cfg, &m, &mut src, &mut ctl, None).unwrap();
    let r = &ctl.reports;
    assert!(r.len() >= 3, "{} reports", r.len());
    assert!(r.iter().all(|(_, total, _)| *total == rg.frames));
    assert_eq!(r.last().unwrap().0, rg.frames, "ends at done = total");
    for w in r.windows(2) {
        assert!(w[1].0 >= w[0].0, "monotonic: {} then {}", w[0].0, w[1].0);
    }
    // At most every 250 ms (the closing report at done = total aside).
    for w in r[..r.len() - 1].windows(2) {
        let gap = w[1].2.duration_since(w[0].2);
        assert!(gap >= Duration::from_millis(249), "{gap:?} between reports");
    }
}
