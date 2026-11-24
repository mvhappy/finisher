//! `media.frames` v1 (plan 6B-2 Task 16, Decisions 13–17), driven over the envelope as a host
//! drives it (`fin-workers media`, cold): the feed's frames are the frames the sampling picks
//! (by their frame ids), a GPU other than the keyed one answers its own identity, a crash keeps
//! the chunks made, an offline original is `ORIGINALS_MISSING`, and the worker runs under 7C's
//! Landlock profile reading only its source. Needs a GPU adapter for the scale pass (`FIN_GPU`;
//! skipped with a notice without one, failed with `FIN_REQUIRE_GPU=1`).
// Tests build fixtures and read outputs by path (`scripts/clippy-allow.json`).
#![allow(clippy::disallowed_methods)]

mod media_support;
mod support;

use std::fs::File;
use std::path::{Path, PathBuf};

use fin_codecs::fixture::{ClipSpec, encode_all, fixture_config, pattern_clip, timing};
use fin_codecs::{FrameReader, ProbeResult, RawFrame, open_encoder};
use fin_compositor::Gpu;
use fin_container::{
    AudioTrackConfig, CodecConfig, Demuxer, Limits, Mp4Options, Mp4Writer, VideoTrackConfig,
};
use fin_core::Rational;
use fin_jobs::HostMsg;
use fin_media::backend::EncodePurpose;
use fin_media::cache::{EntryMeta, META_FILE};
use fin_media::frames::index_bin;
use fin_media::frames::{FEED_FILE, INDEX_FILE, chunk_name, sample_count};
use fin_media::jobs::{
    FeedFormat, FeedGpu, FeedMeta, FramesParams, FramesSample, FramesSource, MANIFEST_VERSION,
    ManifestAsset, ManifestFonts, OriginalFile, RenderManifest, frames_key,
};
use fin_media::testing::{Rect, read_id_rgba, read_id_y};
use fin_media::{ColourTags, Rotation, SampleTable, Size, frame_at};
use media_support::{av1_decoder, gpu_or_skip, worker_env};
use serde_json::{Value, json};
use support::{End, Ev, Job, Proc, Run, expect_of, no_calls, spawn_with};

fn r(n: i64, d: i64) -> Rational {
    Rational::new(n, d).unwrap()
}

fn original(p: &Path) -> OriginalFile {
    let e = serde_json::to_value(expect_of(p)).unwrap();
    OriginalFile {
        path: p.to_str().unwrap().into(),
        size: e["size"].as_u64().unwrap(),
        mtime_ns: e["mtimeNs"].as_str().unwrap().into(),
        file_id: e.get("fileId").and_then(Value::as_str).map(str::to_owned),
    }
}

struct Clip {
    _dir: tempfile::TempDir,
    path: PathBuf,
}

fn clip(frames: u32, size: Size) -> Clip {
    let dir = tempfile::tempdir().unwrap();
    let path = std::fs::canonicalize(dir.path()).unwrap().join("clip.mp4");
    let spec = ClipSpec {
        frames,
        size,
        keyint: 10,
        ..ClipSpec::default()
    };
    std::fs::write(&path, pattern_clip(&spec).unwrap()).unwrap();
    Clip { _dir: dir, path }
}

/// The manifest naming asset `a1` (fingerprint `fp`) at `path`, or with no file.
fn manifest(fp: &str, path: Option<&Path>) -> RenderManifest {
    RenderManifest {
        version: MANIFEST_VERSION,
        assets: vec![ManifestAsset {
            asset: "a1".into(),
            kind: fin_core::AssetKind::Media,
            fingerprint: fp.into(),
            original: path.map(original),
            proxies: vec![],
            refused: None,
        }],
        fonts: ManifestFonts::default(),
        pcm: Default::default(),
    }
}

fn write_manifest(job: &Job, m: &RenderManifest) {
    std::fs::write(job.path("in/manifest.json"), serde_json::to_vec(m).unwrap()).unwrap();
}

