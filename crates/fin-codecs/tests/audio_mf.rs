//! AAC through Media Foundation (6C plan Task 16): Microsoft's encoder → MP4 → Microsoft's
//! decoder round trips at Task 14's thresholds, the gapless length contract through the muxer
//! and the reader, the priming the whole delay (impulses), the audio rows of the capability
//! report, 5.1 at its bitrates, HE-AAC decoded (explicit and implicit SBR), no Media Foundation (an N edition, by the
//! hook) with the `mediaFeaturePack` fix, and typed failures. Windows only.

#![cfg(windows)]

use std::io::Cursor;
use std::sync::Mutex;

use fin_audio::testing::{analyse, signals};
use fin_codecs::audio::testing::caf::{PacketTable, caf_aac};
use fin_codecs::{
    AudioConfig, AudioEncoderConfig, AudioLimits, AudioReader, EncodedLength, EncodedPacket,
    open_audio_decoder, open_audio_encoder,
};
use fin_container::{AudioTrackConfig, CodecConfig, Demuxer, Limits, Mp4Writer};
use fin_media::audio_layout::{ChannelLayout, ChannelPos};
use fin_media::backend::{EncodePurpose, VendorClass};
use fin_media::jobs::{CapLevel, Direction, GuidanceCode};
use fin_media::{AudioCodec, AudioTrackInfo};

const RATE: u32 = 48_000;
const FRAME: u32 = 1024;

/// The Media Foundation hook is process-wide.
static HOOKS: Mutex<()> = Mutex::new(());

fn hooks() -> std::sync::MutexGuard<'static, ()> {
    HOOKS
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

fn skip(what: &str) {
    assert!(
        std::env::var("FIN_REQUIRE_PLATFORM_CODECS").as_deref() != Ok("1"),
        "FIN_REQUIRE_PLATFORM_CODECS=1 but {what}"
    );
    eprintln!("notice: {what}; skipped");
}

struct Encoded {
    rate: u32,
    packets: Vec<EncodedPacket>,
    len: EncodedLength,
    config: CodecConfig,
    frame_size: u32,
}

fn cfg(channels: u16, bitrate: u32) -> AudioEncoderConfig {
    cfg_at(RATE, channels, bitrate)
}

fn cfg_at(rate: u32, channels: u16, bitrate: u32) -> AudioEncoderConfig {
    AudioEncoderConfig {
        codec: AudioCodec::Aac,
        rate,
        channels,
        bitrate,
    }
}

fn encode(pcm: &[f32], channels: u16, bitrate: u32) -> Encoded {
    encode_at(pcm, RATE, channels, bitrate)
}

fn encode_at(pcm: &[f32], rate: u32, channels: u16, bitrate: u32) -> Encoded {
    let mut e = open_audio_encoder(&cfg_at(rate, channels, bitrate), EncodePurpose::Export)
        .expect("Media Foundation encodes AAC-LC");
    assert_eq!(e.backend().0, "mediafoundation");
    let mut packets = Vec::new();
    for piece in pcm.chunks(channels as usize * 777) {
        e.send(piece, 0).unwrap();
        while let Some(p) = e.receive().unwrap() {
            packets.push(p);
        }
    }
    let len = e.finish().unwrap();
    while let Some(p) = e.receive().unwrap() {
        packets.push(p);
    }
    assert_eq!(e.priming(), len.priming);
    Encoded {
        rate,
        packets,
        len,
        config: e.config(),
        frame_size: e.frame_size(),
    }
}

fn info(channels: u16) -> AudioTrackInfo {
    AudioTrackInfo {
        codec: AudioCodec::Aac,
        fourcc: "mp4a".into(),
        sample_rate: RATE,
        channels,
        priming: 0,
        padding: 0,
        start: 0,
    }
}

fn decode_all(enc: &Encoded, channels: u16) -> (Vec<f32>, ChannelLayout) {
    let out = decoded(enc, channels);
    assert!(out.iter().all(|a| a.rate == enc.rate));
    let layout = out.last().map(|a| a.layout.clone()).unwrap_or_default();
    (
        out.into_iter().flat_map(|a| a.interleaved).collect(),
        layout,
    )
}

