//! VideoToolbox decode, the Task 4 review's cases (plan 6B-1 Task 4, spec §10.1, §17): colour
//! the stream carries but the container does not (an H.264 SPS's VUI, an AV1 sequence header)
//! decides HDR and the frame's tags; a seek makes a new session; a session lost through the
//! output callback is rebuilt; rebuilds are bounded by a window, not once per life;
//! `CODEC_UNAVAILABLE` keeps its `os`. H.264 comes from this machine's VideoToolbox encoder
//! (`fixture::pattern_clip` through `open_encoder` and `EncodePurpose::TestFixture`, Task 5), AV1
//! from SVT-AV1. `FIN_REQUIRE_PLATFORM_CODECS=1` makes a skip a failure.

#![cfg(target_os = "macos")]

use std::io::Cursor;
use std::time::Duration;

use fin_codecs::apple::{VideoToolboxBackend, av1_decode_available};
use fin_codecs::fixture::{ClipSpec, pattern_clip};
use fin_codecs::{DecodedFrame, DecoderBackend, DecoderConfig, ProbeResult, open_decoder};
use fin_container::{CodecConfig, Demuxer, Limits, VideoTrack};
use fin_media::jobs::ToneMapped;
use fin_media::testing::read_id_y;
use fin_media::{
    ColourTags, DolbyVision, HdrInfo, Matrix, PixelFormat, Primaries, Range, Transfer, VideoCodec,
};

fn skip(what: &str) {
    assert!(
        std::env::var("FIN_REQUIRE_PLATFORM_CODECS").as_deref() != Ok("1"),
        "FIN_REQUIRE_PLATFORM_CODECS=1 but {what}"
    );
    eprintln!("notice: {what}; skipped");
}

fn track(file: &[u8]) -> (Demuxer<Cursor<Vec<u8>>>, VideoTrack) {
    let d = Demuxer::open(Cursor::new(file.to_vec()), &Limits::default()).unwrap();
    let t = d.video().cloned().unwrap();
    (d, t)
}

fn id(f: &DecodedFrame) -> Option<u32> {
    let (w, h) = (f.size.width, f.size.height);
    match f.format {
        PixelFormat::P010 => {
            let y: Vec<u8> = f.planes[0].data.chunks(2).map(|s| s[1]).collect();
            read_id_y(&y, w, h)
        }
        _ => read_id_y(&f.planes[0].data, w, h),
    }
}

/// Every frame of `t` (packets from `d`, sent with their composition times) through the
/// platform decoder.
fn decode_all(d: &mut Demuxer<Cursor<Vec<u8>>>, t: &VideoTrack) -> Vec<DecodedFrame> {
    let mut dec = open_decoder(&DecoderConfig::new(t), &ProbeResult::platform()).unwrap();
    assert_eq!(dec.backend().0, "videotoolbox");
    let (mut out, mut buf) = (Vec::new(), Vec::new());
    for n in 0..t.sample_count() {
        d.read_sample(t.track, n as u32, &mut buf).unwrap();
        dec.send(&buf, t.sample(n).unwrap().cts).unwrap();
        while let Some(f) = dec.receive().unwrap() {
            out.push(f);
        }
    }
    dec.finish().unwrap();
    while let Some(f) = dec.receive().unwrap() {
        out.push(f);
    }
    out
}

/// Bits of an RBSP, most significant first.
struct Bits<'a> {
    b: &'a [u8],
    at: usize,
}

impl Bits<'_> {
    fn u(&mut self, n: usize) -> u64 {
        (0..n).fold(0, |v, _| {
            let bit = (self.b[self.at / 8] >> (7 - self.at % 8)) & 1;
            self.at += 1;
            (v << 1) | bit as u64
        })
    }

    fn ue(&mut self) -> u64 {
        let mut zeros = 0;
        while self.u(1) == 0 {
            zeros += 1;
        }
        (1 << zeros) - 1 + self.u(zeros)
    }
}

#[derive(Default)]
struct BitWriter {
    out: Vec<u8>,
    n: usize,
}

impl BitWriter {
    fn put(&mut self, v: u64, bits: usize) {
        for i in (0..bits).rev() {
            if self.n.is_multiple_of(8) {
                self.out.push(0);
            }
            *self.out.last_mut().unwrap() |= (((v >> i) & 1) as u8) << (7 - self.n % 8);
            self.n += 1;
        }
    }
}

