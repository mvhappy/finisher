//! The frame feed's pure parts (plan 6B-2 Task 15, Decisions 13, 14 and 16): the target size,
//! `index.bin`, the sampling through `frame_at`, the limits and the cache key.

use fin_core::Rational;
use fin_core::events::payloads::{AdapterPick, AdapterPinSource};
use fin_media::backend::VendorClass;
use fin_media::cache::{CacheKey, FRAMES, RECIPES};
use fin_media::frames::gpu::{EMPTY_DRIVER_ID, product_build_version};
use fin_media::frames::index_bin::{self, FeedIndexEntry};
use fin_media::frames::{
    CHUNK_BYTES, ChunkLayout, FEED_LIMITS, MAX_FEED_BYTES, MAX_FEED_FRAMES, check_entry,
    chunk_name, feed_size, out_of_range, sample_count, sample_frames,
};
use fin_media::jobs::{
    DecoderUsed, FeedColour, FeedFormat, FeedGpu, FeedMeta, FramesParams, FramesPlanRequest,
    FramesRange, FramesResult, FramesSample, FramesSource, GpuAdapter, frames_key,
    frames_key_input, plan_frames,
};
use fin_media::{FrameEntry, SampleTable, Size, VideoCodec};
use serde_json::json;

fn r(n: i64, d: i64) -> Rational {
    Rational::new(n, d).unwrap()
}

fn gpu() -> FeedGpu {
    FeedGpu {
        backend: "vulkan".into(),
        name: "llvmpipe".into(),
        vendor: 0x10005,
        device: 0,
        software: true,
        driver_id: "0123456789abcdef".into(),
    }
}

fn params(sample: FramesSample, frames: u32) -> FramesParams {
    let key = frames_key(
        "fp",
        256,
        FeedFormat::Rgb8,
        &sample,
        None,
        &gpu(),
        VendorClass::Software,
    );
    let mut p = FramesParams {
        source: FramesSource {
            fingerprint: "fp".into(),
            asset: "a1".into(),
        },
        sample,
        max_side: 256,
        format: FeedFormat::Rgb8,
        range: None,
        gpu: gpu(),
        decoder_class: VendorClass::Software,
        display: Size::new(1920, 1080),
        frames,
        chunks: 0,
        key: key.to_string(),
        only: None,
        project_id: None,
        branch: None,
    };
    p.chunks = p.layout().map_or(0, |l| l.chunks);
    p
}

fn code<T>(r: Result<T, fin_core::CoreError>) -> (String, serde_json::Value) {
    match r {
        Ok(_) => panic!("expected an error"),
        Err(e) => (e.code, e.details),
    }
}

/// `n` frames of `duration` ticks at `timescale`, from 0.
fn cfr(timescale: u32, duration: u32, n: usize) -> SampleTable {
    let frames = (0..n)
        .map(|i| FrameEntry {
            pts: i as i64 * duration as i64,
            ct: i as i64 * duration as i64,
            duration,
            keyframe: i == 0,
            decode_index: i as u32,
            offset: 0,
            size: 1,
        })
        .collect();
    SampleTable::new(timescale, frames).unwrap()
}

#[test]
fn target_size_rules() {
    let s = |w, h, m| feed_size(Size::new(w, h), m).unwrap();
    // The longest side lands on maxSide; the other keeps the display aspect, rounded to even.
    assert_eq!(s(1920, 1080, 256), Size::new(256, 144));
    assert_eq!(s(1080, 1920, 256), Size::new(144, 256));
    assert_eq!(s(3840, 2160, 1024), Size::new(1024, 576));
    // 4:3 at 255 (odd): the longest side is the even below it.
    assert_eq!(s(640, 480, 255), Size::new(254, 190));
    // Never upscaled: a small source keeps its size (rounded down to even).
    assert_eq!(s(320, 180, 1024), Size::new(320, 180));
    assert_eq!(s(321, 181, 1024), Size::new(320, 180));
    // Even sides: 1000 × 563 at 256 gives 256 × 144.128… → 144.
    assert_eq!(s(1000, 563, 256), Size::new(256, 144));
    // A very wide picture keeps 16 on its short side (never above the source's).
    assert_eq!(s(1920, 40, 256), Size::new(256, 16));
    // The display size (rotation and pixel aspect applied) is what is fitted.
    let d = fin_media::display_size(Size::new(1440, 1080), fin_media::Rotation::R90, r(4, 3));
    assert_eq!(d, Size::new(1080, 1920));
    assert_eq!(s(d.width, d.height, 256), Size::new(144, 256));
    // Every side even and at least 16.
    for (w, h) in [(17, 4000), (999, 777), (16, 16), (5000, 17)] {
        for m in [16, 100, 256, 1024] {
            let got = s(w, h, m);
            assert!(
                got.width % 2 == 0 && got.height % 2 == 0,
                "{w}x{h}@{m}: {got:?}"
            );
            assert!(got.width >= 16 && got.height >= 16, "{w}x{h}@{m}: {got:?}");
            assert!(got.width <= w && got.height <= h, "{w}x{h}@{m}: {got:?}");
            assert!(
                got.width.max(got.height) <= m as u32,
                "{w}x{h}@{m}: {got:?}"
            );
        }
    }
    // A source with a side under 16 cannot make a feed.
    let (c, d) = code(feed_size(Size::new(1920, 12), 256));
    assert_eq!(c, "MEDIA_LIMIT");
    assert_eq!(d["limit"], "frameFeedSize");
}