/// Every chunk Microsoft's decoder gives for `enc`'s packets (at their pts) and its drain.
fn decoded(enc: &Encoded, channels: u16) -> Vec<fin_codecs::DecodedAudio> {
    let mut d =
        open_audio_decoder(&info(channels), &AudioConfig::Record(enc.config.clone())).unwrap();
    assert_eq!(d.backend().0, "mediafoundation");
    let mut out = Vec::new();
    for p in &enc.packets {
        d.send(&p.data, p.pts).unwrap();
        while let Some(a) = d.receive().unwrap() {
            out.push(a);
        }
    }
    d.finish().unwrap();
    while let Some(a) = d.receive().unwrap() {
        out.push(a);
    }
    out
}

fn aligned(enc: &Encoded, channels: u16) -> Vec<f32> {
    let (pcm, _) = decode_all(enc, channels);
    let n = channels as usize;
    let from = enc.len.priming as usize * n;
    pcm[from..from + enc.len.valid as usize * n].to_vec()
}

fn channel(pcm: &[f32], n: usize, c: usize) -> Vec<f32> {
    pcm.iter().skip(c).step_by(n).copied().collect()
}

fn interleave(chans: &[Vec<f32>]) -> Vec<f32> {
    (0..chans[0].len())
        .flat_map(|i| chans.iter().map(move |c| c[i]))
        .collect()
}

fn mp4(enc: &Encoded, channels: u16) -> Vec<u8> {
    let mut w = Mp4Writer::new(Cursor::new(Vec::new()), Default::default()).unwrap();
    let a = w
        .add_audio(AudioTrackConfig {
            config: enc.config.clone(),
            sample_rate: RATE,
            channels,
            priming: enc.len.priming,
            presented: Some(enc.len.valid),
        })
        .unwrap();
    for p in &enc.packets {
        w.write(a, &p.data, p.pts, p.dts, enc.frame_size, true)
            .unwrap();
    }
    w.finish().unwrap().into_inner()
}

fn read(bytes: Vec<u8>) -> Result<(AudioReader, Vec<f32>, ChannelLayout), fin_core::CoreError> {
    let mut r = AudioReader::open(Cursor::new(bytes), &AudioLimits::default())?;
    let (mut pcm, mut layout) = (Vec::new(), ChannelLayout::default());
    while let Some(c) = r.next()? {
        layout = c.layout;
        pcm.extend(c.interleaved);
    }
    Ok((r, pcm, layout))
}

fn stereo_sine(hz: f64, dbfs: f64, frames: usize) -> Vec<f32> {
    let secs = frames as f64 / RATE as f64;
    let mut s = signals::sine(hz, dbfs, secs + 1.0, RATE);
    s.truncate(frames);
    interleave(&[s.clone(), s])
}

fn available() -> bool {
    if fin_codecs::mf::media_foundation() {
        return true;
    }
    skip("no Media Foundation on this machine");
    false
}

#[test]
fn mf_aac_round_trip() {
    let _h = hooks();
    if !available() {
        return;
    }
    // 1 kHz at −6 dBFS, 192 kb/s stereo: level ±0.3 dB, residual after `priming` ≤ −20 dB.
    let src = stereo_sine(1000.0, -6.0, RATE as usize);
    let enc = encode(&src, 2, 192_000);
    assert_eq!(enc.len.valid, RATE as u64);
    let out = aligned(&enc, 2);
    for c in 0..2 {
        let (a, b) = (channel(&src, 2, c), channel(&out, 2, c));
        let level = analyse::rms_dbfs(&b) - analyse::rms_dbfs(&a);
        assert!(level.abs() <= 0.3, "channel {c}: level {level:.3} dB");
        let null = analyse::null_db(&a, &b);
        eprintln!("channel {c}: level {level:+.3} dB, residual {null:.1} dB");
        assert!(null <= -20.0, "channel {c}: residual {null:.1} dB");
    }
    // Pink noise: RMS within ±0.2 dB.
    let src = interleave(&[signals::pink(7, 2.0, RATE), signals::pink(8, 2.0, RATE)]);
    let out = aligned(&encode(&src, 2, 192_000), 2);
    for c in 0..2 {
        let level =
            analyse::rms_dbfs(&channel(&out, 2, c)) - analyse::rms_dbfs(&channel(&src, 2, c));
        assert!(level.abs() <= 0.2, "pink channel {c}: level {level:.3} dB");
    }
    // Through the muxer and the reader: the same count, the backend and its class.
    let enc = encode(&stereo_sine(1000.0, -6.0, 30_001), 2, 192_000);
    let (r, pcm, layout) = read(mp4(&enc, 2)).unwrap();
    assert_eq!(
        (r.info().codec, r.backend().0),
        (AudioCodec::Aac, "mediafoundation")
    );
    assert_eq!(r.decoder_class(), VendorClass::Os);
    assert_eq!(layout, ChannelLayout(vec![ChannelPos::L, ChannelPos::R]));
    assert_eq!(pcm.len(), 30_001 * 2);
    // Mono.
    let mut mono = signals::sine(1000.0, -6.0, 1.0, RATE);
    mono.truncate(RATE as usize);
    let enc = encode(&mono, 1, 96_000);
    let (_, layout) = decode_all(&enc, 1);
    assert_eq!(layout, ChannelLayout(vec![ChannelPos::C]));
}

