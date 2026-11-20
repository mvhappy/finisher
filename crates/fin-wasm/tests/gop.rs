//! 6F Task 6: the GOP planner (Decision 9): whole GOPs ahead of the playhead (2 GOPs on `540`,
//! 1 s on `1080`), adjacent spans coalesced up to 4 MiB. Files are muxed here by `fin-container`
//! with synthetic samples of known sizes (the planner reads offsets, sizes and keyframes only).
#![cfg(all(feature = "main", not(target_arch = "wasm32")))]

use std::io::Cursor;

use fin_container::{CodecConfig, Mp4Options, Mp4Writer, VideoTrackConfig};
use fin_core::Rational;
use fin_media::jobs::ProxyTier;
use fin_media::{ColourTags, Rotation, Size};
use fin_wasm::core::demux::{ProxyIndex, SparseFile, Step, open_proxy};
use fin_wasm::core::gop::{Ahead, COALESCE_MAX, Span, gops, plan};

const KIB: usize = 1 << 10;
const MIB: u64 = 1 << 20;

/// 30 fps video-only AV1-labelled file: sample `i` of `size(i)` bytes, a keyframe every
/// `keyint`.
fn file(frames: u32, keyint: u32, size: impl Fn(u32) -> usize) -> ProxyIndex {
    let mut w = Mp4Writer::new(
        Cursor::new(Vec::new()),
        Mp4Options {
            moov_reserve: (64 << 10) + 24 * frames as u64,
            ..Mp4Options::default()
        },
    )
    .unwrap();
    let t = w
        .add_video(VideoTrackConfig {
            config: CodecConfig::Av1 {
                av1c: vec![0x81, 0x08, 0x0c, 0x00],
            },
            coded: Size::new(64, 36),
            timescale: 30_000,
            rotation: Rotation::R0,
            pixel_aspect: Rational::from_int(1),
            colour: ColourTags::BT709,
            hdr: None,
        })
        .unwrap();
    for i in 0..frames {
        let at = i as i64 * 1000;
        w.write(t, &vec![1u8; size(i)], at, at, 1000, i % keyint == 0)
            .unwrap();
    }
    let bytes = w.finish().unwrap().into_inner();
    let mut f = SparseFile::new(bytes.len() as u64);
    f.insert(0, &bytes).unwrap();
    match open_proxy(&mut f).unwrap() {
        Step::Ready(i) => i,
        Step::Need(n) => panic!("{n:?}"),
    }
}

/// Every span is a run of whole GOPs: it starts at a keyframe and ends before the next one.
fn assert_whole(idx: &ProxyIndex, spans: &[Span]) {
    let s = idx.video_samples();
    for sp in spans {
        assert!(
            s[sp.first_sample as usize].key,
            "{sp:?} starts on a keyframe"
        );
        let next = sp.last_sample as usize + 1;
        assert!(next == s.len() || s[next].key, "{sp:?} ends at a GOP's end");
        assert_eq!(sp.from, s[sp.first_sample as usize].offset);
        let last = s[sp.last_sample as usize];
        assert_eq!(sp.to, last.offset + last.size as u64);
    }
    for w in spans.windows(2) {
        assert_eq!(
            w[0].last_sample + 1,
            w[1].first_sample,
            "contiguous samples"
        );
    }
}

#[test]
fn gop_plan_whole_gops_coalesced_4mib() {
    // GOPs of 15 frames × 100 KiB = 1.46 MiB each: two coalesce (2.93 MiB), a third would pass
    // 4 MiB.
    let idx = file(150, 15, |_| 100 * KIB);
    let all = gops(&idx);
    assert_eq!(all.len(), 10);
    assert!(all.iter().all(|g| g.last_sample - g.first_sample == 14));
    // 1 s ahead from frame 20 (inside GOP 1): GOPs 1..=3 reach past 20 + 30 frames.
    let spans = plan(&idx, 20, Ahead::Micros(1_000_000));
    assert_whole(&idx, &spans);
    assert_eq!(spans.first().unwrap().first_sample, 15);
    assert_eq!(spans.last().unwrap().last_sample, 59);
    assert_eq!(spans.len(), 2, "{spans:?}");
    for s in &spans {
        assert!(s.to - s.from <= COALESCE_MAX, "{s:?}");
    }
    assert_eq!(
        spans[0].last_sample, 44,
        "two GOPs coalesced, the third alone"
    );
    assert_eq!(COALESCE_MAX, 4 * MIB);
    // A GOP above 4 MiB stays whole, on its own.
    let big = file(40, 10, |_| 500 * KIB);
    let spans = plan(&big, 0, Ahead::Gops(2));
    assert_whole(&big, &spans);
    assert_eq!(spans.len(), 3);
    assert!(spans.iter().all(|s| s.to - s.from > COALESCE_MAX));
    // Many small GOPs: coalesced up to the cap and never past it.
    let small = file(300, 5, |i| 20 * KIB + i as usize);
    let spans = plan(&small, 0, Ahead::Micros(20_000_000));
    assert_whole(&small, &spans);
    assert_eq!(spans.len(), 2, "{spans:?}");
    assert!(spans.iter().all(|s| s.to - s.from <= COALESCE_MAX));
    assert_eq!(spans.last().unwrap().last_sample, 299, "clamped at the end");
}

#[test]
fn gop_plan_540_two_gops_ahead() {
    // A 540 proxy at 30 fps: a keyframe every ⌊30/4⌋ = 7 frames (fin-media's `gop`).
    let (every, _) = fin_media::jobs::gop(ProxyTier::Scrub, Rational::from_int(30), false, true);
    assert_eq!(every, 7);
    let idx = file(70, every, |_| 2 * KIB);
    assert_eq!(Ahead::for_tier(ProxyTier::Scrub), Ahead::Gops(2));
    assert_eq!(
        Ahead::for_tier(ProxyTier::Preview),
        Ahead::Micros(1_000_000)
    );
    // From frame 10 (GOP 1, frames 7..=13): that GOP and the two after it.
    let spans = plan(&idx, 10, Ahead::for_tier(ProxyTier::Scrub));
    assert_whole(&idx, &spans);
    assert_eq!(spans.len(), 1, "small GOPs coalesce: {spans:?}");
    assert_eq!((spans[0].first_sample, spans[0].last_sample), (7, 27));
    // On a keyframe: the same rule (its GOP and two more).
    let spans = plan(&idx, 14, Ahead::Gops(2));
    assert_eq!((spans[0].first_sample, spans[0].last_sample), (14, 34));
    // Near the end: what is left; past it nothing.
    let spans = plan(&idx, 66, Ahead::Gops(2));
    assert_eq!((spans[0].first_sample, spans[0].last_sample), (63, 69));
    assert!(plan(&idx, 70, Ahead::Gops(2)).is_empty());
    // Every proxy sample's keyframe is the GOP's first.
    assert_eq!(idx.keyframe_at_or_before(13), 7);
    assert_eq!(idx.keyframe_at_or_before(14), 14);
}