#[test]
fn index_bin_round_trip() {
    let entries = vec![
        FeedIndexEntry {
            original_index: 0,
            pts: r(0, 1),
            chunk: 0,
            offset: 0,
        },
        FeedIndexEntry {
            original_index: 17,
            pts: r(17, 30),
            chunk: 0,
            offset: 110_592,
        },
        FeedIndexEntry {
            original_index: u32::MAX,
            pts: r(-1001, 30_000),
            chunk: 3,
            offset: 16 << 20,
        },
    ];
    let bytes = index_bin::encode(&entries);
    assert_eq!(&bytes[..8], b"FINFRIX\0");
    assert_eq!(u32::from_le_bytes(bytes[8..12].try_into().unwrap()), 1);
    assert_eq!(
        bytes.len(),
        index_bin::HEADER + entries.len() * index_bin::RECORD
    );
    assert_eq!(index_bin::RECORD, 22);
    assert_eq!(index_bin::decode(&bytes).unwrap(), entries);
    // Empty is valid (the format allows it; a feed never has none).
    assert_eq!(index_bin::decode(&index_bin::encode(&[])).unwrap(), vec![]);
    // A record more or less, or a short tail, is corrupt.
    let mut long = bytes.clone();
    long.push(0);
    assert_eq!(code(index_bin::decode(&long)).0, "MEDIA_CORRUPT");
    assert_eq!(
        code(index_bin::decode(&bytes[..bytes.len() - 1])).0,
        "MEDIA_CORRUPT"
    );
    // A zero denominator is corrupt.
    let mut zero = index_bin::encode(&entries[..1]);
    let den = index_bin::HEADER + 4 + 8;
    zero[den..den + 4].copy_from_slice(&0u32.to_le_bytes());
    assert_eq!(code(index_bin::decode(&zero)).0, "MEDIA_CORRUPT");
}

#[test]
fn index_bin_refuses_bad_magic() {
    let mut bytes = index_bin::encode(&[]);
    bytes[0] = b'X';
    let (c, d) = code(index_bin::decode(&bytes));
    assert_eq!(c, "MEDIA_CORRUPT");
    assert_eq!(d["at"], "index.bin");
    // Another version.
    let mut v2 = index_bin::encode(&[]);
    v2[8..12].copy_from_slice(&2u32.to_le_bytes());
    assert_eq!(code(index_bin::decode(&v2)).0, "MEDIA_CORRUPT");
    // Too short for a header.
    assert_eq!(code(index_bin::decode(b"FINFRIX")).0, "MEDIA_CORRUPT");
}

