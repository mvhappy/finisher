//! AAC through AudioToolbox on macOS (6C plan Task 15, Decisions 9, 22 and 24): its own encoder
//! → MP4 → its decoder round trips at Task 14's thresholds, the gapless length contract through
//! the muxer and the reader (priming from `kAudioConverterPrimeInfo`), HE-AAC and HE-AAC v2
//! decoding, multichannel output order against its layout, typed failures, the `os` class
//! and the capability rows. Lossy tolerances are stated per test; the measured numbers are
//! printed (`--nocapture`). AudioToolbox is part of macOS, so nothing here
//! skips; `FIN_REQUIRE_PLATFORM_CODECS=1` is honoured for the HE-AAC encoder all the same.
//! AAC in CAF (symphonia's CAF reader feeding AudioToolbox, trimmed by the `pakt` chunk) reads
//! as the same track in MP4 does, from synthetic files and from `afconvert`'s.
#![cfg(target_os = "macos")]

use std::io::Cursor;

use fin_audio::testing::{analyse, signals};
use fin_codecs::audio::testing::caf::{PacketTable, caf_aac, insert_chunks};
use fin_codecs::audio::testing::wav::{WavFormat, wav};
use fin_codecs::probe;
use fin_codecs::{
    AudioConfig, AudioDecoder, AudioEncoder, AudioEncoderConfig, AudioLimits, AudioReader,
    EncodedLength, EncodedPacket, ProbeResult, open_audio_decoder, open_audio_encoder,
};
use fin_container::{AudioTrackConfig, CodecConfig, Demuxer, Limits, Mp4Writer};
use fin_core::CoreError;
use fin_media::audio_layout::{ChannelLayout, ChannelPos};
use fin_media::backend::{EncodePurpose, VendorClass};
use fin_media::backend_audio::audio_backend;
use fin_media::jobs::{AudioProfile, CapLevel, Direction};
use fin_media::{AudioCodec, AudioTrackInfo};

const RATE: u32 = 48_000;
const FRAME: u32 = 1024;

struct Encoded {
    packets: Vec<EncodedPacket>,
    len: EncodedLength,
    config: CodecConfig,
    frame_size: u32,
}

fn cfg(channels: u16, bitrate: u32) -> AudioEncoderConfig {
    AudioEncoderConfig {
        codec: AudioCodec::Aac,
        rate: RATE,
        channels,
        bitrate,
    }
}

fn run(mut e: Box<dyn AudioEncoder>, pcm: &[f32], channels: u16) -> Encoded {
    let mut packets = Vec::new();
    // Uneven pieces, so the encoder's own framing is what counts.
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
        packets,
        len,
        config: e.config(),
        frame_size: e.frame_size(),
    }
}

