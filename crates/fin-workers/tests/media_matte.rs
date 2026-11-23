//! `media.matteEncode` v1 (6D Task 17, Decision 22), driven over the envelope as a host drives
//! it (`fin-workers media`, cold): alpha chunks in `in/` and the source's sample table in
//! `in/table.bin` become `out/matte.mp4`, one frame per source frame at the source's times (VFR
//! included), full-range luma within ±2 of the alpha away from edges; short, missing and
//! surplus chunks are refused, typed; a warm worker refuses the kind (single-use, as every kind
//! that reads a less-trusted process's bytes). End to end: the test producer's chunks, encoded,
//! mask a clip in `media.look` within T1 of the CPU reference (GPU; skipped without an adapter,
//! failed with `FIN_REQUIRE_GPU=1`).
// Tests build fixtures and read outputs by path (`scripts/clippy-allow.json`).
#![allow(clippy::disallowed_methods)]

mod media_support;
mod support;

use std::collections::HashMap;
use std::fs::File;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use fin_codecs::FrameReader;
use fin_codecs::fixture::{ClipSpec, pattern_clip};
use fin_compositor::{LayerIssue, MattePicture, Picture, PictureProvider, SourceFrame, compare};
use fin_container::{Demuxer, Limits};
use fin_core::eval::{Layer, MaskPlan};
use fin_core::{
    AssetAdd, AssetKind, Mask, MaskSet, MemIds, Rational, SCHEMA_VERSION, Tx, VideoInfo,
    apply_internal,
};
use fin_jobs::HostMsg;
use fin_media::colour::Range;
use fin_media::jobs::{
    LookResult, MATTE_OUTPUT, MATTE_TABLE_INPUT, ManifestAsset, MatteEncodeParams,
    MatteEncodeResult, OriginalFile, TestMatteProducerParams, chunk_header,
};
use fin_media::testing::{circle_edge_distance, moving_circle};
use fin_media::{SampleTable, Size, VideoCodec, frame_at, table_bin};
use media_support::{Fixture, OUT, gpu_or_skip, r, read_png, worker_env};
use serde_json::Value;
use support::{End, Job, Proc, Run, expect_of, no_calls, spawn_with};

const MATTE: Size = Size::new(160, 96);

/// A pattern clip in a fresh directory, and its sample table.
struct Source {
    _dir: tempfile::TempDir,
    table: SampleTable,
}

fn source(spec: &ClipSpec) -> Source {
    let dir = tempfile::tempdir().unwrap();
    let path = std::fs::canonicalize(dir.path()).unwrap().join("clip.mp4");
    std::fs::write(&path, pattern_clip(spec).unwrap()).unwrap();
    Source {
        table: table_of(&path),
        _dir: dir,
    }
}

fn table_of(path: &Path) -> SampleTable {
    let d = Demuxer::open(File::open(path).unwrap(), &Limits::default()).unwrap();
    d.video().unwrap().table.clone()
}

fn params(frames: u32) -> MatteEncodeParams {
    MatteEncodeParams {
        project_id: "p1".into(),
        source: "a1".into(),
        frames,
        width: MATTE.width,
        height: MATTE.height,
        branch: None,
        tx_id: None,
        producer: None,
        author: None,
    }
}

/// A matte job: `table` in `in/table.bin` and `frames` moving-circle frames as chunks.
fn matte_job(table: &SampleTable, frames: u32) -> Job {
    let job = Job::new();
    std::fs::write(job.path(MATTE_TABLE_INPUT), table_bin::encode(table)).unwrap();
    for (i, name) in params(frames).chunk_names().iter().enumerate() {
        let h = chunk_header(i as u32, frames, MATTE);
        let mut bytes = h.encode().to_vec();
        for f in h.first..h.first + h.count {
            bytes.extend_from_slice(&moving_circle(MATTE, f));
        }
        std::fs::write(job.path(name), bytes).unwrap();
    }
    job
}

fn grants(p: &MatteEncodeParams) -> Vec<String> {
    let mut g = vec![MATTE_TABLE_INPUT.to_string()];
    g.extend(p.chunk_names());
    g.push("out/".into());
    g
}

