//! A source over 4 GiB end to end (#869): its sample offsets past 2^31 and 2^32, its `mdat` a
//! 64-bit box and its `moov` after it, read by the probe, the demuxer, the decoder, the
//! `media.proxy` job and the `media.hash` job, and within the linked-file limits. The file is
//! made at test time from a small AV1 pattern clip, its samples moved past a hole of
//! [`HOLE`] bytes (sparse where the filesystem allows), and never committed.
//!
//! Heavy (a 4.3 GiB file, every byte of it hashed twice): it runs only with
//! `FIN_LARGE_SOURCE_TEST=1`, else it returns with a notice. The proxy step needs a GPU adapter
//! as the other proxy tests do (`FIN_GPU`; skipped with a notice without one, failed with
//! `FIN_REQUIRE_GPU=1`).
//! `FIN_LARGE_SOURCE_TEST=1 cargo test --release -p fin-workers --test large_source -- --nocapture`
// Tests build fixtures and read outputs by path (`clippy-allow.json`).
#![allow(clippy::disallowed_methods)]

use crate::media_support;
use crate::support;

use std::fs::File;
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::Path;

use fin_codecs::fixture::{ClipSpec, pattern_clip};
use fin_codecs::{FrameReader, ProbeResult};
use fin_container::{Demuxer, Limits};
use fin_jobs::HostMsg;
use fin_library::params::{FileLine, LibraryHashParams};
use fin_media::Size;
use fin_media::jobs::{
    InputName, MANIFEST_VERSION, ManifestAsset, ManifestFonts, ProxyCodec, ProxyParams,
    ProxyResult, ProxySourceAudio, ProxyTier, RenderManifest, proxy_key,
};
use fin_media::testing::read_id_y;
use media_support::{av1_decoder, gpu_or_skip, worker_env};
use serde_json::Value;
use support::{
    End, Ev, Job, binding, bound_file, expect_of, identity_of, no_calls, rel, run_job, spawn_with,
    write_manifest,
};

/// The hole before the samples: past 2^32 by 256 MiB, so every sample offset is over both.
const HOLE: u64 = (4 << 30) + (256 << 20);

/// The top-level boxes of an MP4 file: `(type, start, header length, end)`.
fn boxes(b: &[u8]) -> Vec<([u8; 4], usize, usize, usize)> {
    let mut out = Vec::new();
    let mut at = 0;
    while at + 8 <= b.len() {
        let size = u32::from_be_bytes(b[at..at + 4].try_into().unwrap()) as usize;
        let kind: [u8; 4] = b[at + 4..at + 8].try_into().unwrap();
        let (header, len) = match size {
            0 => (8, b.len() - at),
            1 => (
                16,
                u64::from_be_bytes(b[at + 8..at + 16].try_into().unwrap()) as usize,
            ),
            n => (8, n),
        };
        out.push((kind, at, header, at + len));
        at += len;
    }
    out
}

fn boxed(kind: &[u8; 4], body: &[u8]) -> Vec<u8> {
    let mut out = ((body.len() + 8) as u32).to_be_bytes().to_vec();
    out.extend_from_slice(kind);
    out.extend_from_slice(body);
    out
}

/// `b` (boxes) with every chunk offset table a `co64` whose offsets are moved by `delta`, the
/// containers on the way to it rebuilt to their new sizes.
fn moved(b: &[u8], delta: u64) -> Vec<u8> {
    let mut out = Vec::new();
    for (kind, start, header, end) in boxes(b) {
        let body = &b[start + header..end];
        match &kind {
            b"moov" | b"trak" | b"mdia" | b"minf" | b"stbl" => {
                out.extend(boxed(&kind, &moved(body, delta)));
            }
            b"stco" | b"co64" => {
                let wide = &kind == b"co64";
                let n = u32::from_be_bytes(body[4..8].try_into().unwrap()) as usize;
                let mut table = body[..8].to_vec();
                for i in 0..n {
                    let o = if wide {
                        u64::from_be_bytes(body[8 + i * 8..16 + i * 8].try_into().unwrap())
                    } else {
                        u64::from(u32::from_be_bytes(
                            body[8 + i * 4..12 + i * 4].try_into().unwrap(),
                        ))
                    };
                    table.extend_from_slice(&(o + delta).to_be_bytes());
                }
                out.extend(boxed(b"co64", &table));
            }
            _ => out.extend_from_slice(&b[start..end]),
        }
    }
    out
}

