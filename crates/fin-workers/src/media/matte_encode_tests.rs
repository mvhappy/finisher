//! The matte's chunk reader (memory bounded by one chunk) and its encoder policy over
//! `fin-codecs`' fake backends (a `gpu` encoder is never chosen for a matte).

use std::cell::RefCell;
use std::collections::HashMap;
use std::sync::Arc;

use fin_codecs::testing::fake::FakeEncoderBackend;
use fin_codecs::{DecoderBackend, EncoderBackend, ProbeResult};
use fin_media::jobs::{ALPHA_CHUNK_MAX_BYTES, chunk_count};
use fin_media::{FrameEntry, VideoCodec};

use super::*;

/// The chunks of `frames` frames of `size`, frame `i` filled with `i as u8`.
fn chunks_of(frames: u32, size: Size) -> HashMap<u32, Vec<u8>> {
    let px = size.width as usize * size.height as usize;
    (0..chunk_count(frames, size))
        .map(|k| {
            let h = chunk_header(k, frames, size);
            let mut b = h.encode().to_vec();
            for f in h.first..h.first + h.count {
                b.extend(std::iter::repeat_n(f as u8, px));
            }
            (k, b)
        })
        .collect()
}

/// Reading every frame in order holds one chunk at a time (the peak, counted when a chunk has been
/// read with whatever was still held, is one chunk's file, never two, however many chunks), reads
/// each chunk once, and a restart from frame 0 (an encoder fallback) reads chunk 0 again.
#[test]
fn memory_bounded_one_chunk() {
    let size = Size::new(64, 64);
    let frames = 200;
    let files = chunks_of(frames, size);
    assert_eq!(files.len(), 4);
    let reads = RefCell::new(Vec::new());
    let mut read = |k: u32, cap: u64| {
        reads.borrow_mut().push(k);
        let b = files[&k].clone();
        assert!(b.len() as u64 <= cap && cap <= ALPHA_CHUNK_MAX_BYTES);
        Ok(b)
    };
    let name = |k: u32| format!("in/alpha-{k:06}.bin");
    let mut c = Chunks::new(size, frames);
    for i in 0..frames {
        let f = c.frame(i, &mut read, &name).unwrap();
        assert_eq!(f.len(), 64 * 64);
        assert!(f.iter().all(|&v| v == i as u8), "frame {i}");
    }
    assert_eq!(*reads.borrow(), [0, 1, 2, 3]);
    assert_eq!(c.peak, files[&0].len(), "one full chunk at most");
    c.frame(0, &mut read, &name).unwrap();
    assert_eq!(reads.borrow().last(), Some(&0));
}

/// A chunk shorter than its header gives is `SHM_REFUSED {reason: truncated}`; one whose header
/// is another chunk's is `JOB_INPUT_INVALID {reason: header}`.
#[test]
fn short_and_misplaced_chunks_are_typed() {
    let size = Size::new(64, 64);
    let files = chunks_of(70, size);
    let name = |k: u32| format!("in/alpha-{k:06}.bin");
    let mut short = |k: u32, _| {
        let mut b = files[&k].clone();
        b.truncate(b.len() - 1);
        Ok(b)
    };
    let e = Chunks::new(size, 70)
        .frame(0, &mut short, &name)
        .unwrap_err();
    assert_eq!(
        (e.code.as_str(), &e.details["reason"]),
        ("SHM_REFUSED", &json!("truncated"))
    );
    assert_eq!(e.details["file"], "in/alpha-000000.bin");
    let mut swapped = |k: u32, _| Ok(files[&(1 - k)].clone());
    let e = Chunks::new(size, 70)
        .frame(0, &mut swapped, &name)
        .unwrap_err();
    assert_eq!(
        (e.code.as_str(), &e.details["reason"]),
        ("JOB_INPUT_INVALID", &json!("header"))
    );
}

struct Gray {
    dir: tempfile::TempDir,
}

impl Frames for Gray {
    fn frame(&mut self, _: u64) -> Result<RawFrame, CoreError> {
        let size = Size::new(64, 64);
        Ok(RawFrame::i420(
            size,
            vec![200; 64 * 64],
            vec![128; 32 * 32],
            vec![128; 32 * 32],
        ))
    }