fn unescape(ebsp: &[u8]) -> Vec<u8> {
    let (mut out, mut zeros) = (Vec::new(), 0);
    for &b in ebsp {
        if zeros >= 2 && b == 3 {
            zeros = 0;
            continue;
        }
        zeros = if b == 0 { zeros + 1 } else { 0 };
        out.push(b);
    }
    out
}

fn escape(rbsp: &[u8]) -> Vec<u8> {
    let (mut out, mut zeros) = (Vec::new(), 0);
    for &b in rbsp {
        if zeros >= 2 && b <= 3 {
            out.push(3);
            zeros = 0;
        }
        zeros = if b == 0 { zeros + 1 } else { 0 };
        out.push(b);
    }
    out
}

/// An H.264 SPS (NAL header included) with a VUI holding only a video signal type: H.273
/// `(primaries, transfer, matrix)` and the range. The SPS must have no VUI yet (VideoToolbox's
/// encoder writes none for untagged input).
fn sps_with_vui(sps: &[u8], cicp: (u8, u8, u8), full: bool) -> Vec<u8> {
    let rbsp = unescape(&sps[1..]);
    let mut r = Bits { b: &rbsp, at: 0 };
    let profile = r.u(8);
    r.u(16); // constraint flags, level_idc
    r.ue(); // seq_parameter_set_id
    if matches!(profile, 100 | 110 | 122 | 244 | 44 | 83 | 86 | 118 | 128) {
        if r.ue() == 3 {
            r.u(1);
        }
        r.ue();
        r.ue();
        r.u(1);
        assert_eq!(r.u(1), 0, "no scaling matrices");
    }
    r.ue(); // log2_max_frame_num_minus4
    match r.ue() {
        0 => {
            r.ue();
        }
        1 => panic!("pic_order_cnt_type 1"),
        _ => {}
    }
    r.ue(); // max_num_ref_frames
    r.u(1);
    r.ue();
    r.ue();
    if r.u(1) == 0 {
        r.u(1); // mb_adaptive_frame_field_flag
    }
    r.u(1); // direct_8x8_inference_flag
    if r.u(1) == 1 {
        for _ in 0..4 {
            r.ue();
        }
    }
    let at = r.at;
    assert_eq!(r.u(1), 0, "the SPS has a VUI already");
    let mut w = BitWriter::default();
    let mut copy = Bits { b: &rbsp, at: 0 };
    for _ in 0..at {
        w.put(copy.u(1), 1);
    }
    w.put(1, 1); // vui_parameters_present_flag
    w.put(0, 2); // aspect_ratio_info_present_flag, overscan_info_present_flag
    w.put(1, 1); // video_signal_type_present_flag
    w.put(5, 3); // video_format: unspecified
    w.put(full as u64, 1);
    w.put(1, 1); // colour_description_present_flag
    w.put(cicp.0 as u64, 8);
    w.put(cicp.1 as u64, 8);
    w.put(cicp.2 as u64, 8);
    // chroma_loc, timing, NAL HRD, VCL HRD, pic_struct, bitstream_restriction: none.
    w.put(0, 6);
    w.put(1, 1); // rbsp_stop_one_bit
    while !w.n.is_multiple_of(8) {
        w.put(0, 1);
    }
    let mut out = vec![sps[0]];
    out.extend(escape(&w.out));
    out
}

/// `t`'s `avcC` with its SPS's VUI set as [`sps_with_vui`] does.
fn avcc_with_vui(t: &VideoTrack, cicp: (u8, u8, u8), full: bool) -> CodecConfig {
    let CodecConfig::Avc { avcc } = &t.config else {
        panic!("avcC")
    };
    assert_eq!(avcc[5] & 0x1f, 1, "one SPS");
    let n = u16::from_be_bytes([avcc[6], avcc[7]]) as usize;
    let sps = sps_with_vui(&avcc[8..8 + n], cicp, full);
    let mut out = avcc[..6].to_vec();
    out.extend((sps.len() as u16).to_be_bytes());
    out.extend(&sps);
    out.extend(&avcc[8 + n..]);
    CodecConfig::Avc { avcc: out }
}