/// Writes `small` (a non-fragmented MP4) to `dest` with its samples [`HOLE`] bytes further on:
/// `ftyp`, one 64-bit `mdat` (the hole, then the media data), then the `moov` (its offsets
/// `co64`). The hole is seeked over, so it is sparse where the filesystem allows.
fn write_large(small: &[u8], dest: &Path) {
    let top = boxes(small);
    let find = |k: &[u8; 4]| *top.iter().find(|b| &b.0 == k).expect("box");
    let (_, fs, _, fe) = find(b"ftyp");
    let (_, ms, mh, me) = find(b"mdat");
    let (_, vs, _, ve) = find(b"moov");
    let payload = &small[ms + mh..me];
    let starts = (fe - fs + 16) as u64;
    let delta = starts + HOLE - (ms + mh) as u64;
    let mut f = File::create(dest).unwrap();
    f.write_all(&small[fs..fe]).unwrap();
    f.write_all(&1u32.to_be_bytes()).unwrap();
    f.write_all(b"mdat").unwrap();
    f.write_all(&(16 + HOLE + payload.len() as u64).to_be_bytes())
        .unwrap();
    f.seek(SeekFrom::Current(HOLE as i64)).unwrap();
    f.write_all(payload).unwrap();
    f.write_all(&moved(&small[vs..ve], delta)).unwrap();
    f.sync_all().unwrap();
}

fn demux(path: &Path) -> Demuxer<File> {
    Demuxer::open(File::open(path).unwrap(), &Limits::default()).unwrap()
}

/// Every sample of the video track in decode order: its info and its bytes.
fn samples(path: &Path) -> Vec<(fin_container::SampleInfo, Vec<u8>)> {
    let mut d = demux(path);
    let v = d.video().unwrap().clone();
    (0..v.sample_count())
        .map(|i| {
            let mut buf = Vec::new();
            d.read_sample(v.track, i as u32, &mut buf).unwrap();
            (v.sample(i).unwrap(), buf)
        })
        .collect()
}

/// Every frame id of `path` in presentation order (decoded with dav1d).
fn ids(path: &Path) -> Vec<Option<u32>> {
    let mut r = FrameReader::open(
        File::open(path).unwrap(),
        &Limits::default(),
        &ProbeResult::software_only(),
    )
    .unwrap();
    (0..r.table().len())
        .map(|i| {
            let f = r.frame(i).unwrap();
            let p = &f.planes[0];
            let y: Vec<u8> = (0..f.size.height)
                .flat_map(|row| p.row(row, 1).to_vec())
                .collect();
            read_id_y(&y, f.size.width, f.size.height)
        })
        .collect()
}

/// The BLAKE3 of every byte of `path`, read here.
fn blake3_of(path: &Path) -> String {
    let mut f = File::open(path).unwrap();
    let mut h = blake3::Hasher::new();
    let mut buf = vec![0u8; 4 << 20];
    loop {
        let n = f.read(&mut buf).unwrap();
        if n == 0 {
            break;
        }
        h.update(&buf[..n]);
    }
    format!("blake3:{}", h.finalize().to_hex())
}

/// The `media.proxy` scrub proxy of `path` (asset `a1`, fingerprint `fp`): its result and its job.
fn proxy(path: &Path) -> (ProxyResult, Job) {
    let job = Job::new();
    let m = RenderManifest {
        version: MANIFEST_VERSION,
        assets: vec![ManifestAsset {
            asset: "a1".into(),
            kind: fin_core::AssetKind::Media,
            fingerprint: "fp".into(),
            input: InputName::asset("a1").unwrap(),
            proxies: Vec::new(),
        }],
        fonts: ManifestFonts::default(),
        pcm: Default::default(),
    };
    write_manifest(
        &job,
        &m,
        &binding([(InputName::asset("a1").unwrap(), bound_file(path))]),
    );
    let (tier, codec, class, audio) = (
        ProxyTier::Scrub,
        ProxyCodec::Av1,
        av1_decoder().1,
        ProxySourceAudio::None,
    );
    let p = ProxyParams {
        fingerprint: "fp".into(),
        tier,
        codec,
        decoder_class: class,
        audio,
        key: proxy_key("fp", tier, codec, class, audio).to_string(),
        asset: Some("a1".into()),
        file: None,
        project_id: None,
        branch: None,
        display: None,
        intra_ok: false,
    };
    let mut w = spawn_with(&["media"], &worker_env());
    w.hello();
    let start = job.start(
        "media.proxy",
        serde_json::to_value(&p).unwrap(),
        &["in/manifest.json", "out/"],
    );
    w.send(&HostMsg::Start(start));
    let run = w.drive(no_calls);
    assert!(matches!(run.end, End::Result(_)), "{:?}", run.end);
    let r = run
        .events
        .iter()
        .find_map(|e| match e {
            Ev::Item(i, Some(v)) if i == "fp" => Some(serde_json::from_value(v.clone()).unwrap()),
            Ev::ItemFailed(i, code) if i == "fp" => panic!("the proxy failed: {code}"),
            _ => None,
        })
        .unwrap_or_else(|| panic!("no outcome: {:?}", run.events));
    (r, job)
}