fn run_with(job: &Job, p: &MatteEncodeParams, args: &[&str]) -> Run {
    let mut w: Proc = spawn_with(args, &worker_env());
    w.hello();
    let g = grants(p);
    let g: Vec<&str> = g.iter().map(String::as_str).collect();
    let start = job.start("media.matteEncode", serde_json::to_value(p).unwrap(), &g);
    w.send(&HostMsg::Start(start));
    w.drive(no_calls)
}

fn run(job: &Job, p: &MatteEncodeParams) -> Run {
    run_with(job, p, &["media"])
}

fn encode_ok(job: &Job, frames: u32) -> MatteEncodeResult {
    let res = run(job, &params(frames));
    serde_json::from_value(res.result().clone()).unwrap()
}

/// The matte's presented frames: count, durations and times are the source's (relative to its
/// first frame), for a CFR and a VFR source; the track is AV1, full range, at the matte's size.
#[test]
fn chunks_encoded_one_frame_per_source_frame() {
    for vfr in [false, true] {
        let src = source(&ClipSpec {
            frames: 70,
            vfr,
            ..ClipSpec::default()
        });
        assert_eq!(src.table.len(), 70);
        let job = matte_job(&src.table, 70);
        let res = encode_ok(&job, 70);
        assert_eq!(
            (res.frames, res.width, res.height, res.codec),
            (70, MATTE.width, MATTE.height, VideoCodec::Av1),
            "vfr {vfr}"
        );
        assert_eq!(res.backend, "svt-av1");
        let out = job.path(MATTE_OUTPUT);
        let d = Demuxer::open(File::open(&out).unwrap(), &Limits::default()).unwrap();
        let v = d.info().video.clone().unwrap();
        assert_eq!(v.coded, MATTE);
        assert_eq!(v.colour.range, Range::Full, "colr tagged full");
        assert_eq!(v.vfr, vfr);
        let (m, s) = (&d.video().unwrap().table, &src.table);
        assert_eq!(m.len(), s.len());
        let ticks = |t: &SampleTable, i: usize| {
            let f = t.frames()[i];
            let at = Rational::new(f.pts, i64::from(t.timescale())).unwrap();
            let dur = Rational::new(i64::from(f.duration), i64::from(t.timescale())).unwrap();
            (at, dur)
        };
        for i in 0..s.len() {
            assert_eq!(ticks(m, i), ticks(s, i), "frame {i}, vfr {vfr}");
        }
        // Every source time maps to the same frame index in the matte (the nearest-frame rule).
        for k in 0..140 {
            let t = Rational::new(k, 60).unwrap();
            assert_eq!(
                frame_at(m, t).index,
                frame_at(s, t).index,
                "t {t}, vfr {vfr}"
            );
        }
    }
}

/// Decoded luma against the alpha: PSNR ≥ 45 dB, and within ±2 wherever a pixel is at least 4
/// px from the circle's edge (full range: the codes are the alpha's own).
#[test]
fn matte_roundtrip_psnr() {
    let src = source(&ClipSpec {
        frames: 70,
        ..ClipSpec::default()
    });
    let job = matte_job(&src.table, 70);
    encode_ok(&job, 70);
    let mut reader = FrameReader::open(
        File::open(job.path(MATTE_OUTPUT)).unwrap(),
        &Limits::default(),
        &fin_codecs::ProbeResult::software_only(),
    )
    .unwrap();
    let (w, h) = (MATTE.width as usize, MATTE.height as usize);
    let (mut se, mut n) = (0f64, 0f64);
    for i in 0..70u32 {
        let f = reader.frame(i as usize).unwrap();
        let p = &f.planes[0];
        let want = moving_circle(MATTE, i);
        for y in 0..h {
            for x in 0..w {
                let got = i32::from(p.data[y * p.stride + x]);
                let a = i32::from(want[y * w + x]);
                se += f64::from((got - a) * (got - a));
                n += 1.0;
                if circle_edge_distance(MATTE, i, x as u32, y as u32) >= 4.0 {
                    assert!((got - a).abs() <= 2, "frame {i} ({x}, {y}): {got} for {a}");
                }
            }
        }
    }
    let psnr = 10.0 * (255.0f64 * 255.0 / (se / n)).log10();
    assert!(psnr >= 45.0, "luma PSNR {psnr:.2} dB");
}