fn encode(pcm: &[f32], channels: u16, bitrate: u32) -> Encoded {
    let e = open_audio_encoder(&cfg(channels, bitrate), EncodePurpose::Export)
        .expect("AudioToolbox encodes AAC-LC on macOS");
    assert_eq!(e.backend().0, "audiotoolbox");
    run(e, pcm, channels)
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

fn decoder(enc: &Encoded, channels: u16) -> Box<dyn AudioDecoder> {
    open_audio_decoder(&info(channels), &AudioConfig::Record(enc.config.clone())).unwrap()
}

/// Every decoded sample of `enc` (priming and padding included), the layout and the rate.
fn decode_all(enc: &Encoded, channels: u16) -> (Vec<f32>, ChannelLayout, u32) {
    let mut d = decoder(enc, channels);
    assert_eq!(d.backend().0, "audiotoolbox");
    let (mut pcm, mut layout, mut rate) = (Vec::new(), ChannelLayout::default(), 0);
    for p in &enc.packets {
        d.send(&p.data, p.pts).unwrap();
        while let Some(a) = d.receive().unwrap() {
            (layout, rate) = (a.layout, a.rate);
            pcm.extend(a.interleaved);
        }
    }
    d.finish().unwrap();
    while let Some(a) = d.receive().unwrap() {
        pcm.extend(a.interleaved);
    }
    (pcm, layout, rate)
}

/// Decoded samples aligned with the input: from `priming`, `valid` frames.
fn aligned(enc: &Encoded, channels: u16) -> Vec<f32> {
    let (pcm, _, _) = decode_all(enc, channels);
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

/// An MP4 of `enc` with `presented = valid` (Decision 22).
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

fn read(bytes: Vec<u8>) -> Result<(AudioReader, Vec<f32>, ChannelLayout), CoreError> {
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

/// `Σ a[i]·b[i + lag]` over the overlap.
fn corr(a: &[f32], b: &[f32], lag: i64) -> f64 {
    (0..a.len() as i64)
        .filter_map(|i| {
            let j = i + lag;
            (j >= 0 && (j as usize) < b.len()).then(|| a[i as usize] as f64 * b[j as usize] as f64)
        })
        .sum()
}

fn best_lag(a: &[f32], b: &[f32], range: i64) -> i64 {
    (-range..=range)
        .max_by(|&x, &y| corr(a, b, x).total_cmp(&corr(a, b, y)))
        .unwrap()
}

#[test]
fn toolbox_aac_round_trip() {
    // 1 kHz at −6 dBFS, 192 kb/s stereo (6E's template rate): level ±0.3 dB, the residual after
    // aligning by `priming` at most −20 dB (Task 14's thresholds).
    let src = stereo_sine(1000.0, -6.0, RATE as usize);
    let enc = encode(&src, 2, 192_000);
    assert_eq!(enc.len.valid, RATE as u64);
    assert_eq!(enc.frame_size, FRAME);
    let CodecConfig::Aac { .. } = &enc.config else {
        panic!("an esds record")
    };
    let out = aligned(&enc, 2);
    for c in 0..2 {
        let (a, b) = (channel(&src, 2, c), channel(&out, 2, c));
        let level = analyse::rms_dbfs(&b) - analyse::rms_dbfs(&a);
        let null = analyse::null_db(&a, &b);
        let hz = analyse::dominant_hz(&b, RATE);
        eprintln!("sine ch{c}: level {level:+.3} dB, null {null:.1} dB, dominant {hz:.2} Hz");
        assert!(level.abs() <= 0.3, "channel {c}: level {level:.3} dB");
        assert!(null <= -20.0, "channel {c}: residual {null:.1} dB");
        assert!((hz - 1000.0).abs() <= 1.0, "channel {c}: {hz} Hz");
    }
    let (a, b) = (channel(&src, 2, 0), channel(&out, 2, 0));
    assert_eq!(
        best_lag(&a, &b, 8),
        0,
        "the priming is the encoder's whole delay"
    );
    // Pink noise: RMS within ±0.2 dB.
    let src = interleave(&[signals::pink(7, 2.0, RATE), signals::pink(8, 2.0, RATE)]);
    let enc = encode(&src, 2, 192_000);
    let out = aligned(&enc, 2);
    for c in 0..2 {
        let (a, b) = (channel(&src, 2, c), channel(&out, 2, c));
        let level = analyse::rms_dbfs(&b) - analyse::rms_dbfs(&a);
        eprintln!("pink ch{c}: level {level:+.3} dB");
        assert!(level.abs() <= 0.2, "pink channel {c}: level {level:.3} dB");
    }
    // Through the MP4 muxer and the reader: the same samples, the backend and its class.
    let enc = encode(&stereo_sine(1000.0, -6.0, 30_001), 2, 192_000);
    let (r, pcm, layout) = read(mp4(&enc, 2)).unwrap();
    assert_eq!(
        (r.info().codec, r.backend().0),
        (AudioCodec::Aac, "audiotoolbox")
    );
    assert_eq!(r.decoder_class(), VendorClass::Os);
    assert_eq!(layout, ChannelLayout(vec![ChannelPos::L, ChannelPos::R]));
    assert_eq!(pcm.len(), 30_001 * 2);
}

#[test]
fn toolbox_mono_round_trip() {
    let mut mono = signals::sine(1000.0, -6.0, 1.0, RATE);
    mono.truncate(RATE as usize);
    let enc = encode(&mono, 1, 96_000);
    let (_, layout, rate) = decode_all(&enc, 1);
    assert_eq!((layout, rate), (ChannelLayout(vec![ChannelPos::C]), RATE));
    let out = aligned(&enc, 1);
    let level = analyse::rms_dbfs(&out) - analyse::rms_dbfs(&mono);
    eprintln!("mono: level {level:+.3} dB");
    assert!(level.abs() <= 0.3, "mono level {level:.3} dB");
}

/// The priming is the encoder's whole delay for broadband content too: an impulse train
/// decodes, aligned by `priming`, with every impulse at its input sample.
#[test]
fn toolbox_priming_is_the_whole_delay_for_impulses() {
    let n = RATE as usize;
    let src: Vec<f32> = (0..n)
        .flat_map(|i| {
            let v = if i % 4_800 == 2_000 { 0.5 } else { 0.0 };
            [v, v]
        })
        .collect();
    let enc = encode(&src, 2, 192_000);
    let left = channel(&aligned(&enc, 2), 2, 0);
    for (w, win) in left.chunks(4_800).enumerate() {
        let peak = (0..win.len())
            .max_by(|&a, &b| win[a].abs().total_cmp(&win[b].abs()))
            .unwrap();
        assert_eq!(peak, 2_000, "impulse {w}");
    }
}

#[test]
fn toolbox_gapless_lengths() {
    for n in [1usize, 1_023, 1_024, 1_025, 48_000, 48_001] {
        let src = stereo_sine(440.0, -6.0, n);
        let enc = encode(&src, 2, 192_000);
        let EncodedLength {
            priming,
            valid,
            padding,
        } = enc.len;
        eprintln!("{n}: {:?}, {} packets", enc.len, enc.packets.len());
        assert_eq!(valid, n as u64, "valid is the samples sent");
        assert!(
            priming > 0,
            "{n}: kAudioConverterPrimeInfo's leading frames"
        );
        assert!(padding < FRAME, "{n}: {:?}", enc.len);
        let (all, _, _) = decode_all(&enc, 2);
        assert_eq!(
            (all.len() / 2) as u64,
            priming as u64 + valid + padding as u64,
            "{n}: the decoded total"
        );
        let bytes = mp4(&enc, 2);
        let d = Demuxer::open(Cursor::new(bytes.clone()), &Limits::default()).unwrap();
        let a = d.info().audio.clone().unwrap();
        assert_eq!(
            (a.priming, a.padding),
            (priming, padding),
            "{n}: the edit's media time and the demuxer's padding"
        );
        let (_, pcm, _) = read(bytes).unwrap();
        assert_eq!(pcm.len(), n * 2, "{n}: exactly the samples sent");
        let from = priming as usize * 2;
        assert!(
            close(&pcm, &all[from..from + n * 2]),
            "{n}: the reader trims exactly the priming"
        );
    }
}

/// HE-AAC (SBR over a 24 kHz core) from AudioToolbox's `kAudioFormatMPEG4AAC_HE` encoder (a
/// test fixture: Finisher encodes AAC-LC only): decoded at 48 kHz, level within ±0.5 dB.
#[test]
fn toolbox_he_aac_decodes() {
    let src = stereo_sine(1000.0, -6.0, 2 * RATE as usize);
    let e = match fin_codecs::audio::testing::toolbox_he_aac(&cfg(2, 64_000)) {
        Ok(e) => e,
        Err(e) => {
            assert!(
                std::env::var("FIN_REQUIRE_PLATFORM_CODECS").as_deref() != Ok("1"),
                "FIN_REQUIRE_PLATFORM_CODECS=1 but no HE-AAC encoder: {e:?}"
            );
            eprintln!("notice: no HE-AAC encoder here ({}); skipped", e.code);
            return;
        }
    };
    let enc = run(e, &src, 2);
    assert_eq!(enc.frame_size, 2 * FRAME);
    eprintln!("he-aac: {:?}, {} packets", enc.len, enc.packets.len());
    let (pcm, layout, rate) = decode_all(&enc, 2);
    assert_eq!(rate, RATE, "SBR doubles the 24 kHz core");
    assert_eq!(layout, ChannelLayout(vec![ChannelPos::L, ChannelPos::R]));
    // Level over the middle second (away from the priming and the end, whatever the SBR
    // decoder's own delay).
    let left = channel(&pcm, 2, 0);
    let mid = &left[RATE as usize / 2..RATE as usize * 3 / 2];
    let level = analyse::rms_dbfs(mid) - analyse::rms_dbfs(&channel(&src, 2, 0));
    eprintln!("he-aac: level {level:+.3} dB");
    assert!(level.abs() <= 0.5, "HE-AAC level {level:.3} dB");
    // Through the MP4 muxer and the reader: 48 kHz, the samples sent, AudioToolbox.
    let (r, pcm, _) = read(mp4(&enc, 2)).unwrap();
    assert_eq!(
        (r.info().sample_rate, r.backend().0),
        (RATE, "audiotoolbox")
    );
    assert_eq!(pcm.len(), src.len());
}

/// An `esds` body around `asc` (as `fin-container`'s tests write one).
fn esds(asc: &[u8]) -> Vec<u8> {
    let dsi = [&[0x05, asc.len() as u8][..], asc].concat();
    let mut dcd = vec![0x40, 0x15, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0];
    dcd.extend(dsi);
    let dcd = [&[0x04, dcd.len() as u8][..], &dcd].concat();
    let es = [&[0u8, 1, 0][..], &dcd, &[0x06, 1, 2]].concat();
    [&[0u8, 0, 0, 0, 0x03, es.len() as u8][..], &es].concat()
}

fn open_esds(asc: &[u8]) -> Result<Box<dyn AudioDecoder>, CoreError> {
    open_audio_decoder(
        &info(2),
        &AudioConfig::Record(CodecConfig::Aac { esds: esds(asc) }),
    )
}

#[test]
fn toolbox_corrupt_typed() {
    // A cut or empty configuration record.
    for asc in [&[0x11][..], &[]] {
        let e = open_esds(asc).err().expect("refused");
        assert_eq!(e.code, "MEDIA_CORRUPT", "{asc:?}");
    }
    // LC and explicit-SBR HE-AAC configurations open.
    assert!(open_esds(&[0x11, 0x90]).is_ok());
    assert!(open_esds(&[0x2B, 0x11, 0x88, 0x00]).is_ok());
    // Garbage and cut packets: typed, never a panic (some garbage may also decode).
    let enc = encode(&stereo_sine(1000.0, -6.0, 4800), 2, 192_000);
    let mut seed = 0x2545_f491_u32;
    let mut garbage: Vec<Vec<u8>> = (0..64)
        .map(|i| {
            (0..1 + i * 7)
                .map(|_| {
                    seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                    (seed >> 24) as u8
                })
                .collect()
        })
        .collect();
    let cut: Vec<Vec<u8>> = enc.packets[3..7]
        .iter()
        .map(|p| p.data[..p.data.len() / 2].to_vec())
        .collect();
    garbage.extend(cut.iter().cloned());
    garbage.push(Vec::new());
    let (mut failed, mut decoded) = (0, 0);
    for bad in &garbage {
        let mut d = decoder(&enc, 2);
        let r = d.send(bad, 0).and_then(|_| d.finish());
        match r {
            Err(e) => {
                failed += 1;
                assert_eq!(e.code, "DECODE_FAILED", "{bad:?}: {e:?}");
                assert_eq!(e.details["backend"], "audiotoolbox");
                assert!(
                    e.details["status"].is_i64(),
                    "the OSStatus as a number: {e:?}"
                );
            }
            Ok(()) => decoded += 1,
        }
    }
    eprintln!("garbage packets: {failed} failed typed, {decoded} decoded");
    // A cut file (Task 12's contract): a typed error, never a panic or a silent short read.
    let bytes = mp4(&enc, 2);
    for cut in (1..10)
        .map(|k| bytes.len() * k / 10)
        .chain([bytes.len() - 1])
    {
        let e = read(bytes[..cut].to_vec())
            .err()
            .unwrap_or_else(|| panic!("{cut} of {} bytes read without an error", bytes.len()));
        assert!(
            matches!(
                e.code.as_str(),
                "MEDIA_CORRUPT" | "DECODE_FAILED" | "UNSUPPORTED_CONTAINER"
            ),
            "{cut}: {e:?}"
        );
    }
}

#[test]
fn toolbox_encoder_refuses_what_it_cannot_encode() {
    for c in [
        AudioEncoderConfig {
            rate: 44_000,
            ..cfg(2, 192_000)
        },
        AudioEncoderConfig {
            rate: 96_000,
            ..cfg(2, 192_000)
        },
        cfg(0, 192_000),
        cfg(6, 384_000),
        cfg(2, 1_000),
        cfg(2, 2_000_000),
    ] {
        let e = open_audio_encoder(&c, EncodePurpose::Export)
            .err()
            .unwrap_or_else(|| panic!("refused: {c:?}"));
        assert_eq!(e.code, "CODEC_UNAVAILABLE", "{c:?}");
        assert_eq!(e.details["backend"], "audiotoolbox", "{c:?}");
    }
    let mut e = open_audio_encoder(&cfg(2, 192_000), EncodePurpose::Export).unwrap();
    assert_eq!(
        e.send(&[0.0, f32::NAN], 0).unwrap_err().code,
        "ENCODE_FAILED"
    );
    assert_eq!(e.send(&[0.0], 0).unwrap_err().code, "ENCODE_FAILED");
    // Nothing sent: a valid empty stream (Decision 22's sum holds).
    let enc = run(
        open_audio_encoder(&cfg(2, 192_000), EncodePurpose::Export).unwrap(),
        &[],
        2,
    );
    let (all, _, _) = decode_all(&enc, 2);
    assert_eq!(enc.len.valid, 0);
    assert_eq!(
        (all.len() / 2) as u64,
        enc.len.priming as u64 + enc.len.padding as u64
    );
}

#[test]
fn toolbox_class_os() {
    let b = audio_backend("audiotoolbox").expect("listed on macOS");
    assert_eq!(b.class, VendorClass::Os);
    assert_eq!(
        (b.decode, b.encode),
        (&[AudioCodec::Aac][..], &[AudioCodec::Aac][..])
    );
    assert!(
        audio_backend("vo-aacenc").is_none(),
        "no AAC code of ours on macOS"
    );
    let symphonia = audio_backend("symphonia").unwrap();
    assert!(!symphonia.decode.contains(&AudioCodec::Aac));
    // An OS encoder serves every purpose (Decision 10).
    for p in [
        EncodePurpose::Export,
        EncodePurpose::QaRender,
        EncodePurpose::Proxy,
        EncodePurpose::TestFixture,
    ] {
        let e = open_audio_encoder(&cfg(2, 192_000), p).unwrap();
        assert_eq!(e.backend().0, "audiotoolbox", "{p:?}");
    }
}

#[test]
fn caps_audio_rows_mac() {
    let r = probe::probe(&ProbeResult::software_only());
    let row = |profile: Option<AudioProfile>| {
        r.audio
            .iter()
            .find(|a| a.codec == AudioCodec::Aac && a.profile == profile)
            .unwrap_or_else(|| panic!("an AAC {profile:?} row"))
    };
    let names = |row: &fin_media::jobs::AudioCodecCaps, d: Direction| {
        row.backends
            .iter()
            .filter(|b| b.direction == d)
            .map(|b| (b.name.clone(), b.class, b.hw))
            .collect::<Vec<_>>()
    };
    let os = ("audiotoolbox".to_string(), VendorClass::Os, false);
    let lc = row(None);
    assert_eq!(
        (lc.decode, lc.encode),
        (CapLevel::Sw, CapLevel::Sw),
        "{lc:?}"
    );
    assert_eq!(names(lc, Direction::Decode), std::slice::from_ref(&os));
    assert_eq!(names(lc, Direction::Encode), std::slice::from_ref(&os));
    assert!(lc.guidance.is_empty(), "{lc:?}");
    let he = row(Some(AudioProfile::HeAac));
    assert_eq!(
        (he.decode, he.encode),
        (CapLevel::Sw, CapLevel::None),
        "{he:?}"
    );
    assert_eq!(names(he, Direction::Decode), [os]);
    assert!(
        he.guidance.is_empty(),
        "HE-AAC decodes; encoding it is not offered: {he:?}"
    );
}

/// A CAF of `enc` (the `esds` body less its version and flags as the cookie) with `table`.
fn caf_of(enc: &Encoded, channels: u16, table: PacketTable) -> Vec<u8> {
    let CodecConfig::Aac { esds } = &enc.config else {
        panic!("an esds record")
    };
    let packets: Vec<Vec<u8>> = enc.packets.iter().map(|p| p.data.clone()).collect();
    caf_aac(&packets, &esds[4..], RATE, channels, enc.frame_size, table)
}

/// The `pakt` an encode states (Decision 22's three counts).
fn table(enc: &Encoded) -> PacketTable {
    PacketTable {
        valid: enc.len.valid as i64,
        priming: enc.len.priming as i32,
        remainder: enc.len.padding as i32,
    }
}

/// Equal within 1e-6 (−120 dBFS): two AudioToolbox decoders of the same packets can differ in
/// the last bit of a float, by the stack alignment (mod 64) of the code that calls the converter
/// (one phase of four differs on macOS 27, also from C), so by call depth and the build; a
/// frame's shift is orders of magnitude more.
fn close(a: &[f32], b: &[f32]) -> bool {
    a.len() == b.len() && a.iter().zip(b).all(|(x, y)| (x - y).abs() <= 1e-6)
}

/// AAC in CAF decodes through AudioToolbox, trimmed by its `pakt`: exactly the samples sent,
/// what the same packets in MP4 read as (within [`close`]), at the encoder's level (stereo and
/// mono).
#[test]
fn toolbox_caf_aac_reads_like_mp4() {
    for (channels, bitrate) in [(2u16, 192_000), (1, 96_000)] {
        for n in [1usize, 1_023, 1_024, 1_025, 48_001] {
            let src = match channels {
                2 => stereo_sine(1000.0, -6.0, n),
                _ => channel(&stereo_sine(1000.0, -6.0, n), 2, 0),
            };
            let enc = encode(&src, channels, bitrate);
            let (r, pcm, layout) = read(caf_of(&enc, channels, table(&enc)))
                .unwrap_or_else(|e| panic!("{channels} ch, {n}: {e:?}"));
            assert_eq!(
                (r.info().codec, r.backend().0, r.decoder_class()),
                (AudioCodec::Aac, "audiotoolbox", VendorClass::Os)
            );
            assert_eq!(
                r.declared_frames(),
                Some(n as u64),
                "{n}: the stated length"
            );
            assert_eq!(layout.channels(), channels as usize);
            assert_eq!(
                pcm.len(),
                n * channels as usize,
                "{channels} ch, {n} frames"
            );
            let (_, mp4_pcm, mp4_layout) = read(mp4(&enc, channels)).unwrap();
            assert_eq!(layout, mp4_layout);
            assert!(close(&pcm, &mp4_pcm), "{channels} ch, {n}: as MP4 reads");
            if n == 48_001 {
                let level = analyse::rms_dbfs(&pcm) - analyse::rms_dbfs(&src);
                eprintln!("caf {channels} ch: level {level:+.3} dB");
                assert!(level.abs() <= 0.3, "{channels} ch: level {level:.3} dB");
            }
        }
    }
}

/// A `pakt` whose remainder does not add up is trimmed by its priming and valid frames alone
/// (the remainder is not trusted); priming and valid frames past the packets', a second table
/// (symphonia keeps the last) or one past the chunks `fin_container::caf` walks (symphonia's
/// counts unvalidated) is `MEDIA_CORRUPT` at open, never a shifted or short read.
#[test]
fn toolbox_caf_aac_inconsistent_table() {
    let enc = encode(&stereo_sine(440.0, -6.0, 10_000), 2, 192_000);
    let (all, _, _) = decode_all(&enc, 2);
    let total = (all.len() / 2) as u64;
    let priming = enc.len.priming as usize;
    for remainder in [enc.len.padding as i32 + 1, 0, -1] {
        let wrong = PacketTable {
            remainder,
            ..table(&enc)
        };
        let (r, pcm, _) = read(caf_of(&enc, 2, wrong)).unwrap();
        assert_eq!(r.info().priming, enc.len.priming, "{remainder}");
        assert_eq!(r.info().padding as u64, total - priming as u64 - 10_000);
        assert!(
            close(&pcm, &all[priming * 2..(priming + 10_000) * 2]),
            "{remainder}: trimmed by the priming, the stated length"
        );
    }
    let refused = |bytes: Vec<u8>, what: &str| {
        let e = read(bytes).expect_err(what);
        assert_eq!(e.code, "MEDIA_CORRUPT", "{what}: {e:?}");
    };
    for (valid, priming) in [
        (total as i64 + 1, 0),
        (total as i64 - priming as i64 + 1, priming),
    ] {
        let past = PacketTable {
            valid,
            priming: priming as i32,
            remainder: 0,
        };
        refused(caf_of(&enc, 2, past), "past the packets");
    }
    let bytes = caf_of(&enc, 2, table(&enc));
    // A second table, then one behind more chunks than the walk reads.
    let n = enc.packets.len() as i64;
    let mut second = n.to_be_bytes().to_vec();
    second.extend_from_slice(&(total as i64).to_be_bytes());
    second.extend_from_slice(&[0; 8]);
    second.extend(enc.packets.iter().flat_map(|_| [0x81, 0x00]));
    refused(
        insert_chunks(&bytes, b"data", &[(b"pakt", &second)]),
        "two tables",
    );
    let frees = vec![(b"free", &[][..]); 1100];
    refused(
        insert_chunks(&bytes, b"pakt", &frees),
        "a table past the walk",
    );
    // A cut file: typed, never a short read.
    for cut in [bytes.len() / 2, bytes.len() - 1] {
        let e = read(bytes[..cut].to_vec()).expect_err("cut");
        assert!(
            matches!(e.code.as_str(), "MEDIA_CORRUPT" | "DECODE_FAILED"),
            "{cut}: {e:?}"
        );
    }
}

/// `afconvert -f caff -d <format>` of `src` (written as a float WAV) in `dir`, or `None` when
/// afconvert cannot run here (`FIN_REQUIRE_PLATFORM_CODECS=1` fails then).
fn afconvert(dir: &std::path::Path, src: &[f32], channels: u16, format: &str) -> Option<Vec<u8>> {
    afconvert_to(dir, src, channels, None, &["-f", "caff", "-d", format])
}

/// A scratch dir under the temp dir, removed when dropped (also when a test panics).
struct Scratch(std::path::PathBuf);

impl Scratch {
    fn new(name: &str) -> Self {
        let dir = std::env::temp_dir().join(format!("{name}-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        Scratch(dir)
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// `afconvert <args>` of `src`, written as a float WAV with `mask` (the `dwChannelMask`, as
/// [`wav`] takes it).
fn afconvert_to(
    dir: &std::path::Path,
    src: &[f32],
    channels: u16,
    mask: Option<u32>,
    args: &[&str],
) -> Option<Vec<u8>> {
    let (wav_path, out_path) = (dir.join("src.wav"), dir.join("out"));
    std::fs::write(&wav_path, wav(src, channels, RATE, WavFormat::F32, mask)).unwrap();
    let status = std::process::Command::new("/usr/bin/afconvert")
        .args(args)
        .arg(&wav_path)
        .arg(&out_path)
        .status();
    if matches!(status, Ok(s) if s.success()) {
        return Some(std::fs::read(&out_path).unwrap());
    }
    assert!(
        std::env::var("FIN_REQUIRE_PLATFORM_CODECS").as_deref() != Ok("1"),
        "FIN_REQUIRE_PLATFORM_CODECS=1 but afconvert failed: {status:?}"
    );
    eprintln!("notice: afconvert is not usable here ({status:?}); skipped");
    None
}

/// CAFs from macOS's own `afconvert` (its `kuki`, `chan` and `pakt`): AAC-LC stereo and mono,
/// HE-AAC and HE-AAC v2 (their `desc` states the 24 kHz core, mono for v2; they are presented
/// as decoded, 48 kHz stereo). The source's frames at its level, and an impulse train decodes
/// with every impulse at its input sample: the priming is trimmed exactly (a sine could not
/// tell: 2,112 frames are whole periods of 1 kHz at 48 kHz).
#[test]
fn toolbox_caf_from_afconvert() {
    let scratch = Scratch::new("fin-caf-aac");
    let dir = &scratch.0;
    // (format, channels, frames, level tolerance in dB, impulse tolerance in samples)
    for (format, channels, n, db, at) in [
        ("aac", 2u16, 48_001usize, 0.3, 0usize),
        ("aac", 1, 30_000, 0.3, 0),
        ("aach", 2, 48_000, 0.5, 2),
        ("aacp", 2, 48_000, 0.5, 2),
    ] {
        let src = match channels {
            2 => stereo_sine(1000.0, -6.0, n),
            _ => channel(&stereo_sine(1000.0, -6.0, n), 2, 0),
        };
        let Some(bytes) = afconvert(dir, &src, channels, format) else {
            break;
        };
        let (r, pcm, layout) = read(bytes).unwrap_or_else(|e| panic!("{format}: {e:?}"));
        let frames = pcm.len() / channels as usize;
        eprintln!(
            "afconvert {format} {channels} ch: {frames} frames of {n}, {:?}",
            r.info()
        );
        assert_eq!(
            (r.info().sample_rate, layout.channels()),
            (RATE, channels as usize),
            "{format}"
        );
        assert_eq!(frames, n, "{format} {channels} ch: the source's frames");
        // The level away from the ends (the SBR decoder's own transient).
        let (a, b) = (
            channel(&src, channels as usize, 0),
            channel(&pcm, channels as usize, 0),
        );
        let mid = n / 4..n * 3 / 4;
        let level = analyse::rms_dbfs(&b[mid.clone()]) - analyse::rms_dbfs(&a[mid]);
        eprintln!("afconvert {format}: level {level:+.3} dB");
        assert!(
            level.abs() <= db,
            "{format} {channels} ch: level {level:.3} dB"
        );
        let impulses: Vec<f32> = (0..n)
            .flat_map(|i| {
                let v = if i % 4_800 == 2_000 { 0.5 } else { 0.0 };
                vec![v; channels as usize]
            })
            .collect();
        let bytes = afconvert(dir, &impulses, channels, format).unwrap();
        let (_, pcm, _) = read(bytes).unwrap();
        let left = channel(&pcm, channels as usize, 0);
        for (w, win) in left.as_chunks::<4_800>().0.iter().enumerate() {
            let peak = (0..win.len())
                .max_by(|&a, &b| win[a].abs().total_cmp(&win[b].abs()))
                .unwrap();
            assert!(
                peak.abs_diff(2_000) <= at,
                "{format}: impulse {w} at {peak}"
            );
        }
    }
}

/// Which of `tones` is strongest in `x` (its index), and by how many dB over the next.
fn strongest(x: &[f32], tones: &[f64]) -> (usize, f64) {
    let mut db: Vec<(usize, f64)> = tones
        .iter()
        .map(|&hz| analyse::goertzel_db(x, hz, RATE))
        .enumerate()
        .collect();
    db.sort_by(|a, b| b.1.total_cmp(&a.1));
    (db[0].0, db[0].1 - db[1].1)
}

/// A tone a channel at −12 dBFS, `n` frames, interleaved.
fn tones(hz: &[f64], n: usize) -> Vec<f32> {
    let chans: Vec<Vec<f32>> = hz
        .iter()
        .map(|&f| {
            let mut s = signals::sine(f, -12.0, n as f64 / RATE as f64 + 1.0, RATE);
            s.truncate(n);
            s
        })
        .collect();
    interleave(&chans)
}

/// Integer frequencies (whole periods in the one-second window [`strongest`] reads); the
/// fourth, the WAVE masks' LFE, below AAC's LFE band.
const HZ: [f64; 8] = [500.0, 700.0, 1100.0, 60.0, 1700.0, 2300.0, 2900.0, 3700.0];

/// Multichannel AAC from `afconvert`, in CAF and MP4: a distinct tone a channel, positioned by
/// the source WAV's `dwChannelMask` (side surrounds, which Core Audio and
/// [`ChannelLayout::wave_mask`] both call `Ls`/`Rs`), encoded to the layout `-l` names. Each
/// decoded channel carries the tone of the position its layout names, in AudioToolbox's
/// output order (5.1 `C L R Ls Rs LFE`, 7.1 `C L R Ls Rs Lb Rb LFE`), and the reader presents
/// the source's frames.
#[test]
fn toolbox_multichannel_order_from_afconvert() {
    use ChannelPos::*;
    let scratch = Scratch::new("fin-aac-order");
    let dir = &scratch.0;
    let n = 2 * RATE as usize;
    for (mask, channels, tag, want) in [
        (0x60F, 6usize, "MPEG_5_1_D", vec![C, L, R, Ls, Rs, Lfe]),
        (0x63F, 8, "AAC_7_1_B", vec![C, L, R, Ls, Rs, Lb, Rb, Lfe]),
    ] {
        let named = ChannelLayout::wave_mask(mask, channels);
        let hz = &HZ[..channels];
        for file in ["caff", "m4af"] {
            let src = tones(hz, n);
            let args = ["-f", file, "-d", "aac", "-l", tag];
            let Some(bytes) = afconvert_to(dir, &src, channels as u16, Some(mask), &args) else {
                return;
            };
            let (r, pcm, layout) = read(bytes).unwrap_or_else(|e| panic!("{file}: {e:?}"));
            assert_eq!(r.backend().0, "audiotoolbox");
            assert_eq!(pcm.len(), n * channels, "{file}: the source's frames");
            let carries: Vec<ChannelPos> = (0..channels)
                .map(|c| {
                    let x = channel(&pcm, channels, c);
                    let (k, margin) = strongest(&x[n / 4..n / 4 + RATE as usize], hz);
                    eprintln!(
                        "{file} {channels} ch: channel {c} carries {:?} by {margin:.1} dB",
                        named.0[k]
                    );
                    assert!(margin >= 20.0, "{file} channel {c}: {margin:.1} dB");
                    named.0[k]
                })
                .collect();
            eprintln!("afconvert {file} {channels} ch: layout {:?}", layout.0);
            assert_eq!(
                layout.0, carries,
                "{file}: the layout names what each channel carries"
            );
            assert_eq!(layout.0, want, "{file}: AudioToolbox's order");
        }
    }
}

/// HE-AAC v2 (parametric stereo over a mono core) from `afconvert`, in CAF and MP4: a different
/// tone a side comes back on its own side, decoded at 48 kHz as `L R`, the source's frames.
#[test]
fn toolbox_he_aac_v2_keeps_its_sides() {
    use ChannelPos::*;
    let scratch = Scratch::new("fin-aac-ps");
    let dir = &scratch.0;
    let (n, hz) = (2 * RATE as usize, [500.0, 3000.0]);
    for file in ["caff", "m4af"] {
        let Some(bytes) = afconvert_to(dir, &tones(&hz, n), 2, None, &["-f", file, "-d", "aacp"])
        else {
            return;
        };
        if file == "caff" {
            // The CAF `desc` (the first chunk) states the AAC core: 24 kHz mono for v2, so
            // the stereo below is parametric, not HE-AAC v1's coded stereo.
            assert_eq!(&bytes[8..12], b"desc");
            let rate = f64::from_be_bytes(bytes[20..28].try_into().unwrap());
            let channels = u32::from_be_bytes(bytes[44..48].try_into().unwrap());
            assert_eq!(
                (&bytes[28..32], rate, channels),
                (&b"aac "[..], 24_000.0, 1)
            );
        }
        let (r, pcm, layout) = read(bytes).unwrap_or_else(|e| panic!("{file}: {e:?}"));
        assert_eq!(
            (r.info().sample_rate, r.backend().0),
            (RATE, "audiotoolbox")
        );
        assert_eq!(layout.0, [L, R], "{file}");
        assert_eq!(pcm.len(), n * 2, "{file}: the source's frames");
        for c in 0..2 {
            let x = channel(&pcm, 2, c);
            let (k, margin) = strongest(&x[n / 4..n / 4 + RATE as usize], &hz);
            eprintln!(
                "aacp {file}: channel {c} carries {} Hz by {margin:.1} dB",
                hz[k]
            );
            assert_eq!(k, c, "{file}: channel {c} carries the other side");
            assert!(margin >= 10.0, "{file} channel {c}: {margin:.1} dB");
        }
    }
}
