//! The host's check of an export a render worker wrote (`checkExportOutput`, plan 6E Task 13,
//! Decision 15; #778): an export as a worker writes it passes, a report that differs from the
//! file is `PLAN_MISMATCH {reason: exportReport}`, and a file whose tables declare more samples
//! than the in-process limit (`fin_probe::IN_PROCESS_MAX_SAMPLES`) is refused before they are
//! expanded. The crate is a napi `cdylib`, so this includes the napi-free module
//! (`src/media/export_verify.rs`).
//!
//! The tests measure this process's allocations, so they run one at a time (`SERIAL`).

#![cfg(feature = "test-hooks")]
// Tests build and inspect temporary files by path; none is a library reader.
#![allow(clippy::disallowed_methods)]

#[path = "../src/media/export_verify.rs"]
mod export_verify;

use std::alloc::{GlobalAlloc, Layout, System};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};

use fin_container::{AudioTrackConfig, CodecConfig, Mp4Options, Mp4Writer, VideoTrackConfig};
use fin_core::{CoreError, Rational};
use fin_media::backend::VendorClass;
use fin_media::jobs::{
    ExportFile, ExportReport, FrameQuality, LoudnessMeasured, PlanSample, Profile, RenderPurpose,
    ReportAudio, ReportDigests, ReportLoudness, ReportRange, ReportVerify, ReportVideo,
    TemplateRef,
};
use fin_media::{AudioCodec, ColourTags, Rotation, Size, VideoCodec};
use fin_probe::IN_PROCESS_MAX_SAMPLES;
use fin_probe::fixtures::{write_fragmented_mp4, write_sample_table_mp4};

struct Counting;

static LIVE: AtomicUsize = AtomicUsize::new(0);
static PEAK: AtomicUsize = AtomicUsize::new(0);

unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        let p = unsafe { System.alloc(layout) };
        if !p.is_null() {
            let now = LIVE.fetch_add(layout.size(), Ordering::SeqCst) + layout.size();
            PEAK.fetch_max(now, Ordering::SeqCst);
        }
        p
    }

    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        unsafe { System.dealloc(ptr, layout) };
        LIVE.fetch_sub(layout.size(), Ordering::SeqCst);
    }

    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
        let p = unsafe { System.realloc(ptr, layout, new_size) };
        if !p.is_null() {
            if new_size >= layout.size() {
                let now = LIVE.fetch_add(new_size - layout.size(), Ordering::SeqCst) + new_size
                    - layout.size();
                PEAK.fetch_max(now, Ordering::SeqCst);
            } else {
                LIVE.fetch_sub(layout.size() - new_size, Ordering::SeqCst);
            }
        }
        p
    }
}

#[global_allocator]
static ALLOC: Counting = Counting;

static SERIAL: Mutex<()> = Mutex::new(());

const MIB: usize = 1 << 20;

/// `f`'s result and the most it allocated above what was live before it.
fn peak_of<T>(f: impl FnOnce() -> T) -> (T, usize) {
    let base = LIVE.load(Ordering::SeqCst);
    PEAK.store(base, Ordering::SeqCst);
    let out = f();
    (out, PEAK.load(Ordering::SeqCst) - base)
}

const FRAMES: u32 = 30;
const TICK: u32 = 1001;
const PRIMING: u32 = 312;
/// The audio a 30-frame NTSC range presents at 48 kHz: 1.001 s.
const PRESENTED: u64 = 48_048;
const PACKET: u32 = 960;

/// An `av1C` body: profile 0, level 8, 4:2:0.
fn av1c() -> Vec<u8> {
    vec![0x81, 0x08, 0x0c, 0x00]
}

/// A `dOps` body: stereo, `pre_skip`, 48 kHz, no gain, mapping family 0.
fn dops(pre_skip: u16) -> Vec<u8> {
    let mut b = vec![0, 2];
    b.extend_from_slice(&pre_skip.to_be_bytes());
    b.extend_from_slice(&48_000u32.to_be_bytes());
    b.extend_from_slice(&[0, 0, 0]);
    b
}