fn refusal(res: &Run) -> (&str, Value) {
    let e = res.error();
    (e.code.as_str(), e.details.clone())
}

/// A chunk shorter than its header says is `SHM_REFUSED {reason: truncated}`; a missing one
/// `SHM_REFUSED {reason: missing}`; a header that is not the chunk's `JOB_INPUT_INVALID`.
#[test]
fn chunk_short_refused() {
    let src = source(&ClipSpec {
        frames: 70,
        ..ClipSpec::default()
    });
    let p = params(70);
    let names = p.chunk_names();
    let job = matte_job(&src.table, 70);
    let last = job.path(&names[1]);
    let len = std::fs::metadata(&last).unwrap().len();
    File::options()
        .write(true)
        .open(&last)
        .unwrap()
        .set_len(len - 7)
        .unwrap();
    let res = run(&job, &p);
    let (code, d) = refusal(&res);
    assert_eq!(
        (code, d["reason"].as_str()),
        ("SHM_REFUSED", Some("truncated")),
        "{d}"
    );
    assert_eq!(d["file"], names[1].as_str());

    let job = matte_job(&src.table, 70);
    std::fs::remove_file(job.path(&names[0])).unwrap();
    let res = run(&job, &p);
    let (code, d) = refusal(&res);
    assert_eq!(
        (code, d["reason"].as_str()),
        ("SHM_REFUSED", Some("missing")),
        "{d}"
    );

    // Chunk 1's header claims to start at frame 0.
    let job = matte_job(&src.table, 70);
    let path = job.path(&names[1]);
    let mut bytes = std::fs::read(&path).unwrap();
    bytes[16..20].copy_from_slice(&0u32.to_le_bytes());
    std::fs::write(&path, bytes).unwrap();
    let res = run(&job, &p);
    let (code, d) = refusal(&res);
    assert_eq!(
        (code, d["file"].as_str()),
        ("JOB_INPUT_INVALID", Some(names[1].as_str())),
        "{d}"
    );
}

/// More alpha frames than the source presents: refused before anything is encoded.
#[test]
fn chunk_count_over_source_refused() {
    let src = source(&ClipSpec {
        frames: 30,
        ..ClipSpec::default()
    });
    let job = matte_job(&src.table, 31);
    let res = run(&job, &params(31));
    let (code, d) = refusal(&res);
    assert_eq!(
        (code, d["reason"].as_str()),
        ("JOB_INPUT_INVALID", Some("framesOverSource")),
        "{d}"
    );
    assert_eq!(
        (d["frames"].as_u64(), d["sourceFrames"].as_u64()),
        (Some(31), Some(30))
    );
    assert!(!job.path(MATTE_OUTPUT).exists());
    // Fewer is fine: the matte covers the source's first frames.
    let job = matte_job(&src.table, 20);
    assert_eq!(encode_ok(&job, 20).frames, 20);
}

/// The kind reads a less-trusted process's bytes: a warm worker refuses it (a cold spawn serves
/// one job and exits), as it refuses the test producer.
#[test]
fn warm_worker_refuses_matte_encode() {
    let src = source(&ClipSpec::default());
    let job = matte_job(&src.table, 30);
    let res = run_with(&job, &params(30), &["media", "--warm"]);
    assert_eq!(res.error().code, "JOB_KIND_UNKNOWN");
    let mut w: Proc = spawn_with(&["media", "--warm"], &worker_env());
    w.hello();
    let p = TestMatteProducerParams {
        frames: 2,
        width: MATTE.width,
        height: MATTE.height,
    };
    let start = job.start(
        "media.testMatteProducer",
        serde_json::to_value(&p).unwrap(),
        &["out/"],
    );
    w.send(&HostMsg::Start(start));
    assert_eq!(w.drive(no_calls).error().code, "JOB_KIND_UNKNOWN");
}