/// The priming is the encoder's whole delay: an impulse train decodes, aligned by it, with
/// every impulse at its input sample, at each rate and layout the encoder takes.
#[test]
fn aac_priming_is_the_whole_delay_for_impulses() {
    let _h = hooks();
    if !available() {
        return;
    }
    for (rate, channels, bitrate) in [
        (48_000, 2, 192_000),
        (44_100, 2, 128_000),
        (48_000, 1, 96_000),
        (48_000, 6, 576_000),
    ] {
        let n = channels as usize;
        let src: Vec<f32> = (0..rate as usize)
            .flat_map(|i| {
                let v = if i % 4_800 == 2_000 { 0.5 } else { 0.0 };
                vec![v; n]
            })
            .collect();
        let enc = encode_at(&src, rate, channels, bitrate);
        let (all, _) = decode_all(&enc, channels);
        let left = channel(&all, n, 0);
        let first = (0..left.len())
            .max_by(|&a, &b| left[a].abs().total_cmp(&left[b].abs()))
            .unwrap();
        eprintln!(
            "{rate} Hz × {channels}: loudest impulse decoded at {first} (input 2000 + k·4800); \
             priming {}",
            enc.len.priming
        );
        let out = aligned(&enc, channels);
        // Every channel but the LFE (band-limited) carries the impulses.
        for c in (0..n).filter(|&c| n != 6 || c != 3) {
            let ch = channel(&out, n, c);
            for (w, win) in ch.as_chunks::<4_800>().0.iter().enumerate() {
                let peak = (0..win.len())
                    .max_by(|&a, &b| win[a].abs().total_cmp(&win[b].abs()))
                    .unwrap();
                assert_eq!(
                    peak, 2_000,
                    "{rate} Hz × {channels}, channel {c}, impulse {w}"
                );
            }
        }
    }
}