/// An export as a render worker writes it: `FRAMES` AV1 frames at 30000/1001 and Opus with
/// `PRIMING` samples of encoder delay, presenting `PRESENTED` samples.
fn write_export(path: &Path) {
    let file = std::fs::File::options()
        .read(true)
        .write(true)
        .create_new(true)
        .open(path)
        .unwrap();
    let mut w = Mp4Writer::new(file, Mp4Options::default()).unwrap();
    let v = w
        .add_video(VideoTrackConfig {
            config: CodecConfig::Av1 { av1c: av1c() },
            coded: Size::new(320, 180),
            timescale: 30_000,
            rotation: Rotation::R0,
            pixel_aspect: Rational::from_int(1),
            colour: ColourTags::BT709,
            hdr: None,
        })
        .unwrap();
    let a = w
        .add_audio(AudioTrackConfig {
            config: CodecConfig::Opus {
                dops: dops(PRIMING as u16),
            },
            sample_rate: 48_000,
            channels: 2,
            priming: PRIMING,
            presented: Some(PRESENTED),
        })
        .unwrap();
    for i in 0..FRAMES {
        let t = i64::from(i * TICK);
        w.write(v, &[i as u8; 64], t, t, TICK, i == 0).unwrap();
    }
    let packets = (u64::from(PRIMING) + PRESENTED).div_ceil(u64::from(PACKET)) as u32;
    for i in 0..packets {
        let t = i64::from(i * PACKET);
        w.write(a, &[i as u8; 32], t, t, PACKET, true).unwrap();
    }
    w.finish().unwrap();
}

fn measured() -> LoudnessMeasured {
    LoudnessMeasured {
        integrated: Some(-14.0),
        range: 4.5,
        true_peak: Some(-1.2),
        sample_peak: Some(-1.9),
    }
}

/// The report a worker gives for [`write_export`]'s file at `path`.
fn report_of(path: &Path) -> ExportReport {
    let rate: Rational = "30000/1001".parse().unwrap();
    ExportReport {
        file: ExportFile::inside("workspace/shared/exports/tl1-av1-web.mp4"),
        bytes: std::fs::metadata(path).unwrap().len(),
        blake3: "cd".repeat(32),
        duration: Rational::new(i64::from(FRAMES * TICK), 30_000).unwrap(),
        frames: u64::from(FRAMES),
        rate,
        size: Size::new(320, 180),
        range: ReportRange {
            from: Rational::zero(),
            to: Rational::new(i64::from(FRAMES * TICK), 30_000).unwrap(),
        },
        template: TemplateRef {
            name: "av1-web".into(),
            version: 1,
            pack: None,
        },
        purpose: RenderPurpose::Export,
        video: ReportVideo {
            codec: VideoCodec::Av1,
            profile: Profile::Main,
            level: None,
            encoder: "svt-av1".into(),
            class: VendorClass::Software,
            hw: false,
            bitrate: 6_220_800,
            qualified: None,
        },
        audio: ReportAudio {
            codec: AudioCodec::Opus,
            encoder: "libopus".into(),
            rate: 48_000,
            channels: 2,
            bitrate: 160_000,
            priming: PRIMING,
            loudness: ReportLoudness {
                target: None,
                before: measured(),
                after: measured(),
                gain_db: 0.0,
                limited: false,
                ceiling: None,
            },
        },
        av_offset_samples: 0.0,
        fell_back: vec![],
        verify: ReportVerify {
            frames: u64::from(FRAMES),
            samples: PRESENTED,
            first: FrameQuality::new(f64::INFINITY, 1.0),
            last: FrameQuality::new(41.25, 0.985),
            loudness_lu: None,
        },
        digests: ReportDigests {
            plan: "01".repeat(32),
            render: "02".repeat(32),
            mix: "03".repeat(32),
        },
        warnings: vec![],
        render_version: fin_media::RENDER_VERSION,
        audio_version: fin_media::AUDIO_VERSION,
        text_engine: None,
        plan_samples: vec![PlanSample {
            at: Rational::zero(),
            blake3: "04".repeat(32),
        }],
        rev: 1,
        branch: "main".into(),
    }
}