#[test]
fn stride_and_rate_through_frame_at() {
    // 30 fps, 10 frames (1/3 s).
    let t = cfr(30_000, 1001, 10);
    let d = r(10_010, 30_000);
    // Stride: original frames 0, 3, 6, 9; ceil(10 / 3) = 4.
    let stride = FramesSample::Stride { every_frames: 3 };
    assert_eq!(sample_count(&stride, None, 10, d).unwrap(), 4);
    let got = sample_frames(&t, &stride, None, 4).unwrap();
    let idx: Vec<_> = got.iter().map(|s| s.index).collect();
    assert_eq!(idx, [0, 3, 6, 9]);
    assert_eq!(got[1].pts, t.pts_seconds(3));
    // A stride past the table's end is a plan mismatch (the host planned another table).
    let (c, det) = code(sample_frames(&t, &stride, None, 5));
    assert_eq!(c, "PLAN_MISMATCH");
    assert_eq!(det["reason"], "frames");

    // Rate: 15 fps over 1/3 s is 5 times (0, 1/15, …), each through frame_at.
    let rate = FramesSample::Rate { fps: r(15, 1) };
    let n = sample_count(&rate, None, 10, d).unwrap();
    assert_eq!(n, 6); // ceil(10010/30000 × 15) = ceil(5.005)
    let got = sample_frames(&t, &rate, None, n).unwrap();
    for (k, s) in got.iter().enumerate() {
        let at = r(k as i64, 15);
        assert_eq!(s.index, fin_media::frame_at(&t, at).index, "k {k}");
        assert_eq!(s.pts, t.pts_seconds(s.index));
    }
    assert_eq!(
        got.iter().map(|s| s.index).collect::<Vec<_>>(),
        [0, 2, 4, 6, 8, 9]
    );
    // Rate inside a range: from 1/10 s to 1/5 s at 30 fps is 3 times.
    let range = FramesRange {
        start: r(1, 10),
        end: r(1, 5),
    };
    let rate30 = FramesSample::Rate { fps: r(30, 1) };
    assert_eq!(sample_count(&rate30, Some(&range), 10, d).unwrap(), 3);
    let got = sample_frames(&t, &rate30, Some(&range), 3).unwrap();
    let want: Vec<usize> = (0..3)
        .map(|k| fin_media::frame_at(&t, r(3 + k, 30)).index)
        .collect();
    assert_eq!(got.iter().map(|s| s.index).collect::<Vec<_>>(), want);
    // A range end past the source ends at the source.
    let long = FramesRange {
        start: r(0, 1),
        end: r(100, 1),
    };
    assert_eq!(sample_count(&rate, Some(&long), 10, d).unwrap(), 6);

    // Times: one per time, in the order given, midpoint ties to the earlier frame.
    let mid = r(1001, 60_000); // halfway between frames 0 and 1
    let times = FramesSample::Times {
        times: vec![r(1, 10), mid, r(0, 1), r(5, 1)],
    };
    assert_eq!(sample_count(&times, None, 10, d).unwrap(), 4);
    let got = sample_frames(&t, &times, None, 4).unwrap();
    assert_eq!(
        got.iter().map(|s| s.index).collect::<Vec<_>>(),
        [3, 0, 0, 9]
    );
    // Past the end: the last frame, reported out of range.
    assert!(got[3].out_of_range && !got[0].out_of_range);
}