/// The `media.hash` job's hash of `name` in `root`.
fn hash_job(root: &Path, name: &str) -> String {
    let job = Job::new();
    let line = FileLine {
        id: 1,
        rel: rel(&[name]),
        expect: expect_of(&root.join(name)),
    };
    job.write_in("in/files.ndjson", &[serde_json::to_value(&line).unwrap()]);
    let p = LibraryHashParams {
        library: "project".into(),
        root: root.to_str().unwrap().into(),
        hydrate: false,
        read_bps: None,
        volume: identity_of(root),
        files: "in/files.ndjson".into(),
        items: vec!["1".into()],
    };
    let start = job.start(
        "media.hash",
        serde_json::to_value(&p).unwrap(),
        &["in/files.ndjson"],
    );
    let run = run_job(start).drive(|method, _| panic!("a hash job makes no call, got {method}"));
    run.events
        .iter()
        .find_map(|e| match e {
            Ev::Item(i, Some(Value::String(h))) if i == "1" => Some(h.clone()),
            _ => None,
        })
        .unwrap_or_else(|| panic!("no hash: {:?}", run.events))
}

#[test]
fn a_source_over_4_gib_probes_demuxes_proxies_and_hashes() {
    if std::env::var("FIN_LARGE_SOURCE_TEST").as_deref() != Ok("1") {
        eprintln!("a_source_over_4_gib: skipped (set FIN_LARGE_SOURCE_TEST=1 to run it)");
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let root = std::fs::canonicalize(dir.path()).unwrap();
    let spec = ClipSpec {
        frames: 30,
        size: Size::new(320, 180),
        keyint: 10,
        ..ClipSpec::default()
    };
    let bytes = pattern_clip(&spec).unwrap();
    let small = root.join("small.mp4");
    std::fs::write(&small, &bytes).unwrap();
    let big = root.join("big.mp4");
    write_large(&bytes, &big);
    let size = std::fs::metadata(&big).unwrap().len();
    assert!(size > HOLE, "{size}: past 2^32");

    // The probe: the same media, only the size and the fingerprint differ.
    let (p_small, p_big) = (
        fin_probe::probe(&small).unwrap(),
        fin_probe::probe(&big).unwrap(),
    );
    assert_eq!(p_big.kind, fin_core::AssetKind::Media);
    assert_eq!(p_big.size, size);
    assert_eq!(
        (p_big.duration, &p_big.video, &p_big.audio),
        (p_small.duration, &p_small.video, &p_small.audio)
    );
    // The demuxer: every sample past 2^32, its bytes the small file's.
    let (s_small, s_big) = (samples(&small), samples(&big));
    assert_eq!(s_small.len(), s_big.len());
    let shift = s_big[0].0.offset - s_small[0].0.offset;
    for (i, ((a, ab), (b, bb))) in s_small.iter().zip(&s_big).enumerate() {
        assert!(b.offset > 1 << 32, "{i}: {}", b.offset);
        assert_eq!(b.offset - a.offset, shift, "{i}: moved as a whole");
        assert_eq!(
            (a.dts, a.cts, a.duration, a.size, a.keyframe),
            (b.dts, b.cts, b.duration, b.size, b.keyframe),
            "{i}"
        );
        assert_eq!(ab, bb, "{i}: sample bytes");
    }
    assert_eq!(demux(&big).info(), demux(&small).info());

    // The decoder: every frame, in presentation order, the small file's.
    let want = ids(&small);
    assert!(want.iter().all(Option::is_some), "{want:?}");
    assert_eq!(ids(&big), want);

    // The proxy job: one proxy frame per original frame.
    if gpu_or_skip("a_source_over_4_gib: the proxy") {
        let (r, job) = proxy(&big);
        assert_eq!(r.frames, want.len() as u64);
        assert_eq!(ids(&job.out().join(&r.key).join("proxy.mp4")), want);
        eprintln!("a_source_over_4_gib: proxy {} frames, {}", r.frames, r.key);
    }

    // The hash job: the whole file's BLAKE3, every byte read.
    let hash = hash_job(&root, "big.mp4");
    assert_eq!(hash, blake3_of(&big));
    eprintln!("a_source_over_4_gib: {size} bytes, {hash}");

    // Within the linked-file limits: a linked media file has no size limit (#869).
    let checked = fin_probe::place::check(Some(&root), &big).unwrap();
    assert_eq!((checked.kind, checked.size), ("media", size));
}
