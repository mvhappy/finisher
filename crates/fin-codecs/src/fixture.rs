//! Pattern clips in MP4 (spec §13.3): frame-id patterns encoded and muxed by `fin-container`,
//! for tests, `make_fixture` and the e2e scenario. AV1 by SVT-AV1 on every OS; H.264 and HEVC
//! (Main, Main 10) by the OS encoder where there is one (VideoToolbox on macOS, plan 6B-1
//! Task 5; H.264 by Media Foundation on Windows, Task 7), always through `open_encoder` with `EncodePurpose::TestFixture`, the one purpose
//! the policy lets encode HEVC. Feature `testing`.

use std::io::Cursor;

use fin_container::{CodecConfig, Mp4Options, Mp4Writer, VideoTrackConfig};
use fin_core::{CoreError, Rational};
use fin_media::backend::EncodePurpose;
use fin_media::jobs::Profile;
use fin_media::testing::pattern;
use fin_media::{ColourTags, HdrInfo, Rotation, Size, VideoCodec};

pub use crate::av1::SvtKnobs;
use crate::av1::{Av1EncoderConfig, Av1Rc, open_av1_fixture_encoder};
use crate::config::{EncoderConfig, Gop, RateControl};
use crate::frame::{EncodedPacket, RawFrame};
use crate::hung::{EncoderSession, Fed, Output};
use crate::registry::{ProbeResult, open_encoder};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ClipSpec {
    /// AV1 (SVT-AV1, every OS), H.264 or HEVC (the OS encoder; `CODEC_UNAVAILABLE` where the
    /// OS has none).
    pub codec: VideoCodec,
    /// `Main10` makes a 10-bit HEVC clip from P010 pictures; `None` is the codec's 8-bit one.
    pub profile: Option<Profile>,
    /// B-frames (decode order differs from presentation order; H.264 and HEVC only).
    pub b_frames: bool,
    pub frames: u32,
    pub size: Size,
    /// Frames per second (the nominal rate of a VFR clip).
    pub rate: Rational,
    /// Durations cycle through 1, 1, 2, 1, 3 frame lengths.
    pub vfr: bool,
    pub rotation: Rotation,
    pub keyint: u32,
    pub crf: u8,
    pub preset: u8,
    pub seed: u64,
    /// The colour tags the stream and its `colr` box carry (the pixels are the pattern's either
    /// way: a PQ- or HLG-tagged clip is an HDR source to every reader).
    pub colour: ColourTags,
    /// `mdcv`/`clli` boxes.
    pub hdr: Option<HdrInfo>,
    /// An edit list (`(movie ticks, media time or None)`, in the track's ticks) in place of the
    /// computed one.
    pub edits: Option<Vec<(u64, Option<u64>)>>,
}

impl Default for ClipSpec {
    fn default() -> Self {
        ClipSpec {
            codec: VideoCodec::Av1,
            profile: None,
            b_frames: false,
            frames: 30,
            size: Size::new(320, 180),
            rate: Rational::from_int(30),
            vfr: false,
            rotation: Rotation::R0,
            keyint: 30,
            crf: 30,
            preset: 10,
            seed: 1,
            colour: ColourTags::BT709,
            hdr: None,
            edits: None,
        }
    }
}

/// The frame duration multipliers of a VFR clip.
const VFR: [i64; 5] = [1, 1, 2, 1, 3];

/// Ticks per frame and the timescale for `rate`: `rate.den × 1000` ticks a frame at
/// `rate.num × 1000` ticks a second.
pub fn timing(rate: Rational) -> (u32, u32) {
    ((rate.num() * 1000) as u32, (rate.den() * 1000) as u32)
}

/// The encoder config for a pattern clip of `codec` (test fixtures only).
pub fn fixture_config(spec: &ClipSpec, codec: VideoCodec) -> EncoderConfig {
    EncoderConfig {
        codec,
        profile: spec.profile,
        size: spec.size,
        rate: spec.rate,
        gop: Gop {
            key_every_frames: spec.keyint,
            closed: true,
            intra_only: false,
            b_frames: spec.b_frames,
        },
        rc: RateControl::Crf(spec.crf),
        purpose: EncodePurpose::TestFixture,
        adapter: None,
        preset: Some(spec.preset),
        threads: 1,
        colour: spec.colour,
    }
}