/// A temporary folder without a link in its path (`fin_shm::checked_open` refuses one).
fn tmp() -> (tempfile::TempDir, PathBuf) {
    let t = tempfile::tempdir().unwrap();
    let p = t.path().canonicalize().unwrap();
    (t, p)
}

fn what(e: &CoreError) -> &str {
    assert_eq!(e.code, "PLAN_MISMATCH", "{e:?}");
    assert_eq!(e.details["reason"], "exportReport", "{e:?}");
    e.details["what"].as_str().unwrap()
}

#[test]
fn an_export_as_written_passes() {
    let _one = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    let (_t, dir) = tmp();
    let path = dir.join("export.mp4");
    write_export(&path);
    let report = report_of(&path);
    export_verify::check(&path, &report, report.bytes).expect("the export matches its report");
}

/// The `what` a change of the report is refused with, and the change.
type Case = (&'static str, fn(&mut ExportReport));

#[test]
fn a_report_that_differs_is_a_mismatch() {
    let _one = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    let (_t, dir) = tmp();
    let path = dir.join("export.mp4");
    write_export(&path);
    let good = report_of(&path);
    let cases: [Case; 5] = [
        ("frames", |r| r.frames += 1),
        ("size", |r| r.size = Size::new(640, 360)),
        ("videoCodec", |r| r.video.codec = VideoCodec::H264),
        ("audioFormat", |r| r.audio.channels = 1),
        ("samples", |r| r.verify.samples -= 1),
    ];
    for (want, change) in cases {
        let mut r = good.clone();
        change(&mut r);
        let e = export_verify::check(&path, &r, good.bytes).unwrap_err();
        assert_eq!(what(&e), want, "{e:?}");
    }
    let mut r = good.clone();
    r.bytes += 1;
    let e = export_verify::check(&path, &r, r.bytes).unwrap_err();
    assert_eq!(what(&e), "bytes");
}

/// #778: a worker's file whose tables declare more samples than the in-process limit (a table,
/// or a fragment run that costs no bytes a sample) is a failed export, refused before its tables
/// are expanded: no track's sample list in this process grows past the limit, and the check
/// allocates a few buffers' worth.
#[test]
fn an_export_over_the_in_process_limit_is_refused_unexpanded() {
    let _one = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    let (_t, dir) = tmp();
    let over = IN_PROCESS_MAX_SAMPLES + 1;
    let table = dir.join("table.mp4");
    write_sample_table_mp4(&table, over);
    let frag = dir.join("frag.mp4");
    write_fragmented_mp4(&frag, over);
    for path in [&table, &frag] {
        let mut report = report_of(&table);
        report.bytes = std::fs::metadata(path).unwrap().len();
        report.frames = u64::from(over);
        let (out, peak) = peak_of(|| export_verify::check(path, &report, report.bytes));
        let e = out.unwrap_err();
        assert_eq!(what(&e), "container", "{e:?}");
        assert_eq!(e.details["actual"], "MEDIA_LIMIT", "{e:?}");
        assert_eq!(e.details["limit"], "maxSamples", "{e:?}");
        assert_eq!(e.details["max"], IN_PROCESS_MAX_SAMPLES, "{e:?}");
        assert!(peak < 8 * MIB, "{} MiB", peak / MIB);
    }
    // A file at the limit is demuxed: the check goes on to the codecs (these tables' sample
    // entries are no codec's).
    let at = dir.join("at.mp4");
    write_sample_table_mp4(&at, IN_PROCESS_MAX_SAMPLES);
    let mut report = report_of(&table);
    report.bytes = std::fs::metadata(&at).unwrap().len();
    let e = export_verify::check(&at, &report, report.bytes).unwrap_err();
    assert_eq!(what(&e), "videoCodec", "{e:?}");
    assert!(
        fin_container::samples_peak() <= u64::from(IN_PROCESS_MAX_SAMPLES),
        "{}",
        fin_container::samples_peak()
    );
}