/// An untagged H.264 pattern clip: no colour in the stream (the encoder writes no VUI for
/// unknown tags) nor in the container.
fn h264(frames: u32) -> Option<Vec<u8>> {
    let spec = ClipSpec {
        codec: VideoCodec::H264,
        frames,
        keyint: 10,
        colour: ColourTags::default(),
        ..ClipSpec::default()
    };
    match pattern_clip(&spec) {
        Ok(f) => Some(f),
        Err(e) if e.code == "CODEC_UNAVAILABLE" => {
            skip("no VideoToolbox H.264 encoder");
            None
        }
        Err(e) => panic!("{e:?}"),
    }
}

fn mean_abs_diff(a: &[u8], b: &[u8]) -> f64 {
    let sum: f64 = a
        .iter()
        .zip(b)
        .map(|(&x, &y)| (x as f64 - y as f64).abs())
        .sum();
    sum / a.len() as f64
}

/// An HLG stream whose only colour is its SPS's VUI (no `colr`) is HDR: tone-mapped by the OS,
/// tagged BT.709 and `toneMapped: os`, its luma away from the SDR reading. A VUI's BT.601 and
/// full range reach the frame (the range through a full-range session). A container's own
/// tags win over the VUI (fin-container's and fin-workers' order).
#[test]
fn h264_vui_colour_without_colr() {
    let Some(file) = h264(3) else { return };
    let (mut d, plain) = track(&file);
    let sdr = decode_all(&mut d, &plain);
    assert_eq!(sdr[0].tone_mapped, None);

    let mut hlg = plain.clone();
    hlg.config = avcc_with_vui(&plain, (9, 18, 9), false);
    hlg.colour = ColourTags::default();
    let mapped = decode_all(&mut d, &hlg);
    assert_eq!(mapped.len(), 3);
    for (i, f) in mapped.iter().enumerate() {
        assert_eq!(
            (f.format, f.colour, f.tone_mapped),
            (PixelFormat::Nv12, ColourTags::BT709, Some(ToneMapped::Os)),
            "frame {i}"
        );
    }
    let d_y = mean_abs_diff(&mapped[0].planes[0].data, &sdr[0].planes[0].data);
    eprintln!("H.264 VUI HLG: mean |ΔY| against the SDR reading {d_y:.1}");
    assert!(d_y > 8.0, "not tone-mapped (mean |ΔY| {d_y:.2})");

    let mut sd = plain.clone();
    sd.config = avcc_with_vui(&plain, (6, 6, 6), true);
    sd.colour = ColourTags::default();
    let f = &decode_all(&mut d, &sd)[0];
    assert_eq!(f.tone_mapped, None);
    assert_eq!(
        (
            f.colour.primaries,
            f.colour.transfer,
            f.colour.matrix,
            f.colour.range
        ),
        (
            Primaries::Bt601_525,
            Transfer::Bt709,
            Matrix::Bt601,
            Range::Full
        )
    );
    assert_eq!(id(f), Some(0));

    // The container says BT.709: it is read so, whatever the VUI says.
    let mut tagged = hlg.clone();
    tagged.colour = ColourTags::BT709;
    let f = &decode_all(&mut d, &tagged)[0];
    assert_eq!((f.colour, f.tone_mapped), (ColourTags::BT709, None));
}

fn av1(colour: ColourTags) -> Option<Vec<u8>> {
    if !av1_decode_available() {
        skip("no VideoToolbox AV1 decode on this machine (M3 or later)");
        return None;
    }
    Some(
        pattern_clip(&ClipSpec {
            frames: 3,
            colour,
            ..ClipSpec::default()
        })
        .unwrap(),
    )
}