#[test]
fn limits_refused() {
    let ok = params(FramesSample::Stride { every_frames: 1 }, 100);
    ok.check().unwrap();
    let field = |p: FramesParams| {
        let (c, d) = code(p.check());
        assert_eq!(c, "JOB_PARAMS_INVALID");
        d["field"].as_str().unwrap().to_string()
    };
    // maxSide 16…1024.
    for m in [15, 1025, 0] {
        let mut p = ok.clone();
        p.max_side = m;
        assert_eq!(field(p), "maxSide");
    }
    // At most 4,096 times, none negative, at least one.
    let mut p = ok.clone();
    p.sample = FramesSample::Times {
        times: vec![r(0, 1); 4097],
    };
    assert_eq!(field(p), "sample.times.times");
    let mut p = ok.clone();
    p.sample = FramesSample::Times {
        times: vec![r(-1, 2)],
    };
    assert_eq!(field(p), "sample.times.times");
    let mut p = ok.clone();
    p.sample = FramesSample::Times { times: vec![] };
    assert_eq!(field(p), "sample.times.times");
    // A stride of at least 1; a rate above 0 and at most 60.
    let mut p = ok.clone();
    p.sample = FramesSample::Stride { every_frames: 0 };
    assert_eq!(field(p), "sample.stride.everyFrames");
    for fps in [r(0, 1), r(-1, 1), r(61, 1), r(60_001, 1000)] {
        let mut p = ok.clone();
        p.sample = FramesSample::Rate { fps };
        assert_eq!(field(p), "sample.rate.fps");
    }
    // A range only with a rate, and start < end, start ≥ 0.
    let mut p = ok.clone();
    p.range = Some(FramesRange {
        start: r(0, 1),
        end: r(1, 1),
    });
    assert_eq!(field(p), "range");
    let mut p = ok.clone();
    p.sample = FramesSample::Rate { fps: r(1, 1) };
    p.range = Some(FramesRange {
        start: r(2, 1),
        end: r(1, 1),
    });
    assert_eq!(field(p), "range");
    // A planned count of 0 selects nothing.
    let mut p = ok.clone();
    p.frames = 0;
    assert_eq!(field(p), "frames");
    // A bad key.
    let mut p = ok.clone();
    p.key = "nope".into();
    assert_eq!(field(p), "key");
    // A GPU identity without its driver.
    let mut p = ok.clone();
    p.gpu.driver_id.clear();
    assert_eq!(field(p), "gpu.driverId");

    // More than 200,000 frames, or more than 4 GiB, is MEDIA_LIMIT.
    let mut p = ok.clone();
    p.frames = MAX_FEED_FRAMES + 1;
    let (c, d) = code(p.check());
    assert_eq!(
        (c.as_str(), &d["limit"]),
        ("MEDIA_LIMIT", &json!("frameFeedFrames"))
    );
    let mut p = ok.clone();
    p.max_side = 1024;
    p.display = Size::new(1024, 1024);
    p.frames = MAX_FEED_FRAMES;
    let (c, d) = code(p.check());
    assert_eq!(
        (c.as_str(), &d["limit"]),
        ("MEDIA_LIMIT", &json!("frameFeedBytes"))
    );
    // The limit is the payload's bytes: exactly 4 GiB passes.
    let frame = 1024u64 * 1024 * 3;
    assert!(
        ChunkLayout::of(
            Size::new(1024, 1024),
            FeedFormat::Rgb8,
            (MAX_FEED_BYTES / frame) as u32
        )
        .is_ok()
    );
    assert!(
        ChunkLayout::of(
            Size::new(1024, 1024),
            FeedFormat::Rgb8,
            (MAX_FEED_BYTES / frame) as u32 + 1
        )
        .is_err()
    );
    // Sample counts the host plans are bounded the same way.
    let (c, _) = code(sample_count(
        &FramesSample::Rate { fps: r(60, 1) },
        None,
        10,
        r(4000, 1),
    ));
    assert_eq!(c, "MEDIA_LIMIT");
}

#[test]
fn chunks_hold_whole_frames() {
    // 256 × 144 rgb8 is 110,592 bytes: 151 frames in a 16 MiB chunk.
    let l = ChunkLayout::of(Size::new(256, 144), FeedFormat::Rgb8, 1000).unwrap();
    assert_eq!(l.frame_bytes, 110_592);
    assert_eq!(l.per_chunk, (CHUNK_BYTES / 110_592) as u32);
    assert_eq!(l.chunks, 1000u32.div_ceil(l.per_chunk) as u16);
    assert_eq!(l.place(0), (0, 0));
    assert_eq!(l.place(l.per_chunk), (1, 0));
    assert_eq!(l.place(l.per_chunk + 2), (1, 2 * 110_592));
    assert_eq!(
        l.chunk_frames(l.chunks - 1),
        1000 - (l.chunks as u32 - 1) * l.per_chunk
    );
    // gray8 is a third of the bytes.
    let g = ChunkLayout::of(Size::new(256, 144), FeedFormat::Gray8, 1).unwrap();
    assert_eq!((g.frame_bytes, g.chunks), (36_864, 1));
    assert_eq!(chunk_name(0), "frames-0.bin");
    assert_eq!(chunk_name(12), "frames-12.bin");
    // The items are the chunks.
    let p = params(FramesSample::Stride { every_frames: 1 }, 1000);
    assert_eq!(p.items().len(), l.chunks as usize);
    assert_eq!(p.items()[0], "0");
}