fn job_for(fp: &str, path: Option<&Path>) -> Job {
    let job = Job::new();
    write_manifest(&job, &manifest(fp, path));
    job
}

/// This machine's feed identity: the GPU the worker opens (`FIN_GPU`).
fn feed_gpu() -> FeedGpu {
    Gpu::from_env(false).unwrap().feed_gpu()
}

fn table_of(path: &Path) -> SampleTable {
    Demuxer::open(File::open(path).unwrap(), &Limits::default())
        .unwrap()
        .video()
        .unwrap()
        .table
        .clone()
}

/// The params a host plans for `c` (its probe: display size, frames, duration).
fn params(fp: &str, c: &Clip, sample: FramesSample, max_side: u16, gpu: FeedGpu) -> FramesParams {
    let info = Demuxer::open(File::open(&c.path).unwrap(), &Limits::default())
        .unwrap()
        .info()
        .clone();
    let video = info.video.clone().unwrap();
    let frames = sample_count(&sample, None, video.frames, info.duration).unwrap();
    let class = av1_decoder().1;
    let key = frames_key(fp, max_side, FeedFormat::Rgb8, &sample, None, &gpu, class);
    let mut p = FramesParams {
        source: FramesSource {
            fingerprint: fp.into(),
            asset: "a1".into(),
        },
        sample,
        max_side,
        format: FeedFormat::Rgb8,
        range: None,
        gpu,
        decoder_class: class,
        display: video.display,
        frames,
        chunks: 0,
        key: key.to_string(),
        only: None,
        project_id: None,
        branch: None,
    };
    p.chunks = p.layout().unwrap().chunks;
    p
}

const FILES: [&str; 2] = ["in/manifest.json", "out/"];