/// AV1's colour is in its sequence header (VideoToolbox only guesses there): with no `colr`, an
/// HLG sequence header is tone-mapped and a BT.601 one tags the frame, from the `av1C` record's
/// sequence header or, without one, the first packet's.
#[test]
fn av1_sequence_header_colour_without_colr() {
    let hlg = ColourTags {
        primaries: Primaries::Bt2020,
        transfer: Transfer::Hlg,
        matrix: Matrix::Bt2020Ncl,
        ..ColourTags::default()
    };
    let Some(file) = av1(hlg) else { return };
    let (mut d, mut t) = track(&file);
    t.colour = ColourTags::default();
    let f = &decode_all(&mut d, &t)[0];
    assert_eq!(
        (f.format, f.colour, f.tone_mapped),
        (PixelFormat::Nv12, ColourTags::BT709, Some(ToneMapped::Os))
    );
    // `av1C` without its configOBUs: the first packet's sequence header says.
    let CodecConfig::Av1 { av1c } = &t.config else {
        panic!("av1C")
    };
    assert!(
        av1c.len() > 4,
        "the fixture's av1C carries its sequence header"
    );
    t.config = CodecConfig::Av1 {
        av1c: av1c[..4].to_vec(),
    };
    let f = &decode_all(&mut d, &t)[0];
    assert_eq!(f.tone_mapped, Some(ToneMapped::Os));

    let sd = ColourTags {
        primaries: Primaries::Bt601_525,
        transfer: Transfer::Bt709,
        matrix: Matrix::Bt601,
        range: Range::Full,
        ..ColourTags::default()
    };
    let file = av1(sd).unwrap();
    let (mut d, mut t) = track(&file);
    t.colour = ColourTags::default();
    let f = &decode_all(&mut d, &t)[0];
    assert_eq!(f.tone_mapped, None);
    assert_eq!(
        (
            f.colour.primaries,
            f.colour.transfer,
            f.colour.matrix,
            f.colour.range
        ),
        (
            Primaries::Bt601_525,
            Transfer::Bt709,
            Matrix::Bt601,
            Range::Full
        )
    );
    assert_eq!(id(f), Some(0));
}

/// A seek (`flush`) makes a new session, so no reference from before it survives; it spends no
/// rebuild (a lost session after it is still rebuilt), and the stream decodes as before.
#[test]
fn flush_makes_a_new_session() {
    let Some(file) = h264(30) else { return };
    let (mut d, t) = track(&file);
    let mut vt = fin_codecs::apple::testing::open(&DecoderConfig::new(&t)).unwrap();
    assert_eq!(vt.sessions_made(), 1);
    let mut buf = Vec::new();
    let mut run = |vt: &mut fin_codecs::apple::testing::Invalidatable,
                   from: u32,
                   to: u32,
                   lose_at: Option<u32>| {
        let mut ids = Vec::new();
        for n in from..to {
            if Some(n) == lose_at {
                vt.invalidate_session();
            }
            d.read_sample(t.track, n, &mut buf).unwrap();
            let dec = vt.decoder();
            dec.send(&buf, t.sample(n as usize).unwrap().cts).unwrap();
            while let Some(f) = dec.receive().unwrap() {
                ids.push(id(&f).unwrap());
            }
        }
        let dec = vt.decoder();
        dec.finish().unwrap();
        while let Some(f) = dec.receive().unwrap() {
            ids.push(id(&f).unwrap());
        }
        ids
    };
    assert_eq!(run(&mut vt, 0, 15, None), (0..15).collect::<Vec<_>>());
    for made in 2..5 {
        vt.decoder().flush().unwrap();
        assert_eq!(vt.sessions_made(), made, "one new session per flush");
    }
    assert_eq!(run(&mut vt, 10, 20, Some(13)), (10..20).collect::<Vec<_>>());
    assert_eq!(vt.sessions_made(), 5, "the rebuild");
}

/// A lost session reported through the output callback (the frame's status), not by
/// `decode_frame`, is rebuilt and replayed like one `decode_frame` reports.
#[test]
fn loss_reported_by_the_callback_is_rebuilt() {
    let Some(file) = h264(30) else { return };
    let (mut d, t) = track(&file);
    let mut vt = fin_codecs::apple::testing::open(&DecoderConfig::new(&t)).unwrap();
    let (mut buf, mut ids) = (Vec::new(), Vec::new());
    for n in 0..30 {
        if n == 13 {
            vt.lose_next_output();
        }
        d.read_sample(t.track, n, &mut buf).unwrap();
        let dec = vt.decoder();
        dec.send(&buf, t.sample(n as usize).unwrap().cts).unwrap();
        while let Some(f) = dec.receive().unwrap() {
            ids.push(id(&f).unwrap());
        }
    }
    let dec = vt.decoder();
    dec.finish().unwrap();
    while let Some(f) = dec.receive().unwrap() {
        ids.push(id(&f).unwrap());
    }
    assert_eq!(ids, (0..30).collect::<Vec<_>>(), "every frame, once");
    assert_eq!(vt.sessions_made(), 2, "rebuilt once");
}