#[test]
fn key_includes_gpu_decoder_class_and_params() {
    assert!(RECIPES.contains(&FRAMES));
    assert_eq!((FRAMES.name, FRAMES.version), ("frames", 1));
    let stride = FramesSample::Stride { every_frames: 2 };
    let base = || {
        (
            256u16,
            FeedFormat::Rgb8,
            stride.clone(),
            None::<FramesRange>,
            gpu(),
            VendorClass::Software,
        )
    };
    let key = |(m, f, s, rg, g, c): (
        u16,
        FeedFormat,
        FramesSample,
        Option<FramesRange>,
        FeedGpu,
        VendorClass,
    )| { frames_key("fp", m, f, &s, rg.as_ref(), &g, c) };
    let k0 = key(base());
    let input = frames_key_input(
        "fp",
        256,
        FeedFormat::Rgb8,
        &stride,
        None,
        &gpu(),
        VendorClass::Software,
    );
    assert_eq!(CacheKey::compute(&input), k0);
    assert_eq!(input.recipe, "frames");
    assert_eq!(input.recipe_version, 1);
    assert_eq!(input.decoder_class, VendorClass::Software);
    assert_eq!(input.params["feedVersion"], 1);
    assert_eq!(input.params["maxSide"], 256);
    assert_eq!(input.params["format"], "rgb8");
    assert_eq!(
        input.params["sample"],
        json!({ "stride": { "everyFrames": 2 } })
    );
    assert_eq!(input.params["gpu"]["driverId"], "0123456789abcdef");
    assert!(input.params.get("range").is_none());

    let mut others = Vec::new();
    // Every part of the GPU identity.
    let edits: [fn(&mut FeedGpu); 5] = [
        |g: &mut FeedGpu| g.driver_id = "fedcba9876543210".into(),
        |g: &mut FeedGpu| g.vendor = 0x1002,
        |g: &mut FeedGpu| g.device = 1,
        |g: &mut FeedGpu| g.software = false,
        |g: &mut FeedGpu| g.backend = "dx12".into(),
    ];
    for edit in edits {
        let mut b = base();
        edit(&mut b.4);
        others.push(key(b));
    }
    // The decoder class.
    let mut b = base();
    b.5 = VendorClass::Gpu;
    others.push(key(b));
    // The params.
    let mut b = base();
    b.0 = 512;
    others.push(key(b));
    let mut b = base();
    b.1 = FeedFormat::Gray8;
    others.push(key(b));
    let mut b = base();
    b.2 = FramesSample::Stride { every_frames: 3 };
    others.push(key(b));
    let mut b = base();
    b.2 = FramesSample::Rate { fps: r(1, 1) };
    others.push(key(b.clone()));
    b.3 = Some(FramesRange {
        start: r(0, 1),
        end: r(10, 1),
    });
    others.push(key(b));
    let mut all = others.clone();
    all.push(k0.clone());
    all.sort();
    all.dedup();
    assert_eq!(all.len(), others.len() + 1, "every change is another key");
    // The fingerprint.
    assert_ne!(
        frames_key(
            "fp2",
            256,
            FeedFormat::Rgb8,
            &stride,
            None,
            &gpu(),
            VendorClass::Software
        ),
        k0
    );
    // The params' own key check: the key of its fields.
    let p = params(FramesSample::Stride { every_frames: 1 }, 10);
    assert_eq!(
        p.key_input(p.decoder_class, &p.gpu),
        frames_key_input(
            "fp",
            256,
            FeedFormat::Rgb8,
            &FramesSample::Stride { every_frames: 1 },
            None,
            &gpu(),
            VendorClass::Software,
        )
    );
}

#[test]
fn feed_gpu_comes_from_the_adapter_identity() {
    let a = GpuAdapter {
        backend: "vulkan".into(),
        device_type: "Cpu".into(),
        name: "llvmpipe".into(),
        vendor: 0x10005,
        device: 0,
        driver_major: Some(25),
        software: true,
        adapters_seen: 1,
        pick: AdapterPick::Software,
        pinned: false,
        pin_source: AdapterPinSource::None,
        driver_id: Some("0123456789abcdef".into()),
    };
    assert_eq!(FeedGpu::of(&a), Some(gpu()));
    // An answer from before the driver identity cannot key a feed: re-probe first.
    let old = GpuAdapter {
        driver_id: None,
        ..a.clone()
    };
    assert_eq!(FeedGpu::of(&old), None);
    let empty = GpuAdapter {
        driver_id: Some(String::new()),
        ..a
    };
    assert_eq!(FeedGpu::of(&empty), None);
}