fn go_with(job: &Job, p: &FramesParams, env: &[(&'static str, String)]) -> Run {
    let mut e = worker_env();
    e.extend_from_slice(env);
    let mut w: Proc = spawn_with(&["media"], &e);
    w.hello();
    let start = job.start("media.frames", serde_json::to_value(p).unwrap(), &FILES);
    w.send(&HostMsg::Start(start));
    w.drive(no_calls)
}

fn go(job: &Job, p: &FramesParams) -> Run {
    go_with(job, p, &[])
}

fn items(run: &Run) -> Vec<(String, Value)> {
    run.events
        .iter()
        .filter_map(|e| match e {
            Ev::Item(i, Some(v)) => Some((i.clone(), v.clone())),
            _ => None,
        })
        .collect()
}

fn failed(run: &Run) -> Vec<(String, String)> {
    run.events
        .iter()
        .filter_map(|e| match e {
            Ev::ItemFailed(i, code) => Some((i.clone(), code.clone())),
            _ => None,
        })
        .collect()
}

fn result(run: &Run) -> Value {
    match &run.end {
        End::Result(v) => v.clone(),
        other => panic!("{other:?}"),
    }
}

fn entry(job: &Job, key: &str) -> PathBuf {
    job.out().join(key)
}

/// Every frame id of `path` in presentation order.
fn ids(path: &Path) -> Vec<Option<u32>> {
    let mut reader = FrameReader::open(
        File::open(path).unwrap(),
        &Limits::default(),
        &ProbeResult::software_only(),
    )
    .unwrap();
    (0..reader.table().len())
        .map(|i| {
            let f = reader.frame(i).unwrap();
            let p = &f.planes[0];
            let y: Vec<u8> = (0..f.size.height)
                .flat_map(|row| p.row(row, 1).to_vec())
                .collect();
            read_id_y(&y, f.size.width, f.size.height)
        })
        .collect()
}

/// The frame id an `rgb8` feed frame shows.
fn feed_id(rgb: &[u8], size: Size) -> Option<u32> {
    let rgba: Vec<u8> = rgb
        .chunks(3)
        .flat_map(|c| [c[0], c[1], c[2], 255])
        .collect();
    read_id_rgba(
        &rgba,
        size.width,
        size.height,
        Rect {
            x: 0.0,
            y: 0.0,
            width: size.width as f64,
            height: size.height as f64,
        },
    )
}

/// The entry's frames, in feed order, with their index entries.
fn feed_frames(dir: &Path) -> (FeedMeta, Vec<(index_bin::FeedIndexEntry, Vec<u8>)>) {
    let meta: FeedMeta =
        serde_json::from_slice(&std::fs::read(dir.join(FEED_FILE)).unwrap()).unwrap();
    let index = index_bin::decode(&std::fs::read(dir.join(INDEX_FILE)).unwrap()).unwrap();
    let frame = meta.width as usize * meta.height as usize * 3;
    let frames = index
        .into_iter()
        .map(|e| {
            let chunk = std::fs::read(dir.join(chunk_name(e.chunk))).unwrap();
            let at = e.offset as usize;
            (e, chunk[at..at + frame].to_vec())
        })
        .collect();
    (meta, frames)
}

/// A pattern clip of `frames` frames at 30 fps with an audio track of `audio` samples at
/// 48 kHz beside it (packets no decoder reads: only its length matters, `MediaInfo.duration`).
fn av_clip(frames: u32, size: Size, audio: u64) -> Clip {
    let spec = ClipSpec {
        frames,
        size,
        keyint: 10,
        ..ClipSpec::default()
    };
    let config = fixture_config(&spec, fin_media::VideoCodec::Av1);
    assert_eq!(config.purpose, EncodePurpose::TestFixture);
    let mut enc = open_encoder(&config, &ProbeResult::software_only()).unwrap();
    let packets = encode_all(&mut enc, frames, |i| {
        let p = fin_media::testing::pattern(i, size.width, size.height, spec.seed);
        RawFrame::i420(size, p.y, p.u, p.v)
    })
    .unwrap();
    let (timescale, tick) = timing(spec.rate);
    let mut w = Mp4Writer::new(std::io::Cursor::new(Vec::new()), Mp4Options::default()).unwrap();
    let v = w
        .add_video(VideoTrackConfig {
            config: enc.config().unwrap(),
            coded: size,
            timescale,
            rotation: Rotation::R0,
            pixel_aspect: Rational::from_int(1),
            colour: ColourTags::BT709,
            hdr: None,
        })
        .unwrap();
    let a = w
        .add_audio(AudioTrackConfig {
            config: CodecConfig::Other { fourcc: *b"ac-3" },
            sample_rate: 48_000,
            channels: 2,
            priming: 0,
            presented: Some(audio),
        })
        .unwrap();
    for pk in &packets {
        let at = pk.pts * tick as i64;
        w.write(v, &pk.data, at, at, tick, pk.keyframe).unwrap();
    }
    for k in 0..audio.div_ceil(1536) {
        let at = k as i64 * 1536;
        w.write(a, &[0x5a; 64], at, at, 1536, true).unwrap();
    }
    let dir = tempfile::tempdir().unwrap();
    let path = std::fs::canonicalize(dir.path()).unwrap().join("clip.mp4");
    std::fs::write(&path, w.finish().unwrap().into_inner()).unwrap();
    Clip { _dir: dir, path }
}

#[test]
fn trailing_planned_chunks_are_empty() {
    if !gpu_or_skip("trailing_planned_chunks_are_empty") {
        return;
    }
    // 4 video frames (2/15 s) beside 1 s of audio: `MediaInfo.duration` is the audio's, so a
    // 30 fps rate is planned at 30 frames, 4 chunks of 9 at 1024 × 576 rgb8; the video fills
    // chunk 0 alone (the declared deviation of review S1).
    let c = av_clip(4, Size::new(1024, 576), 48_000);
    let p = params(
        "fp",
        &c,
        FramesSample::Rate { fps: r(30, 1) },
        1024,
        feed_gpu(),
    );
    assert_eq!((p.frames, p.chunks), (30, 4));
    let job = job_for("fp", Some(&c.path));
    let run = go(&job, &p);
    assert!(failed(&run).is_empty(), "{:?}", run.events);
    let got = items(&run);
    assert_eq!(got.len(), 4);
    assert_eq!(got[0].1["frames"], 4);
    for (i, v) in &got[1..] {
        assert_eq!(v["frames"], 0, "item {i}");
        assert_eq!(v["bytes"], 0, "item {i}");
    }
    assert_eq!(result(&run)["complete"], true);
    let dir = entry(&job, &p.key);
    let (meta, frames) = feed_frames(&dir);
    assert_eq!(meta.frames, 4);
    assert_eq!(
        meta.frames as usize,
        frames.len(),
        "feed.json and index.bin agree"
    );
    assert_eq!(
        meta.out_of_range, 26,
        "the planned times past the video's end"
    );
    assert!(
        !dir.join(chunk_name(1)).exists(),
        "an empty chunk has no file"
    );
    // The entry commits: its meta.json lists the one chunk, the index and feed.json.
    let m: EntryMeta =
        serde_json::from_slice(&std::fs::read(dir.join(META_FILE)).unwrap()).unwrap();
    m.check().unwrap();
    let mut names: Vec<_> = m.files.iter().map(|f| f.name.as_str()).collect();
    names.sort();
    assert_eq!(names, [FEED_FILE, "frames-0.bin", INDEX_FILE]);
}

#[test]
fn feed_frame_ids_exact() {
    if !gpu_or_skip("feed_frame_ids_exact") {
        return;
    }
    let c = clip(20, Size::new(320, 180));
    let table = table_of(&c.path);
    let want = ids(&c.path);
    assert!(want.iter().all(Option::is_some));
    let gpu = feed_gpu();
    for sample in [
        FramesSample::Stride { every_frames: 3 },
        FramesSample::Rate { fps: r(10, 1) },
        FramesSample::Times {
            times: vec![r(1, 2), r(0, 1), r(1001, 60_000), r(100, 1)],
        },
    ] {
        let p = params("fp", &c, sample.clone(), 320, gpu.clone());
        let job = job_for("fp", Some(&c.path));
        let run = go(&job, &p);
        assert!(failed(&run).is_empty(), "{sample:?}: {:?}", run.events);
        assert_eq!(items(&run).len(), p.chunks as usize);
        assert_eq!(result(&run)["complete"], true, "{sample:?}");
        let dir = entry(&job, &p.key);
        let (meta, frames) = feed_frames(&dir);
        assert_eq!((meta.width, meta.height), (320, 180), "never upscaled");
        assert_eq!(meta.gpu, gpu);
        assert_eq!(meta.frames as usize, frames.len());
        for (k, (e, px)) in frames.iter().enumerate() {
            let index = e.original_index as usize;
            assert_eq!(e.pts, table.pts_seconds(index));
            let picked = match &sample {
                FramesSample::Stride { every_frames } => k * *every_frames as usize,
                FramesSample::Rate { fps } => {
                    frame_at(&table, r(k as i64 * fps.den(), fps.num())).index
                }
                FramesSample::Times { times } => frame_at(&table, times[k]).index,
            };
            assert_eq!(index, picked, "{sample:?} frame {k}");
            assert_eq!(
                feed_id(px, Size::new(320, 180)),
                want[index],
                "{sample:?} frame {k}"
            );
        }
        if let FramesSample::Times { .. } = sample {
            assert_eq!(meta.out_of_range, 1, "100 s is past the clip");
        }
        // The entry is what the cache commits: every file listed, a key that recomputes.
        let m: EntryMeta =
            serde_json::from_slice(&std::fs::read(dir.join(META_FILE)).unwrap()).unwrap();
        m.check().unwrap();
        assert_eq!(m.recipe, "frames");
        assert!(m.media.is_some(), "the source's MediaInfo");
        let names: Vec<_> = m.files.iter().map(|f| f.name.as_str()).collect();
        assert!(
            names.contains(&INDEX_FILE) && names.contains(&FEED_FILE),
            "{names:?}"
        );
    }
}

#[test]
fn adapter_mismatch_returns_actual_identity() {
    if !gpu_or_skip("adapter_mismatch_returns_actual_identity") {
        return;
    }
    let c = clip(4, Size::new(320, 180));
    let other = FeedGpu {
        backend: "vulkan".into(),
        name: "another GPU".into(),
        vendor: 0x1002,
        device: 0x7550,
        software: false,
        driver_id: "ffffffffffffffff".into(),
    };
    let p = params(
        "fp",
        &c,
        FramesSample::Stride { every_frames: 1 },
        256,
        other.clone(),
    );
    let job = job_for("fp", Some(&c.path));
    let run = go(&job, &p);
    let f = failed(&run);
    assert_eq!(f.len(), p.chunks as usize, "{:?}", run.events);
    assert!(f.iter().all(|(_, code)| code == "GPU_UNAVAILABLE"));
    let details = run.item_errors[0].1.details.clone();
    assert_eq!(details["reason"], "adapterChanged");
    let actual: FeedGpu = serde_json::from_value(details["actual"].clone()).unwrap();
    assert_eq!(
        actual,
        feed_gpu(),
        "the worker's own identity, for the host to re-key"
    );
    assert_eq!(details["expected"], json!(other));
    assert!(
        !entry(&job, &p.key).exists(),
        "nothing is written for a feed keyed for another GPU"
    );
}

#[test]
fn crash_in_chunk_retries_only_that_chunk() {
    if !gpu_or_skip("crash_in_chunk_retries_only_that_chunk") {
        return;
    }
    // 1024 × 576 rgb8 is 1,769,472 bytes: 9 frames a chunk, 20 frames in 3 chunks.
    let c = clip(20, Size::new(1024, 576));
    // `CrashAfter(1)` (`src/media/fp_faults.rs`).
    let fp = "fp2:7e57fa1706010000000000000000000000000000000000000000000000000000";
    let p = params(
        fp,
        &c,
        FramesSample::Stride { every_frames: 1 },
        1024,
        feed_gpu(),
    );
    assert_eq!(p.chunks, 3);
    let job = job_for(fp, Some(&c.path));
    let first = go(&job, &p);
    assert!(matches!(first.end, End::Died(_)), "{:?}", first.end);
    let acked: Vec<_> = items(&first).into_iter().map(|(i, _)| i).collect();
    assert_eq!(acked, ["0"], "{:?}", first.events);
    let dir = entry(&job, &p.key);
    assert!(
        !dir.join(META_FILE).exists(),
        "an unfinished entry has no meta.json"
    );
    assert!(!dir.join(INDEX_FILE).exists());
    let chunk0 = dir.join(chunk_name(0));
    let before = (
        std::fs::read(&chunk0).unwrap(),
        std::fs::metadata(&chunk0).unwrap().modified().unwrap(),
    );
    // The engine's retry: the chunks not acknowledged, in the same job directory.
    let mut retry = p.clone();
    retry.only = Some(vec!["1".into(), "2".into()]);
    let second = go(&job, &retry);
    let got: Vec<_> = items(&second).into_iter().map(|(i, _)| i).collect();
    assert_eq!(got, ["1", "2"], "{:?}", second.end);
    assert_eq!(result(&second)["complete"], true);
    let after = (
        std::fs::read(&chunk0).unwrap(),
        std::fs::metadata(&chunk0).unwrap().modified().unwrap(),
    );
    assert_eq!(after, before, "chunk 0 was kept, not made again");
    let (meta, frames) = feed_frames(&dir);
    assert_eq!(meta.frames, 20);
    assert_eq!(frames.len(), 20);
    let want = ids(&c.path);
    for (k, (e, px)) in frames.iter().enumerate() {
        assert_eq!(e.original_index as usize, k);
        assert_eq!(feed_id(px, Size::new(1024, 576)), want[k], "frame {k}");
    }
}

/// An entry that fails its check once every chunk is acknowledged (#254): the items keep their
/// one report each, and the check's refusal is the job's.
#[test]
fn a_failed_finish_fails_the_job_not_the_acknowledged_items() {
    if !gpu_or_skip("a_failed_finish_fails_the_job_not_the_acknowledged_items") {
        return;
    }
    let c = clip(20, Size::new(1024, 576));
    // `CrashAfter(1)` (`fp_faults`), its own asset (`f1`).
    let fp = "fp2:7e57fa170601f100000000000000000000000000000000000000000000000000";
    let p = params(
        fp,
        &c,
        FramesSample::Stride { every_frames: 1 },
        1024,
        feed_gpu(),
    );
    let job = job_for(fp, Some(&c.path));
    let first = go(&job, &p);
    assert!(matches!(first.end, End::Died(_)), "{:?}", first.end);
    // Chunk 0, kept from the first attempt, is no longer its frames' bytes.
    let chunk0 = entry(&job, &p.key).join(chunk_name(0));
    let mut bytes = std::fs::read(&chunk0).unwrap();
    bytes.push(0);
    std::fs::write(&chunk0, bytes).unwrap();
    let mut retry = p.clone();
    retry.only = Some(vec!["1".into(), "2".into()]);
    let second = go(&job, &retry);
    let got: Vec<_> = items(&second).into_iter().map(|(i, _)| i).collect();
    assert_eq!(got, ["1", "2"], "{:?}", second.events);
    assert_eq!(failed(&second), [], "acknowledged items reported again");
    match &second.end {
        End::Error(e) => assert_eq!(e.code, "MEDIA_CORRUPT", "{e:?}"),
        other => panic!("{other:?}"),
    }
    assert!(!entry(&job, &p.key).join(META_FILE).exists());
}

#[test]
fn original_missing_is_originals_missing() {
    if !gpu_or_skip("original_missing_is_originals_missing") {
        return;
    }
    let c = clip(4, Size::new(320, 180));
    let p = params(
        "fp",
        &c,
        FramesSample::Stride { every_frames: 1 },
        256,
        feed_gpu(),
    );
    // The manifest names no file (the original is offline).
    let job = job_for("fp", None);
    let run = go(&job, &p);
    assert_eq!(failed(&run)[0].1, "ORIGINALS_MISSING", "{:?}", run.events);
    assert!(!entry(&job, &p.key).exists());
    // The file went away after the host listed it.
    let job = job_for("fp", Some(&c.path));
    let gone = c.path.with_file_name("gone.mp4");
    std::fs::rename(&c.path, &gone).unwrap();
    let run = go(&job, &p);
    assert_eq!(failed(&run)[0].1, "ORIGINALS_MISSING", "{:?}", run.events);
    std::fs::rename(&gone, &c.path).unwrap();
}

#[cfg(target_os = "linux")]
mod landlock {
    use std::ffi::OsString;

    use fin_jobhost::spawner::{PathGrant, Profile, Program, Qos, Role, SpawnRequest};
    use fin_jobs::FileMode;
    use fin_jobs::sandbox::{ENV, SelfSandbox};
    use fin_sandbox::linux::landlock::{Support, query};
    use fin_sandbox::spawner::grants::worker_input;

    use super::*;

    fn available() -> bool {
        match query() {
            Support::Abi(_) => true,
            other => {
                assert_ne!(
                    std::env::var("FIN_REQUIRE_LANDLOCK").as_deref(),
                    Ok("1"),
                    "FIN_REQUIRE_LANDLOCK=1 but Landlock answers {other:?}"
                );
                eprintln!("under_landlock_reads_only_its_source: skipped ({other:?})");
                false
            }
        }
    }

    /// A job directory `<srv>/jobs/<random>/` with `in/`, `out/` and `tmp/`.
    fn server_job(srv: &Path) -> Job {
        std::fs::create_dir_all(srv.join("jobs")).unwrap();
        let dir = tempfile::Builder::new()
            .prefix("job-")
            .tempdir_in(srv.join("jobs"))
            .unwrap();
        for d in ["in", "out", "tmp"] {
            std::fs::create_dir_all(dir.path().join(d)).unwrap();
        }
        Job { dir }
    }

    /// The `worker` input the job host's spawner maps a cold media job reading `reads` to. The
    /// grants here are the test's: the kind's own (`framesReads`, `KindSpec.reads` to the
    /// spawner) are proven by `apps/finisherd/test/media-sandbox.test.ts` (#254).
    fn confinement(srv: &Path, job: &Job, reads: &[PathBuf]) -> (&'static str, String) {
        let g = |path: PathBuf, mode| PathGrant { path, mode };
        let mut grants = vec![
            g(job.path("in/manifest.json"), FileMode::Read),
            g(job.out(), FileMode::ReadWrite),
            g(job.path("tmp"), FileMode::ReadWrite),
        ];
        grants.extend(reads.iter().map(|p| g(p.clone(), FileMode::Read)));
        let req = SpawnRequest {
            role: Role::Worker,
            profile: Profile::Worker,
            family: "media".into(),
            program: Program::Bundled("fin-workers".into()),
            args: vec![],
            env: vec![(OsString::from("TMPDIR"), job.path("tmp").into())],
            cwd: job.dir.path().to_path_buf(),
            grants,
            qos: Qos::Normal,
            label: "media".into(),
            limits: Default::default(),
        };
        let input = worker_input(&req, srv).expect("the spawner maps a media job");
        let s = SelfSandbox {
            profile: "worker".into(),
            args: serde_json::to_value(&input).unwrap(),
        };
        (ENV, serde_json::to_string(&s).unwrap())
    }

    #[test]
    fn under_landlock_reads_only_its_source() {
        if !gpu_or_skip("under_landlock_reads_only_its_source") || !available() {
            return;
        }
        let d = tempfile::tempdir().unwrap();
        let base = std::fs::canonicalize(d.path()).unwrap();
        let srv = base.join("srv");
        let c = clip(6, Size::new(320, 180));
        let p = params(
            "fp",
            &c,
            FramesSample::Stride { every_frames: 1 },
            256,
            feed_gpu(),
        );
        // Granted its source: the feed is made, the same bytes as unconfined.
        let job = server_job(&srv);
        write_manifest(&job, &manifest("fp", Some(&c.path)));
        let run = go_with(
            &job,
            &p,
            &[confinement(&srv, &job, std::slice::from_ref(&c.path))],
        );
        assert!(failed(&run).is_empty(), "{:?}", run.events);
        assert_eq!(result(&run)["complete"], true);
        let open = job_for("fp", Some(&c.path));
        assert!(failed(&go(&open, &p)).is_empty());
        for name in [chunk_name(0), INDEX_FILE.into(), FEED_FILE.into()] {
            assert_eq!(
                std::fs::read(entry(&job, &p.key).join(&name)).unwrap(),
                std::fs::read(entry(&open, &p.key).join(&name)).unwrap(),
                "{name}: confined and unconfined"
            );
        }
        // Not granted its source (another file is): the original cannot be read.
        let other = c.path.with_file_name("other.mp4");
        std::fs::copy(&c.path, &other).unwrap();
        let job = server_job(&srv);
        write_manifest(&job, &manifest("fp", Some(&c.path)));
        let run = go_with(&job, &p, &[confinement(&srv, &job, &[other])]);
        assert_eq!(failed(&run)[0].1, "ORIGINALS_MISSING", "{:?}", run.events);
        assert!(!entry(&job, &p.key).join(META_FILE).exists());
    }
}