    fn between(&mut self, _: u64) -> Result<(), CoreError> {
        Ok(())
    }

    fn output(&mut self) -> Result<std::fs::File, CoreError> {
        let root = JobDir::resolve(&self.dir.path().join("x")).unwrap().root;
        fin_shm::create_output(&root.with_file_name("matte.mp4"))
    }
}

fn table(frames: u32) -> SampleTable {
    let f = (0..frames)
        .map(|i| FrameEntry {
            pts: i64::from(i) * 1000,
            ct: i64::from(i) * 1000,
            duration: 1000,
            keyframe: i == 0,
            decode_index: i,
            offset: 0,
            size: 1,
        })
        .collect();
    SampleTable::new(30_000, f).unwrap()
}

fn probe(encoders: Vec<Arc<dyn EncoderBackend>>) -> ProbeResult {
    ProbeResult::new(Vec::<Arc<dyn DecoderBackend>>::new(), encoders)
}

/// Spec §6.2 (F3): a matte follows the export policy. No GPU vendor's encoder takes AV1 in the
/// backend table, so the matte's purpose is checked on H.264 (the codec of the macOS and Windows
/// mattes that follow 6B-1): a GPU vendor's encoder alone is `CODEC_UNAVAILABLE {reason:
/// gpuForDistributed}`, and beside the OS's own encoder the OS's is chosen, although hardware
/// comes first for a proxy. AV1 goes to SVT-AV1 (`tests/media_matte.rs`).
#[test]
fn encoder_policy_matte_purpose() {
    let t = table(4);
    let track = Track {
        timescale: 30_000,
        tick: 0,
        colour: MATTE_COLOUR,
        table: Some(&t),
    };
    let av1 = matte_config(Size::new(64, 64), nominal_rate(&t));
    assert_eq!(
        (av1.purpose, av1.codec),
        (EncodePurpose::Matte, VideoCodec::Av1)
    );
    let cfg = EncoderConfig {
        codec: VideoCodec::H264,
        ..av1
    };
    let gpu = FakeEncoderBackend::new("mf-hw", true, &[VideoCodec::H264]).arc();
    let mut src = Gray {
        dir: tempfile::tempdir().unwrap(),
    };
    let e =
        encode_pipeline::encode(&probe(vec![gpu.clone()]), &cfg, &track, 4, &mut src).unwrap_err();
    assert_eq!(e.code, "CODEC_UNAVAILABLE");
    assert_eq!(e.details["reason"], "gpuForDistributed", "{e:?}");
    let os = FakeEncoderBackend::new("mf-ms", false, &[VideoCodec::H264]).arc();
    let out = encode_pipeline::encode(&probe(vec![gpu, os]), &cfg, &track, 4, &mut src).unwrap();
    assert_eq!(out.entry.name, "mf-ms");
    // The same encoders serve a proxy's hardware first.
    let proxy = EncoderConfig {
        purpose: EncodePurpose::Proxy,
        ..cfg
    };
    let gpu = FakeEncoderBackend::new("mf-hw", true, &[VideoCodec::H264]).arc();
    let os = FakeEncoderBackend::new("mf-ms", false, &[VideoCodec::H264]).arc();
    let out = encode_pipeline::encode(&probe(vec![gpu, os]), &proxy, &track, 4, &mut src).unwrap();
    assert_eq!(out.entry.name, "mf-hw");
}

#[test]
fn nominal_rate_of_tables() {
    assert_eq!(nominal_rate(&table(30)), Rational::from_int(30));
    let ntsc = SampleTable::new(
        30_000,
        (0..10)
            .map(|i| FrameEntry {
                pts: i * 1001,
                ct: i * 1001,
                duration: 1001,
                keyframe: i == 0,
                decode_index: i as u32,
                offset: 0,
                size: 1,
            })
            .collect(),
    )
    .unwrap();
    assert_eq!(nominal_rate(&ntsc), Rational::new(30_000, 1001).unwrap());
}