/// 5.1 (AAC Profile level 4) across the bitrates Microsoft's encoder takes for six channels:
/// every channel's own tone comes back at its level, in its place; a bitrate it does not take
/// for a layout is refused typed, before the MFT.
#[test]
fn mf_five_one_bitrates() {
    let _h = hooks();
    if !available() {
        return;
    }
    // L R C LFE Ls Rs (WAVE order), each its own frequency; the LFE low.
    let hz = [400.0, 600.0, 800.0, 60.0, 1_000.0, 1_200.0];
    let chans: Vec<Vec<f32>> = hz
        .iter()
        .map(|&f| {
            let mut s = signals::sine(f, -12.0, 2.0, RATE);
            s.truncate(RATE as usize);
            s
        })
        .collect();
    let src = interleave(&chans);
    let mut sizes = Vec::new();
    for bitrate in [192_000, 576_000, 1_152_000] {
        let enc = encode(&src, 6, bitrate);
        sizes.push(enc.packets.iter().map(|p| p.data.len()).sum::<usize>());
        let (pcm, layout) = decode_all(&enc, 6);
        assert_eq!(layout.0.len(), 6, "{bitrate}: {layout:?}");
        let out = aligned(&enc, 6);
        for (c, a) in chans.iter().enumerate() {
            let b = channel(&out, 6, c);
            let level = analyse::rms_dbfs(&b) - analyse::rms_dbfs(a);
            let null = analyse::null_db(a, &b);
            eprintln!("{bitrate} b/s channel {c}: level {level:+.3} dB, residual {null:.1} dB");
            assert!(
                level.abs() <= 0.5,
                "{bitrate} channel {c}: level {level:.3} dB"
            );
            assert!(
                null <= -15.0,
                "{bitrate} channel {c}: residual {null:.1} dB"
            );
        }
        assert!(pcm.len() >= src.len());
    }
    // The bitrate is the stream's (one second: bytes ≈ bitrate / 8).
    eprintln!("5.1 bytes for one second at 192/576/1152 kb/s: {sizes:?}");
    assert!(sizes.windows(2).all(|w| w[1] > w[0]), "{sizes:?}");
    // The edges of the mono and stereo sets open.
    for (channels, bitrate) in [(1, 48_000), (1, 192_000), (2, 96_000), (2, 320_000)] {
        let e = open_audio_encoder(&cfg(channels, bitrate), EncodePurpose::Export);
        assert!(e.is_ok(), "{channels} × {bitrate}: {:?}", e.err());
    }
    for (channels, bitrate) in [(6, 96_000), (6, 384_000), (2, 576_000), (1, 256_000)] {
        let e = open_audio_encoder(&cfg(channels, bitrate), EncodePurpose::Export)
            .err()
            .expect("refused");
        assert_eq!(
            (e.code.as_str(), &e.details["reason"]),
            ("CODEC_UNAVAILABLE", &"bitrate".into()),
            "{channels} × {bitrate}"
        );
    }
}

#[test]
fn mf_gapless_lengths() {
    let _h = hooks();
    if !available() {
        return;
    }
    for n in [1usize, 1_023, 1_024, 1_025, 48_000, 48_001] {
        let enc = encode(&stereo_sine(440.0, -6.0, n), 2, 192_000);
        let EncodedLength {
            priming,
            valid,
            padding,
        } = enc.len;
        assert_eq!(valid, n as u64);
        assert!(padding < FRAME, "{n}: {:?}", enc.len);
        let (all, _) = decode_all(&enc, 2);
        assert_eq!(
            (all.len() / 2) as u64,
            priming as u64 + valid + padding as u64,
            "{n}: the decoded total"
        );
        let bytes = mp4(&enc, 2);
        let d = Demuxer::open(Cursor::new(bytes.clone()), &Limits::default()).unwrap();
        let a = d.info().audio.clone().unwrap();
        assert_eq!((a.priming, a.padding), (priming, padding), "{n}");
        let (_, pcm, _) = read(bytes).unwrap();
        assert_eq!(pcm.len(), n * 2, "{n}: exactly the samples sent");
    }
}

/// AAC decode and encode are `os` through `mediafoundation` in the capability report.
#[test]
fn caps_audio_rows_win() {
    let _h = hooks();
    let r = fin_codecs::probe::probe(&fin_codecs::ProbeResult::software_only());
    let aac = r.audio.iter().find(|a| a.codec == AudioCodec::Aac).unwrap();
    eprintln!("{aac:?}");
    assert_eq!((aac.decode, aac.encode), (CapLevel::Sw, CapLevel::Sw));
    for direction in [Direction::Decode, Direction::Encode] {
        let b = (aac.backends.iter())
            .find(|b| b.direction == direction)
            .unwrap();
        assert_eq!(
            (b.name.as_str(), b.class),
            ("mediafoundation", VendorClass::Os),
            "{direction:?}"
        );
    }
    assert!(aac.guidance.is_empty(), "{:?}", aac.guidance);
}