#[test]
fn plan_counts_and_keys_like_the_params() {
    let req = FramesPlanRequest {
        fingerprint: "fp".into(),
        sample: FramesSample::Stride { every_frames: 1 },
        max_side: None,
        format: None,
        range: None,
        gpu: gpu(),
        source_codec: VideoCodec::Av1,
        decoders: vec!["dav1d".into()],
        display: Size::new(1920, 1080),
        source_frames: 1000,
        duration: r(1000, 30),
    };
    let plan = plan_frames(req.clone()).unwrap();
    assert_eq!((plan.width, plan.height), (256, 144));
    assert_eq!(plan.max_side, 256);
    assert_eq!(plan.format, FeedFormat::Rgb8);
    assert_eq!(plan.frames, 1000);
    assert_eq!(plan.decoder, "dav1d");
    assert_eq!(plan.decoder_class, VendorClass::Software);
    let mut p = params(FramesSample::Stride { every_frames: 1 }, 1000);
    assert_eq!(plan.key, p.key);
    p.frames = plan.frames;
    p.chunks = plan.chunks;
    assert_eq!(plan.items, p.items());
    assert_eq!(plan.chunks as usize, plan.items.len());
    // No decoder for the codec.
    let none = FramesPlanRequest {
        decoders: vec![],
        ..req.clone()
    };
    assert_eq!(code(plan_frames(none)).0, "CODEC_UNAVAILABLE");
    // A GPU identity without a driver cannot plan.
    let mut g = req;
    g.gpu.driver_id.clear();
    assert_eq!(code(plan_frames(g)).0, "JOB_PARAMS_INVALID");
}

#[test]
fn params_round_trip_in_camel_case() {
    let mut p = params(FramesSample::Rate { fps: r(5, 2) }, 7);
    p.range = Some(FramesRange {
        start: r(1, 2),
        end: r(3, 1),
    });
    let v = serde_json::to_value(&p).unwrap();
    assert_eq!(v["maxSide"], 256);
    assert_eq!(v["sample"], json!({ "rate": { "fps": "5/2" } }));
    assert_eq!(v["range"], json!({ "start": "1/2", "end": "3" }));
    assert_eq!(v["gpu"]["driverId"], "0123456789abcdef");
    assert_eq!(v["source"]["fingerprint"], "fp");
    let back: FramesParams = serde_json::from_value(v.clone()).unwrap();
    assert_eq!(back, p);
    let mut bad = v;
    bad["extra"] = json!(1);
    assert!(serde_json::from_value::<FramesParams>(bad).is_err());
}

#[test]
fn feed_gpu_digests_an_adapter_without_driver_strings() {
    // wgpu's Metal backend reports no PCI ids and empty driver strings, so the compositor's
    // `driver_id("", "")` is one constant on every Mac (review B1): the feed's identity then
    // digests the backend, the adapter's name and the OS build instead.
    let mac = GpuAdapter {
        backend: "metal".into(),
        device_type: "IntegratedGpu".into(),
        name: "Apple M2".into(),
        vendor: 0,
        device: 0,
        driver_major: None,
        software: false,
        adapters_seen: 1,
        pick: AdapterPick::OnlyOne,
        pinned: false,
        pin_source: AdapterPinSource::None,
        driver_id: Some(EMPTY_DRIVER_ID.into()),
    };
    let a = FeedGpu::of_with(&mac, Some("24A335")).unwrap();
    assert_eq!(a.name, "Apple M2");
    assert_ne!(a.driver_id, EMPTY_DRIVER_ID);
    assert_eq!(a.driver_id.len(), 16);
    assert!(
        a.driver_id
            .bytes()
            .all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
    );
    // The same adapter on the same OS build: the same identity.
    assert_eq!(FeedGpu::of_with(&mac, Some("24A335")), Some(a.clone()));
    // Another OS build (a macOS update ships the Metal driver) or another chip: another feed.
    let updated = FeedGpu::of_with(&mac, Some("24B83")).unwrap();
    assert_ne!(updated.driver_id, a.driver_id);
    let other = GpuAdapter {
        name: "Apple M3 Max".into(),
        ..mac.clone()
    };
    assert_ne!(
        FeedGpu::of_with(&other, Some("24A335")).unwrap().driver_id,
        a.driver_id
    );
    // No OS build known: still the name's digest, not the constant.
    let unknown = FeedGpu::of_with(&mac, None).unwrap();
    assert_ne!(unknown.driver_id, EMPTY_DRIVER_ID);
    assert_ne!(unknown.driver_id, a.driver_id);
    // An adapter with real driver strings keeps its driver identity, whatever the OS build.
    let lvp = GpuAdapter {
        backend: "vulkan".into(),
        name: "llvmpipe".into(),
        vendor: 0x10005,
        software: true,
        pick: AdapterPick::Software,
        driver_id: Some("0123456789abcdef".into()),
        ..mac
    };
    assert_eq!(FeedGpu::of_with(&lvp, Some("24A335")), Some(gpu()));
    assert_eq!(FeedGpu::of_with(&lvp, None), Some(gpu()));
}