/// The test producer's chunks, as the host copies them into a matte job's `in/`.
fn produce(frames: u32, into: &Job) {
    let job = Job::new();
    let p = TestMatteProducerParams {
        frames,
        width: MATTE.width,
        height: MATTE.height,
    };
    let mut w: Proc = spawn_with(&["media"], &worker_env());
    w.hello();
    let start = job.start(
        "media.testMatteProducer",
        serde_json::to_value(&p).unwrap(),
        &["out/"],
    );
    w.send(&HostMsg::Start(start));
    let res = w.drive(no_calls);
    assert_eq!(res.result()["frames"], frames);
    for (out, name) in p.chunk_names().iter().zip(params(frames).chunk_names()) {
        std::fs::copy(job.path(out), into.path(&name)).unwrap();
    }
}

/// The pattern fixture with its clip masked by a matte encoded from the test producer's
/// chunks at the clip's own sample table.
struct Encoded {
    fx: Fixture,
    _job: Job,
    matte: PathBuf,
    matte_id: String,
}

fn encoded_fixture() -> Encoded {
    let mut fx = Fixture::new();
    let table = table_of(&fx.av1);
    let frames = table.len() as u32;
    let job = Job::new();
    std::fs::write(job.path(MATTE_TABLE_INPUT), table_bin::encode(&table)).unwrap();
    produce(frames, &job);
    let res = run(&job, &params(frames));
    assert!(matches!(res.end, End::Result(_)), "{:?}", res.end);
    let matte = job.path(MATTE_OUTPUT);
    let clip = fx.av1_id.clone();
    let item = fx.project.timelines[0].tracks[0]
        .items
        .iter()
        .find(|i| matches!(&i.body, fin_core::ItemBody::Clip { asset, .. } if *asset == clip))
        .unwrap()
        .id
        .clone();
    let ops = vec![
        AssetAdd {
            kind: AssetKind::Matte,
            ..AssetAdd::media(
                "$m",
                fin_core::AssetLocation::legacy(matte.to_str().unwrap()),
                Rational::new(i64::from(frames), 30).unwrap(),
                Some(VideoInfo {
                    width: MATTE.width,
                    height: MATTE.height,
                    rate: Rational::from_int(30),
                    display: None,
                    rotation: None,
                    pixel_aspect: None,
                }),
                None,
                "fp-matte",
            )
        }
        .into(),
        MaskSet {
            item,
            mask: Mask {
                matte: "$m".into(),
                feather: 2.0,
                choke: 0.0,
                invert: false,
            },
            keyframes: Default::default(),
        }
        .into(),
    ];
    let tx = Tx {
        tx_id: "tx-matte".into(),
        author: "test".into(),
        branch: "main".into(),
        base_rev: 0,
        schema_version: SCHEMA_VERSION,
        args_hash: None,
        via: None,
        seen_rev: None,
        stack: None,
        subject: None,
        ops,
    };
    fx.project = apply_internal(&fx.project, &tx, &mut MemIds::after(&fx.project))
        .unwrap()
        .project;
    let matte_id = fx
        .project
        .assets
        .values()
        .find(|a| a.kind == AssetKind::Matte)
        .unwrap()
        .id
        .clone();
    Encoded {
        fx,
        _job: job,
        matte,
        matte_id,
    }
}

impl Encoded {
    fn manifest(&self) -> fin_media::jobs::RenderManifest {
        let mut m = self.fx.manifest();
        let e = serde_json::to_value(expect_of(&self.matte)).unwrap();
        m.assets.push(ManifestAsset {
            asset: self.matte_id.clone(),
            kind: AssetKind::Matte,
            fingerprint: "fp-matte".into(),
            original: Some(OriginalFile {
                path: self.matte.to_str().unwrap().into(),
                size: e["size"].as_u64().unwrap(),
                mtime_ns: e["mtimeNs"].as_str().unwrap().into(),
                file_id: e.get("fileId").and_then(Value::as_str).map(str::to_owned),
            }),
            proxies: Vec::new(),
            refused: None,
        });
        m
    }

    fn reference(&self, t: Rational) -> Vec<u8> {
        let mut src = Reference {
            paths: HashMap::from([
                (self.fx.av1_id.clone(), self.fx.av1.clone()),
                (self.matte_id.clone(), self.matte.clone()),
            ]),
            readers: HashMap::new(),
        };
        fin_compositor::reference::render(&self.fx.plan(t), &mut src, OUT).rgba8
    }
}