/// Every packet of `pcm` (stereo) through the encoder at 96 kb/s. Its length accounting is
/// AAC-LC's (1,024 samples a packet; HE-AAC's are 2,048 at the output rate), so `finish`'s
/// "short" is expected and the lengths are not used.
fn he_aac(pcm: &[f32]) -> Encoded {
    let mut e = open_audio_encoder(&cfg(2, 96_000), EncodePurpose::Export).unwrap();
    let mut packets = Vec::new();
    for piece in pcm.chunks(2 * 777) {
        e.send(piece, 0).unwrap();
        while let Some(p) = e.receive().unwrap() {
            packets.push(p);
        }
    }
    let _ = e.finish();
    while let Some(p) = e.receive().unwrap() {
        packets.push(p);
    }
    Encoded {
        rate: RATE,
        packets,
        len: EncodedLength {
            priming: 0,
            valid: 0,
            padding: 0,
        },
        config: e.config(),
        frame_size: 2 * FRAME,
    }
}

/// HE-AAC v1 (SBR) made by Microsoft's encoder (the test hook: profile level 0x2C, 96 kb/s,
/// a 24 kHz core under 48 kHz), decoded at the extension rate: explicit signalling (the ASC
/// Microsoft writes: object type 5), and implicit (the same packets under a plain AAC-LC ASC at
/// the core rate, the SBR found in the stream). Two channels, the tone's level, the length.
#[test]
fn mf_he_aac_decodes() {
    let _h = hooks();
    if !available() {
        return;
    }
    let src = stereo_sine(1000.0, -12.0, RATE as usize);
    fin_codecs::mf::testing::aac_encoder_profile(0x2c);
    let enc = std::panic::catch_unwind(|| he_aac(&src));
    fin_codecs::mf::testing::aac_encoder_profile(0);
    let mut enc = enc.unwrap();
    let CodecConfig::Aac { esds } = &enc.config else {
        unreachable!()
    };
    let at = esds.windows(4).position(|w| w == [0x2b, 0x11, 0x88, 0x00]);
    assert!(at.is_some(), "an explicit HE-AAC ASC: {esds:02x?}");
    let implicit = {
        let mut e = esds.clone();
        // Object type 2 (LC), 24 kHz (index 6), two channels: 00010 0110 0010 000.
        e.splice(at.unwrap()..at.unwrap() + 4, [0x13, 0x10, 0x00, 0x00]);
        CodecConfig::Aac { esds: e }
    };
    for (name, config) in [("explicit", enc.config.clone()), ("implicit", implicit)] {
        enc.config = config;
        let out = decoded(&enc, 2);
        let rates: std::collections::BTreeSet<u32> = out.iter().map(|a| a.rate).collect();
        let pcm: Vec<f32> = (out.iter())
            .filter(|a| a.rate == RATE)
            .flat_map(|a| a.interleaved.iter().copied())
            .collect();
        let layout = out.last().map(|a| a.layout.clone()).unwrap_or_default();
        eprintln!(
            "{name}: rates {rates:?}, {} frames at 48 kHz, layout {layout:?}",
            pcm.len() / 2
        );
        assert_eq!(rates.into_iter().collect::<Vec<_>>(), [RATE], "{name}");
        assert_eq!(
            layout,
            ChannelLayout(vec![ChannelPos::L, ChannelPos::R]),
            "{name}"
        );
        // At least every input frame (the SBR delay and the last packet's padding add some).
        let frames = pcm.len() / 2;
        assert!(
            frames >= RATE as usize && frames < RATE as usize + 8 * 2_048,
            "{name}: {frames}"
        );
        // The tone's level over the middle second's half (past any delay).
        let mid = |x: &[f32]| channel(x, 2, 0)[12_000..36_000].to_vec();
        let level = analyse::rms_dbfs(&mid(&pcm)) - analyse::rms_dbfs(&mid(&src));
        eprintln!("{name}: level {level:+.2} dB");
        assert!(level.abs() <= 1.0, "{name}: level {level:.2} dB");
    }
}