/// Sends every frame `frame(i)` gives through `enc` and returns the packets in output order,
/// starting again from frame 0 whenever the session restarts on another encoder
/// (`ENCODER_HUNG`'s fallback).
pub fn encode_all(
    enc: &mut EncoderSession,
    frames: u32,
    mut frame: impl FnMut(u32) -> RawFrame,
) -> Result<Vec<EncodedPacket>, CoreError> {
    'again: loop {
        let mut packets = Vec::new();
        for i in 0..frames {
            if enc.send(frame(i), i as i64, false)? == Fed::Restart {
                continue 'again;
            }
            loop {
                match enc.receive()? {
                    Output::Packet(p) => packets.push(p),
                    Output::Pending | Output::End => break,
                    Output::Restart => continue 'again,
                }
            }
        }
        if enc.finish()? == Fed::Restart {
            continue 'again;
        }
        loop {
            match enc.receive()? {
                Output::Packet(p) => packets.push(p),
                Output::End => return Ok(packets),
                Output::Pending => {}
                Output::Restart => continue 'again,
            }
        }
    }
}

/// The backends a fixture of `codec` is encoded with: SVT-AV1 alone for AV1 (its output
/// depends only on its input with one thread), this OS's encoders for the rest.
fn fixture_backends(codec: VideoCodec) -> ProbeResult {
    match codec {
        VideoCodec::Av1 => ProbeResult::software_only(),
        // Media Foundation's encoders (Task 7) until Task 8 makes them the platform's.
        #[cfg(windows)]
        _ => crate::mf::platform(None),
        #[cfg(not(windows))]
        _ => ProbeResult::platform(),
    }
}

/// Pattern frame `i` of `spec`: I420, or P010 (the 8-bit pattern in the top bits) for a
/// 10-bit clip.
pub fn pattern_frame(spec: &ClipSpec, i: u32) -> RawFrame {
    let p = pattern(i, spec.size.width, spec.size.height, spec.seed);
    if spec.profile != Some(Profile::Main10) {
        return RawFrame::i420(spec.size, p.y, p.u, p.v);
    }
    let wide = |v: &u8| [0, *v];
    let y = p.y.iter().flat_map(wide).collect();
    let uv =
        p.u.iter()
            .zip(&p.v)
            .flat_map(|(u, v)| [0, *u, 0, *v])
            .collect();
    RawFrame::p010(spec.size, y, uv)
}

/// Frame `i` of a texture zooming in about the centre, 1 % a frame (I420, 8-bit): camera-like
/// motion SVT-AV1 codes as global motion at preset 4 and below (6B-2 Task 12's global motion
/// clip, issue #280).
pub fn zooming_frame(spec: &ClipSpec, i: u32) -> RawFrame {
    let (w, h) = (spec.size.width as usize, spec.size.height as usize);
    let scale = 1.0 + 0.01 * f64::from(i);
    let (cx, cy) = (w as f64 / 2.0, h as f64 / 2.0);
    let at = |x: usize, y: usize| -> f64 {
        let (x, y) = ((x as f64 - cx) / scale + cx, (y as f64 - cy) / scale + cy);
        (x * 0.21).sin() * (y * 0.17).cos() * 60.0 + (x * 0.05 + y * 0.07).sin() * 50.0
    };
    let sample = |v: f64, mid: f64, amp: f64| (mid + v * amp).clamp(16.0, 235.0) as u8;
    let (cw, ch) = (w.div_ceil(2), h.div_ceil(2));
    let y = (0..h * w)
        .map(|k| sample(at(k % w, k / w), 128.0, 1.0))
        .collect();
    let u = (0..ch * cw)
        .map(|k| sample(at(2 * (k % cw), 2 * (k / cw)), 128.0, 0.4))
        .collect();
    let v = (0..ch * cw)
        .map(|k| sample(at(2 * (k % cw) + 1, 2 * (k / cw)), 128.0, -0.3))
        .collect();
    RawFrame::i420(spec.size, y, u, v)
}

/// Encodes `spec.frames` pattern frames (`pattern(i, …)` carries frame id `i`) as
/// `spec.codec` and muxes them: AV1 with SVT-AV1, H.264 and HEVC with the OS encoder.
pub fn pattern_clip(spec: &ClipSpec) -> Result<Vec<u8>, CoreError> {
    pattern_clip_with(spec, |i| pattern_frame(spec, i))
}

/// [`pattern_clip`] with picture `i` from `picture` (a sync clip's flash frames in place of
/// some patterns; the e2e `render` scenario's `make_fixture --flash`).
pub fn pattern_clip_with(
    spec: &ClipSpec,
    picture: impl FnMut(u32) -> RawFrame,
) -> Result<Vec<u8>, CoreError> {
    let mut enc = open_encoder(
        &fixture_config(spec, spec.codec),
        &fixture_backends(spec.codec),
    )?;
    let packets = encode_all(&mut enc, spec.frames, picture)?;
    mux(spec, enc.config()?, &packets)
}