struct Reference {
    paths: HashMap<String, PathBuf>,
    readers: HashMap<String, FrameReader<File>>,
}

impl Reference {
    fn reader(&mut self, asset: &str) -> &mut FrameReader<File> {
        if !self.readers.contains_key(asset) {
            let reader = FrameReader::open(
                File::open(&self.paths[asset]).unwrap(),
                &Limits::default(),
                &fin_codecs::ProbeResult::software_only(),
            )
            .unwrap();
            self.readers.insert(asset.to_string(), reader);
        }
        self.readers.get_mut(asset).unwrap()
    }
}

impl PictureProvider for Reference {
    fn picture(&mut self, l: &Layer) -> Result<Picture<'_>, LayerIssue> {
        let s = l.source.as_ref().unwrap();
        let reader = self.reader(&s.asset);
        let video = reader.info().video.clone().unwrap();
        let index = frame_at(reader.table(), s.time).index;
        let f = reader.frame(index).unwrap();
        Ok(Picture::Yuv(SourceFrame {
            format: f.format,
            size: f.size,
            planes: [&f.planes[0].data, &f.planes[1].data, &f.planes[2].data],
            strides: [f.planes[0].stride, f.planes[1].stride, f.planes[2].stride],
            colour: video.colour.resolve_defaults(f.size.height),
            hdr: video.hdr,
            rotation: video.rotation,
            pixel_aspect: video.pixel_aspect,
            display: None,
        }))
    }

    /// The matte as decoded: full range, so its luma is the alpha (within the encode's error)
    /// and frame `i` of the clip reads matte frame `i`.
    fn matte(&mut self, l: &Layer, m: &MaskPlan) -> Result<Arc<MattePicture>, LayerIssue> {
        let clip_index = {
            let s = l.source.as_ref().unwrap();
            let reader = self.reader(&s.asset);
            frame_at(reader.table(), s.time).index
        };
        let reader = self.reader(&m.matte);
        let video = reader.info().video.clone().unwrap();
        let index = frame_at(reader.table(), m.time).index;
        assert_eq!(index, clip_index, "one matte frame per source frame");
        let f = reader.frame(index).unwrap();
        let (w, h) = (f.size.width as usize, f.size.height as usize);
        let p = &f.planes[0];
        let luma: Vec<u8> = (0..h)
            .flat_map(|y| p.data[y * p.stride..y * p.stride + w].iter().copied())
            .collect();
        let range = video.colour.resolve_defaults(f.size.height).range;
        assert_eq!(range, Range::Full);
        Ok(Arc::new(MattePicture {
            size: f.size,
            luma,
            range,
        }))
    }
}

/// End to end: the producer's alpha, encoded, masks the clip in `media.look` with no skip, within
/// T1 of the CPU reference over the decoded matte, and the mask shows.
#[test]
fn mask_set_with_encoded_matte_renders() {
    if !gpu_or_skip("mask_set_with_encoded_matte_renders") {
        return;
    }
    let e = encoded_fixture();
    let times = [r("0"), r("1/2"), r("1")];
    let job = e.fx.job(Some(&e.manifest()));
    let mut p: Proc = spawn_with(&["media", "--warm"], &worker_env());
    assert!(p.hello().warm);
    let start = job.start(
        "media.look",
        serde_json::to_value(e.fx.params(&times)).unwrap(),
        &["in/snapshot.json", "in/manifest.json", "out/"],
    );
    p.send(&HostMsg::Start(start));
    let res: LookResult = serde_json::from_value(p.drive(no_calls).result().clone()).unwrap();
    assert!(res.skipped.is_empty(), "{:?}", res.skipped);
    for (frame, &t) in res.frames.iter().zip(&times) {
        let (size, rgba) = read_png(&job.out().join(&frame.file));
        assert_eq!(size, OUT);
        let want = e.reference(t);
        let t1 = compare::t1(&rgba, &want);
        assert!(compare::passes(&t1), "T1 at {t}: {t1:?}");
        // Outside the circle the clip is gone: black at the frame's top-left corner.
        assert_eq!(&rgba[..3], &[0, 0, 0], "masked at {t}");
    }
}