/// HE-AAC as Apple's tools store it, from Microsoft's encoder's packets: afconvert `-d aach`'s
/// backward-compatible config (AAC-LC 24 kHz stereo, sync 0x2b7 SBR at 48 kHz) in an M4A whose
/// sample entry and timescale state the 24 kHz core, and in a CAF whose `desc` and `pakt` do.
/// The reader presents the SBR rate (what `fin-probe` reports for the same files): Media
/// Foundation must decode at 48 kHz throughout (no `DECODE_FAILED` "changed its channels or
/// rate"), 2,048 frames a packet. (Run on a Windows host; this Mac cannot.)
#[test]
fn mf_he_aac_in_apple_containers_reads_at_the_sbr_rate() {
    let _h = hooks();
    if !available() {
        return;
    }
    let src = stereo_sine(1000.0, -12.0, RATE as usize);
    fin_codecs::mf::testing::aac_encoder_profile(0x2c);
    let enc = std::panic::catch_unwind(|| he_aac(&src));
    fin_codecs::mf::testing::aac_encoder_profile(0);
    let enc = enc.unwrap();
    let esds = fin_container::testing::apple::esds(&[0x13, 0x10, 0x56, 0xE5, 0x98]);
    let packets: Vec<Vec<u8>> = enc.packets.iter().map(|p| p.data.clone()).collect();
    let n = packets.len();
    let mut w = Mp4Writer::new(Cursor::new(Vec::new()), Default::default()).unwrap();
    let a = w
        .add_audio(AudioTrackConfig {
            config: CodecConfig::Aac { esds: esds.clone() },
            sample_rate: 24_000,
            channels: 2,
            priming: 0,
            presented: None,
        })
        .unwrap();
    for (k, p) in packets.iter().enumerate() {
        let t = k as i64 * 1024;
        w.write(a, p, t, t, 1024, true).unwrap();
    }
    let m4a = w.finish().unwrap().into_inner();
    let table = PacketTable {
        valid: n as i64 * 1024,
        priming: 0,
        remainder: 0,
    };
    let caf = caf_aac(&packets, &esds[4..], 24_000, 2, 1024, table);
    for (name, bytes) in [("m4a", m4a), ("caf", caf)] {
        let (r, pcm, layout) = read(bytes).unwrap_or_else(|e| panic!("{name}: {e:?}"));
        eprintln!("{name}: {:?}, {} frames", r.info(), pcm.len() / 2);
        assert_eq!(
            (r.info().sample_rate, layout.channels()),
            (RATE, 2),
            "{name}"
        );
        assert_eq!(
            pcm.len() / 2,
            n * 2048,
            "{name}: every packet's 2,048 frames"
        );
    }
}

/// The decoder's output type changing mid-stream (`MF_E_TRANSFORM_STREAM_CHANGE`; the hook
/// makes the MFT's next output one, as HE-AAC's late SBR discovery may) is renegotiated: float
/// output again, its rate and layout read back, and the decode goes on with nothing lost.
#[test]
fn mf_decoder_follows_a_stream_change() {
    let _h = hooks();
    if !available() {
        return;
    }
    let enc = encode(&stereo_sine(1000.0, -6.0, RATE as usize), 2, 192_000);
    let (want, _) = decode_all(&enc, 2);
    let mut d = open_audio_decoder(&info(2), &AudioConfig::Record(enc.config.clone())).unwrap();
    let mut got = Vec::new();
    for (i, p) in enc.packets.iter().enumerate() {
        if i == 10 {
            fin_codecs::mf::testing::aac_decoder_stream_change();
        }
        d.send(&p.data, p.pts).unwrap();
        while let Some(a) = d.receive().unwrap() {
            assert_eq!((a.rate, a.layout.0.len()), (RATE, 2));
            got.extend(a.interleaved);
        }
    }
    d.finish().unwrap();
    while let Some(a) = d.receive().unwrap() {
        got.extend(a.interleaved);
    }
    assert_eq!(got.len(), want.len());
    let null = analyse::null_db(&want, &got);
    eprintln!("after a stream change: residual {null:.1} dB against a plain decode");
    assert!(null <= -60.0, "{null:.1} dB");
}