#[test]
fn product_build_version_reads_the_system_version_plist() {
    let plist = r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
	<key>BuildID</key>
	<string>6A3C1B4E-1F2D-11EF-9D3B-2D7E8E9A4F10</string>
	<key>ProductBuildVersion</key>
	<string>24A335</string>
	<key>ProductName</key>
	<string>macOS</string>
	<key>ProductVersion</key>
	<string>15.0</string>
</dict>
</plist>
"#;
    assert_eq!(product_build_version(plist).as_deref(), Some("24A335"));
    assert_eq!(product_build_version("<plist><dict></dict></plist>"), None);
    // An empty or absurd value is no build.
    let empty = plist.replace("24A335", "");
    assert_eq!(product_build_version(&empty), None);
    let long = plist.replace("24A335", &"9".repeat(100));
    assert_eq!(product_build_version(&long), None);
}

#[test]
fn a_rate_ends_at_the_video_track() {
    // 30 fps, 10 frames: the video ends at 10010/30000 s, but the audio runs to 2 s, so
    // `MediaInfo.duration` (the longest track) is 2 s (review S1).
    let t = cfr(30_000, 1001, 10);
    let duration = r(2, 1);
    let rate = FramesSample::Rate { fps: r(15, 1) };
    // The host plans from the probe: at most 30 frames.
    let planned = sample_count(&rate, None, 10, duration).unwrap();
    assert_eq!(planned, 30);
    // The worker's table ends the rate at the video's end: the 6 times before it.
    let got = sample_frames(&t, &rate, None, planned).unwrap();
    assert_eq!(
        got.iter().map(|s| s.index).collect::<Vec<_>>(),
        [0, 2, 4, 6, 8, 9]
    );
    assert!(got.iter().all(|s| !s.out_of_range));
    // The 24 planned times past the video's end are reported, not sampled.
    assert_eq!(out_of_range(planned, &got), 24);
    // A range past the video's end selects nothing: the request is refused (spec §17 keeps
    // SOURCE_OUT_OF_RANGE a warning, never a refusal).
    let late = FramesRange {
        start: r(1, 1),
        end: r(2, 1),
    };
    let n = sample_count(&rate, Some(&late), 10, duration).unwrap();
    assert_eq!(n, 15);
    let (c, det) = code(sample_frames(&t, &rate, Some(&late), n));
    assert_eq!(c, "JOB_PARAMS_INVALID");
    assert_eq!(det["field"], "sample");
    assert_eq!(det["reason"], "pastVideoEnd");
    assert_eq!(det["videoEnd"], "1001/3000");
    // A plan short of the table's own count is a mismatch (another table was planned).
    let (c, det) = code(sample_frames(&t, &rate, None, 5));
    assert_eq!(c, "PLAN_MISMATCH");
    assert_eq!(det["reason"], "frames");
    // Times past the video's end show its last frame and are counted too.
    let times = FramesSample::Times {
        times: vec![r(0, 1), r(1, 1), r(3, 2)],
    };
    let got = sample_frames(&t, &times, None, 3).unwrap();
    assert_eq!(got.iter().map(|s| s.index).collect::<Vec<_>>(), [0, 9, 9]);
    assert_eq!(out_of_range(3, &got), 2);
    // A stride never leaves the video.
    let stride = FramesSample::Stride { every_frames: 4 };
    let got = sample_frames(&t, &stride, None, 3).unwrap();
    assert_eq!(out_of_range(3, &got), 0);
}

#[test]
fn feed_limits_are_named() {
    assert_eq!(
        FEED_LIMITS,
        ["frameFeedBytes", "frameFeedFrames", "frameFeedSize"]
    );
    let (c, det) = code(feed_size(Size::new(15, 1080), 256));
    assert_eq!(c, "MEDIA_LIMIT");
    assert!(FEED_LIMITS.contains(&det["limit"].as_str().unwrap()));
    assert_eq!(det["limit"], "frameFeedSize");
}