/// `spec.frames` packets of `config` (in decode order, each with the index of the frame it
/// shows as its pts) muxed into MP4 at `spec`'s timing, rotation, colour and edits.
fn mux(
    spec: &ClipSpec,
    config: CodecConfig,
    packets: &[EncodedPacket],
) -> Result<Vec<u8>, CoreError> {
    let (timescale, tick) = timing(spec.rate);
    let mut pts = Vec::with_capacity(spec.frames as usize + 1);
    let mut t = 0i64;
    for i in 0..spec.frames {
        pts.push(t);
        t += tick as i64
            * if spec.vfr {
                VFR[i as usize % VFR.len()]
            } else {
                1
            };
    }
    let mut w = Mp4Writer::new(Cursor::new(Vec::new()), Mp4Options::default())?;
    let track = w.add_video(VideoTrackConfig {
        config,
        coded: spec.size,
        timescale,
        rotation: spec.rotation,
        pixel_aspect: Rational::from_int(1),
        colour: spec.colour,
        hdr: spec.hdr,
    })?;
    if let Some(edits) = &spec.edits {
        w.set_knobs(
            track,
            fin_container::mux::knobs::TrackKnobs {
                edits: Some(edits.clone()),
                ..Default::default()
            },
        );
    }
    pts.push(t);
    // Packets come out in decode order, one per input frame; a packet's pts is the frame index
    // it was sent with. Decode times are the presentation times in order; composition times
    // are shifted by the largest lead of a decode time over its presentation time (B-frames),
    // so none precedes its decode time (the edit list starts the presentation at frame 0).
    let shift = (packets.iter().enumerate())
        .map(|(k, pk)| pts[k] - pts[pk.pts as usize])
        .max()
        .unwrap_or(0)
        .max(0);
    for (k, pk) in packets.iter().enumerate() {
        let cts = pts[pk.pts as usize] + shift;
        let (dts, next) = (pts[k], pts[k + 1]);
        w.write(track, &pk.data, cts, dts, (next - dts) as u32, pk.keyframe)?;
    }
    Ok(w.finish()?.into_inner())
}

/// SVT-AV1 temporal units of `spec`'s pattern frames in decode order, each with the index of
/// the frame it shows as its pts, encoded with the testing-only [`SvtKnobs`] (10-bit input,
/// film grain; 6B-2 Task 7). Raw packets, not muxed: the stateless AV1 machine's tests feed
/// them one by one. `spec.codec` must be AV1; `spec.profile` is ignored (`knobs.ten_bit`
/// chooses the depth).
pub fn av1_packets(spec: &ClipSpec, knobs: SvtKnobs) -> Result<Vec<EncodedPacket>, CoreError> {
    av1_packets_with(spec, knobs, |i| {
        let mut s = spec.clone();
        s.profile = knobs.ten_bit.then_some(Profile::Main10);
        pattern_frame(&s, i)
    })
}

/// [`av1_packets`] with picture `i` from `picture` (I420, or P010 with `knobs.ten_bit`).
pub fn av1_packets_with(
    spec: &ClipSpec,
    knobs: SvtKnobs,
    picture: impl FnMut(u32) -> RawFrame,
) -> Result<Vec<EncodedPacket>, CoreError> {
    av1_encode(spec, knobs, picture).map(|(_, p)| p)
}

/// [`av1_packets_with`] muxed into MP4 (as [`pattern_clip`]): a clip with the testing-only
/// [`SvtKnobs`] for readers (6B-2 Task 12's T3 rows: 10-bit, film grain, global motion).
pub fn av1_clip_with(
    spec: &ClipSpec,
    knobs: SvtKnobs,
    picture: impl FnMut(u32) -> RawFrame,
) -> Result<Vec<u8>, CoreError> {
    let (config, packets) = av1_encode(spec, knobs, picture)?;
    mux(spec, config, &packets)
}

fn av1_encode(
    spec: &ClipSpec,
    knobs: SvtKnobs,
    mut picture: impl FnMut(u32) -> RawFrame,
) -> Result<(CodecConfig, Vec<EncodedPacket>), CoreError> {
    if spec.codec != VideoCodec::Av1 {
        return Err(CoreError::new(
            "CODEC_UNAVAILABLE",
            "SVT-AV1 packets are AV1",
        ));
    }
    let mut enc = open_av1_fixture_encoder(
        &Av1EncoderConfig {
            size: spec.size,
            rate: spec.rate,
            preset: spec.preset,
            rc: Av1Rc::Crf(spec.crf),
            keyint: spec.keyint.max(1),
            threads: 1,
            colour: spec.colour,
        },
        knobs,
    )?;
    let mut packets = Vec::new();
    for i in 0..spec.frames {
        enc.send(&picture(i), i as i64, false)?;
        while let Some(p) = enc.receive()? {
            packets.push(p);
        }
    }
    enc.finish()?;
    while let Some(p) = enc.receive()? {
        packets.push(p);
    }
    Ok((enc.config(), packets))
}