/// A loss after the rebuild window is rebuilt again (the next GPU change); one inside it fails
/// (`session_invalidation_rebuilds_once` in `apple_decode.rs`).
#[test]
fn losses_apart_are_each_rebuilt() {
    let Some(file) = h264(30) else { return };
    let (mut d, t) = track(&file);
    let mut vt = fin_codecs::apple::testing::open(&DecoderConfig::new(&t)).unwrap();
    vt.set_rebuild_window(Duration::ZERO);
    let (mut buf, mut ids) = (Vec::new(), Vec::new());
    for n in 0..30 {
        if n == 13 || n == 24 {
            vt.invalidate_session();
        }
        d.read_sample(t.track, n, &mut buf).unwrap();
        let dec = vt.decoder();
        dec.send(&buf, t.sample(n as usize).unwrap().cts).unwrap();
        while let Some(f) = dec.receive().unwrap() {
            ids.push(id(&f).unwrap());
        }
    }
    assert_eq!(ids, (0..30).collect::<Vec<_>>());
    assert_eq!(vt.sessions_made(), 3);
}

/// `CODEC_UNAVAILABLE` from VideoToolbox keeps the `codec`, `direction` and `os` details every
/// such error has (spec §17) beside its own `reason`.
#[test]
fn unavailable_keeps_its_os() {
    let Some(file) = h264(3) else { return };
    let (_, mut t) = track(&file);
    t.hdr = Some(HdrInfo {
        dolby_vision: Some(DolbyVision {
            profile: 5,
            level: 6,
            rpu: true,
            enhancement_layer: false,
            base_layer: true,
            compatibility: 0,
        }),
        ..HdrInfo::default()
    });
    let e = VideoToolboxBackend
        .open(&DecoderConfig::new(&t))
        .err()
        .unwrap();
    assert_eq!(e.code, "CODEC_UNAVAILABLE");
    assert_eq!(e.details["reason"], "dolbyVisionProfile5");
    assert_eq!(e.details["os"], std::env::consts::OS);
    assert_eq!(
        (&e.details["codec"], &e.details["direction"]),
        (&"h264".into(), &"decode".into())
    );
}

/// A corrupt AV1 packet is `DECODE_FAILED` without a rebuild: VideoToolbox answers bad AV1 data
/// with `kVTVideoDecoderMalfunctionErr` (-12911), the status a broken session also gives, but
/// the session still answers, so it was not lost and the rebuild window is not spent on it. A
/// session torn down afterwards is still rebuilt.
#[test]
fn corrupt_av1_is_not_a_lost_session() {
    let Some(file) = av1(ColourTags::BT709) else {
        return;
    };
    let (mut d, t) = track(&file);
    let mut buf = Vec::new();
    d.read_sample(t.track, 0, &mut buf).unwrap();
    let mut vt = fin_codecs::apple::testing::open(&DecoderConfig::new(&t)).unwrap();
    let flipped: Vec<u8> = (buf.iter().enumerate())
        .map(|(i, &b)| if i % 7 == 3 { !b } else { b })
        .collect();
    let (mut made, mut errors) = (vt.sessions_made(), 0);
    for (name, data) in [
        ("half", buf[..buf.len() / 2].to_vec()),
        ("bit-flipped", flipped),
        ("3 bytes", buf[..3].to_vec()),
    ] {
        vt.decoder().flush().unwrap();
        made += 1;
        let dec = vt.decoder();
        let r = dec.send(&data, 0).and_then(|_| dec.finish()).and_then(|_| {
            while dec.receive()?.is_some() {}
            Ok(())
        });
        eprintln!("AV1 {name}: {r:?}");
        if let Err(e) = r {
            assert_eq!(e.code, "DECODE_FAILED", "{name}: {e:?}");
            errors += 1;
        }
        assert_eq!(vt.sessions_made(), made, "{name}: no rebuild");
    }
    assert!(errors >= 1, "no corrupt packet was refused");
    vt.decoder().flush().unwrap();
    vt.invalidate_session();
    let dec = vt.decoder();
    dec.send(&buf, 0).unwrap();
    dec.finish().unwrap();
    assert_eq!(id(&dec.receive().unwrap().expect("frame 0")), Some(0));
    assert_eq!(vt.sessions_made(), made + 2, "the flush, then the rebuild");
}