#[test]
fn result_and_feed_json_report_out_of_range_times() {
    let decoder = DecoderUsed {
        backend: "dav1d".into(),
        class: VendorClass::Software,
    };
    let result = FramesResult {
        key: "k".into(),
        width: 256,
        height: 144,
        frames: 6,
        chunks: 1,
        out_of_range: 24,
        decoder: decoder.clone(),
        gpu: gpu(),
        tone_mapped: false,
    };
    let v = serde_json::to_value(&result).unwrap();
    assert_eq!(v["outOfRange"], 24);
    assert_eq!(v["gpu"]["name"], "llvmpipe");
    let meta = FeedMeta {
        version: 1,
        width: 256,
        height: 144,
        format: FeedFormat::Rgb8,
        colour: FeedColour::FEED,
        frames: 6,
        chunk_frames: 151,
        out_of_range: 24,
        rotation_applied: fin_media::Rotation::R0,
        tone_mapped: None,
        decoder,
        gpu: gpu(),
    };
    let v = serde_json::to_value(&meta).unwrap();
    assert_eq!(v["outOfRange"], 24);
    assert_eq!(serde_json::from_value::<FeedMeta>(v).unwrap(), meta);
}

#[test]
fn chunks_are_planned_and_checked() {
    // 256 × 144 rgb8: 151 frames a chunk, so 400 frames are 3 chunks, the host's items.
    let mut p = params(FramesSample::Stride { every_frames: 1 }, 400);
    assert_eq!(p.chunks, 3);
    assert_eq!(p.items(), ["0", "1", "2"]);
    p.check().unwrap();
    // Params whose chunks are not the layout's are refused (the items would not be the feed's).
    p.chunks = 2;
    let (c, det) = code(p.check());
    assert_eq!(c, "JOB_PARAMS_INVALID");
    assert_eq!(det["field"], "chunks");
    assert_eq!(p.items(), ["0", "1"], "the items follow the planned chunks");
}

#[test]
fn check_entry_matches_index_meta_and_chunks() {
    // 12 gray8 frames of 32 × 18, 5 a chunk (as if): chunks of 5, 5 and 2 frames (review O3).
    let fb = 32 * 18;
    let meta = FeedMeta {
        version: 1,
        width: 32,
        height: 18,
        format: FeedFormat::Gray8,
        colour: FeedColour::FEED,
        frames: 12,
        chunk_frames: 5,
        out_of_range: 0,
        rotation_applied: fin_media::Rotation::R0,
        tone_mapped: None,
        decoder: DecoderUsed {
            backend: "dav1d".into(),
            class: VendorClass::Software,
        },
        gpu: gpu(),
    };
    let entries: Vec<FeedIndexEntry> = (0..12u32)
        .map(|i| FeedIndexEntry {
            original_index: i,
            pts: r(i as i64, 30),
            chunk: (i / 5) as u16,
            offset: (i % 5) * fb,
        })
        .collect();
    let sizes = [5 * fb as u64, 5 * fb as u64, 2 * fb as u64];
    check_entry(&entries, &meta, &sizes).unwrap();
    let corrupt = |e: &[FeedIndexEntry], m: &FeedMeta, s: &[u64]| {
        let err = check_entry(e, m, s).unwrap_err();
        assert_eq!(err.code, "MEDIA_CORRUPT");
        err.details["at"].as_str().unwrap().to_string()
    };
    // A record at another offset, or in another chunk.
    let mut moved = entries.clone();
    moved[6].offset = 0;
    assert_eq!(corrupt(&moved, &meta, &sizes), "index.bin");
    let mut other = entries.clone();
    other[4].chunk = 1;
    assert_eq!(corrupt(&other, &meta, &sizes), "index.bin");
    // A record short or over.
    assert_eq!(corrupt(&entries[..11], &meta, &sizes), "index.bin");
    // A chunk of the wrong length, a chunk missing or one too many.
    assert_eq!(
        corrupt(&entries, &meta, &[5 * fb as u64, 5 * fb as u64, 1]),
        "frames-2.bin"
    );
    assert_eq!(corrupt(&entries, &meta, &sizes[..2]), "feed.json");
    assert_eq!(
        corrupt(&entries, &meta, &[sizes[0], sizes[1], sizes[2], 0]),
        "feed.json"
    );
    // Facts that cannot be a feed.
    let zero = FeedMeta {
        chunk_frames: 0,
        ..meta.clone()
    };
    assert_eq!(corrupt(&entries, &zero, &sizes), "feed.json");
}
