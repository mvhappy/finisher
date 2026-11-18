//! Writes a frame-id pattern clip in MP4:
//! `cargo run -p fin-codecs --features testing --example make_fixture -- <out.mp4>
//! [--codec av1|h264|hevc] [--main10] [--b-frames] [--frames N] [--size WxH] [--rate N[/D]]
//! [--vfr] [--rotate 0|90|180|270] [--keyint N] [--crf N] [--preset N] [--seed N]
//! [--edits FRAMES:FROM|-,…] [--flash I,J,…] [--grey BASE,STEP]`.
//!
//! `--codec` is AV1 (SVT-AV1, the default) or H.264/HEVC from the OS encoder through
//! `EncodePurpose::TestFixture` (VideoToolbox on macOS; H.264 from Media Foundation on Windows,
//! a hardware MFT first; elsewhere `CODEC_UNAVAILABLE` until 6B-2). `--main10` makes HEVC
//! Main 10; `--b-frames` lets H.264 and HEVC reorder frames.
//!
//! `--edits` writes that edit list in place of the computed one, in frame lengths: `5:-,10:5`
//! is 5 frames of nothing, then 10 frames of the media from its frame 5.
//!
//! `--flash` makes those frames sync flashes (`fin_media::testing::sync`: a whole frame of
//! limited-range white, no frame-id code) in place of their patterns (8-bit clips only).
//! `--grey` makes every frame flat grey instead, frame `i` of luma `BASE + STEP·i` (clamped to
//! 16–235, neutral chroma, no frame-id code): a clip whose frames are told apart by their mean
//! luma, for checking a blend of two of them (8-bit clips only).

use fin_codecs::RawFrame;
use fin_codecs::fixture::{ClipSpec, pattern_clip_with, pattern_frame, timing};
use fin_core::Rational;
use fin_media::jobs::Profile;
use fin_media::testing::sync::sync_picture;
use fin_media::{Rotation, Size, VideoCodec};

fn main() {
    let mut args = std::env::args().skip(1);
    let mut out = None;
    let mut spec = ClipSpec::default();
    let mut edits = None;
    let mut flash: Vec<u32> = Vec::new();
    let mut grey: Option<(u32, u32)> = None;
    let num = |v: Option<String>, what: &str| -> u64 {
        v.and_then(|v| v.parse().ok())
            .unwrap_or_else(|| panic!("{what} takes a number"))
    };
    while let Some(a) = args.next() {
        match a.as_str() {
            "--codec" => {
                spec.codec = match args.next().as_deref() {
                    Some("av1") => VideoCodec::Av1,
                    Some("h264") => VideoCodec::H264,
                    Some("hevc") => VideoCodec::Hevc,
                    other => panic!("--codec takes av1, h264 or hevc, not {other:?}"),
                }
            }
            "--main10" => spec.profile = Some(Profile::Main10),
            "--b-frames" => spec.b_frames = true,
            "--frames" => spec.frames = num(args.next(), "--frames") as u32,
            "--size" => {
                let v = args.next().expect("--size WxH");
                let (w, h) = v.split_once('x').expect("--size WxH");
                spec.size = Size::new(w.parse().expect("width"), h.parse().expect("height"));
            }
            "--rate" => {
                spec.rate = args
                    .next()
                    .expect("--rate N[/D]")
                    .parse::<Rational>()
                    .expect("a rate like 30 or 30000/1001")
            }
            "--vfr" => spec.vfr = true,
            "--rotate" => {
                spec.rotation = Rotation::try_from(num(args.next(), "--rotate") as u16)
                    .expect("0, 90, 180 or 270")
            }
            "--keyint" => spec.keyint = num(args.next(), "--keyint") as u32,
            "--crf" => spec.crf = num(args.next(), "--crf") as u8,
            "--preset" => spec.preset = num(args.next(), "--preset") as u8,
            "--seed" => spec.seed = num(args.next(), "--seed"),
            "--edits" => edits = Some(args.next().expect("--edits FRAMES:FROM|-,…")),
            "--flash" => {
                flash = (args.next().expect("--flash I,J,…").split(','))
                    .map(|v| v.parse().expect("--flash takes frame indices"))
                    .collect()
            }
            "--grey" => {
                let v = args.next().expect("--grey BASE,STEP");
                let (b, st) = v.split_once(',').expect("--grey BASE,STEP");
                grey = Some((b.parse().expect("BASE"), st.parse().expect("STEP")));
            }
            path if out.is_none() && !path.starts_with("--") => out = Some(path.to_string()),
            other => panic!("unknown argument {other}"),
        }
    }
    let out = out.expect("usage: make_fixture <out.mp4> [options]");
    if let Some(list) = edits {
        // The track's ticks of one frame.
        let tick = u64::from(timing(spec.rate).1);
        let frames = |v: &str| v.parse::<u64>().expect("--edits takes frame counts") * tick;
        spec.edits = Some(
            list.split(',')
                .map(|e| {
                    let (len, from) = e.split_once(':').expect("--edits FRAMES:FROM|-");
                    (frames(len), (from != "-").then(|| frames(from)))
                })
                .collect(),
        );
    }
    assert!(
        (flash.is_empty() && grey.is_none()) || spec.profile != Some(Profile::Main10),
        "--flash and --grey make 8-bit clips only"
    );
    let bytes = pattern_clip_with(&spec, |i| {
        if let Some((base, step)) = grey {
            let (w, h) = (spec.size.width as usize, spec.size.height as usize);
            let c = w.div_ceil(2) * h.div_ceil(2);
            let y = (base + step * i).clamp(16, 235) as u8;
            return RawFrame::i420(spec.size, vec![y; w * h], vec![128; c], vec![128; c]);
        }
        if !flash.contains(&i) {
            return pattern_frame(&spec, i);
        }
        let p = sync_picture(spec.size.width, spec.size.height, true);
        RawFrame::i420(spec.size, p.y, p.u, p.v)
    })
    .unwrap_or_else(|e| panic!("{e}"));
    std::fs::write(&out, bytes).unwrap_or_else(|e| panic!("{out}: {e}"));
    println!("{out}");
}