/// The decoder's chunks carry their packets' pts (a stream that does not start at 0), and a
/// flush starts it again at the next packet's.
#[test]
fn mf_decoder_pts() {
    let _h = hooks();
    if !available() {
        return;
    }
    let enc = encode(&stereo_sine(440.0, -6.0, 20 * FRAME as usize), 2, 192_000);
    let mut d = open_audio_decoder(&info(2), &AudioConfig::Record(enc.config.clone())).unwrap();
    let run = |d: &mut Box<dyn fin_codecs::AudioDecoder>, base: i64| {
        let mut pts = Vec::new();
        for (k, p) in enc.packets.iter().enumerate() {
            d.send(&p.data, base + k as i64 * i64::from(FRAME)).unwrap();
            while let Some(a) = d.receive().unwrap() {
                pts.push((a.pts, a.interleaved.len() / 2));
            }
        }
        pts
    };
    let first = run(&mut d, 5_000);
    eprintln!(
        "chunks (pts, frames) from 5000: {:?}",
        &first[..4.min(first.len())]
    );
    assert_eq!(first[0].0, 5_000, "{first:?}");
    for w in first.windows(2) {
        assert_eq!(w[1].0, w[0].0 + w[0].1 as i64, "{first:?}");
    }
    d.flush().unwrap();
    let again = run(&mut d, 0);
    assert_eq!(again[0].0, 0, "{again:?}");
}

/// No Media Foundation (the hook: `mfplat.dll` reported missing): both directions are
/// `CODEC_UNAVAILABLE` with the `mediaFeaturePack` fix, and the report says so.
#[test]
fn mf_missing_mft_guidance() {
    let _h = hooks();
    let enc = available().then(|| encode(&stereo_sine(440.0, -6.0, 2048), 2, 192_000));
    fin_codecs::mf::testing::hide_media_foundation(true);
    let e = open_audio_encoder(&cfg(2, 192_000), EncodePurpose::Export).err();
    let d = enc.map(|enc| open_audio_decoder(&info(2), &AudioConfig::Record(enc.config)).err());
    let r = fin_codecs::probe::probe(&fin_codecs::ProbeResult::software_only());
    fin_codecs::mf::testing::hide_media_foundation(false);
    let e = e.expect("no AAC encoder");
    assert_eq!(
        (e.code.as_str(), &e.details["guidance"]),
        ("CODEC_UNAVAILABLE", &"mediaFeaturePack".into())
    );
    assert!(
        e.fix
            .as_deref()
            .unwrap_or("")
            .contains("Media Feature Pack"),
        "{e:?}"
    );
    if let Some(Some(d)) = d {
        assert_eq!(
            (d.code.as_str(), &d.details["guidance"]),
            ("CODEC_UNAVAILABLE", &"mediaFeaturePack".into())
        );
    }
    let aac = r.audio.iter().find(|a| a.codec == AudioCodec::Aac).unwrap();
    assert!(
        aac.guidance
            .iter()
            .any(|g| g.code == GuidanceCode::MediaFeaturePack),
        "{aac:?}"
    );
    // The live row lists no AAC backend there (an export reading it is refused before it runs).
    assert_eq!(
        (aac.decode, aac.encode),
        (CapLevel::None, CapLevel::None),
        "{aac:?}"
    );
    assert!(aac.backends.is_empty(), "{aac:?}");
}

#[test]
fn mf_corrupt_typed() {
    let _h = hooks();
    if !available() {
        return;
    }
    let enc = encode(&stereo_sine(440.0, -6.0, 4096), 2, 192_000);
    let mut d = open_audio_decoder(&info(2), &AudioConfig::Record(enc.config.clone())).unwrap();
    for (name, data) in [
        ("3 bytes", enc.packets[2].data[..3].to_vec()),
        ("garbage", vec![0xff; 300]),
    ] {
        match d.send(&data, 0).and_then(|_| d.finish()) {
            Ok(()) => eprintln!("{name}: concealed"),
            Err(e) => {
                assert_eq!(e.code, "DECODE_FAILED", "{name}: {e:?}");
                assert!(e.details["hresult"].is_i64(), "{e:?}");
            }
        }
        d.flush().unwrap();
    }
    // A cut configuration record is `MEDIA_CORRUPT`; unsupported settings are refused typed.
    let cut = CodecConfig::Aac {
        esds: vec![0, 0, 0, 0, 3],
    };
    let e = open_audio_decoder(&info(2), &AudioConfig::Record(cut))
        .err()
        .unwrap();
    assert_eq!(e.code, "MEDIA_CORRUPT");
    let e = open_audio_encoder(&cfg(2, 100_000), EncodePurpose::Export)
        .err()
        .unwrap();
    assert_eq!(
        (e.code.as_str(), &e.details["reason"]),
        ("CODEC_UNAVAILABLE", &"bitrate".into())
    );
}
