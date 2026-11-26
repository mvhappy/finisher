//! Audio decode through `AudioReader` (6C plan Task 12): symphonia's containers and codecs at
//! the source's own rate and channel layout, never resampled or downmixed. Fixtures are written
//! at test time by `fin_codecs::audio::testing`; MP3, Vorbis and ALAC audio, which nothing in the
//! tree encodes, come from `FIN_MEDIA_FIXTURES` and are skipped with a notice without it.

use std::io::Cursor;

use fin_audio::testing::{analyse, signals};
use fin_codecs::audio::testing::{aiff, caf, flac, mp3, ogg, quantised, wav};
use fin_codecs::{AudioLimits, AudioReader};
use fin_media::AudioCodec;
use fin_media::audio_layout::{ChannelLayout, ChannelPos};
use fin_media::backend::VendorClass;

/// Every frame of `bytes`: the reader, its samples (interleaved) and the layout of the chunks.
fn decode(bytes: Vec<u8>) -> Result<(AudioReader, Vec<f32>, ChannelLayout), fin_core::CoreError> {
    decode_with(bytes, &AudioLimits::default())
}

fn decode_with(
    bytes: Vec<u8>,
    limits: &AudioLimits,
) -> Result<(AudioReader, Vec<f32>, ChannelLayout), fin_core::CoreError> {
    let mut r = AudioReader::open(Cursor::new(bytes), limits)?;
    let mut pcm = Vec::new();
    let mut layout = ChannelLayout::default();
    let mut next_pts = 0i64;
    while let Some(chunk) = r.next()? {
        assert_eq!(chunk.rate, r.info().sample_rate);
        assert_eq!(chunk.pts, next_pts, "chunks are contiguous from sample 0");
        assert_eq!(chunk.interleaved.len() % chunk.layout.channels(), 0);
        next_pts += (chunk.interleaved.len() / chunk.layout.channels()) as i64;
        layout = chunk.layout;
        pcm.extend_from_slice(&chunk.interleaved);
    }
    Ok((r, pcm, layout))
}

/// A stereo test signal: a 997 Hz sine at −6 dBFS left, a 440 Hz sine at −12 dBFS right.
fn stereo(secs: f64, rate: u32) -> Vec<f32> {
    let l = signals::sine(997.0, -6.0, secs, rate);
    let r = signals::sine(440.0, -12.0, secs, rate);
    l.iter().zip(&r).flat_map(|(&a, &b)| [a, b]).collect()
}

fn bits_eq(a: &[f32], b: &[f32]) -> bool {
    a.len() == b.len() && a.iter().zip(b).all(|(x, y)| x.to_bits() == y.to_bits())
}

#[test]
fn wav_pcm16_24_32f_bit_exact() {
    let src = stereo(0.5, 48_000);
    for (format, want) in [
        (wav::WavFormat::Pcm16, quantised(&src, 16)),
        (wav::WavFormat::Pcm24, quantised(&src, 24)),
        (wav::WavFormat::F32, src.clone()),
    ] {
        let (r, pcm, layout) = decode(wav::wav(&src, 2, 48_000, format, None)).unwrap();
        assert_eq!(r.info().codec, AudioCodec::Pcm, "{format:?}");
        assert_eq!(layout, ChannelLayout(vec![ChannelPos::L, ChannelPos::R]));
        assert!(bits_eq(&pcm, &want), "{format:?} decoded bit-exactly");
    }
}

#[test]
fn aiff_and_caf_lpcm_bit_exact() {
    let src = stereo(0.25, 48_000);
    for bits in [16u16, 24] {
        let (r, pcm, _) = decode(aiff::aiff(&src, 2, 48_000, bits)).unwrap();
        assert_eq!(r.info().codec, AudioCodec::Pcm);
        assert!(bits_eq(&pcm, &quantised(&src, bits as u32)), "AIFF {bits}");
    }
    for (format, want) in [
        (caf::CafFormat::I16Be, quantised(&src, 16)),
        (caf::CafFormat::F32Le, src.clone()),
    ] {
        let (r, pcm, _) = decode(caf::caf(&src, 2, 48_000, format)).unwrap();
        assert_eq!(r.info().codec, AudioCodec::Pcm);
        assert!(bits_eq(&pcm, &want), "CAF {format:?}");
    }
}

#[test]
fn flac_verbatim_bit_exact() {
    let src = stereo(0.3, 44_100);
    for bits in [16u32, 24] {
        // 4,096-frame blocks; 13,230 frames end on a short block.
        let (r, pcm, _) = decode(flac::flac(&src, 2, 44_100, bits, 4096)).unwrap();
        assert_eq!(r.info().codec, AudioCodec::Flac);
        assert_eq!(r.info().sample_rate, 44_100);
        assert!(bits_eq(&pcm, &quantised(&src, bits)), "FLAC {bits}");
    }
}

#[test]
fn wav_layout_from_mask() {
    let frames = 4_800;
    let src: Vec<f32> = (0..frames * 6)
        .map(|i| ((i % 6) as f32 - 2.5) / 8.0)
        .collect();
    let (r, pcm, layout) = decode(wav::wav(
        &src,
        6,
        48_000,
        wav::WavFormat::Pcm16,
        Some(0x60F),
    ))
    .unwrap();
    use ChannelPos::*;
    assert_eq!(layout, ChannelLayout(vec![L, R, C, Lfe, Ls, Rs]));
    assert_eq!(r.info().channels, 6);
    // The decoder's own order: nothing is reordered or downmixed.
    assert!(bits_eq(&pcm, &quantised(&src, 16)));
    // Without a mask, the WAVE default for the count (Decision 3), not symphonia's guess.
    let (_, _, quad) = decode(wav::wav(
        &src[..4 * 100],
        4,
        48_000,
        wav::WavFormat::Pcm16,
        None,
    ))
    .unwrap();
    assert_eq!(quad, ChannelLayout::wave_default(4));
    let (_, _, zero) = decode(wav::wav(&src, 6, 48_000, wav::WavFormat::Pcm16, Some(0))).unwrap();
    assert_eq!(zero, ChannelLayout::wave_default(6));
}

#[test]
fn wav_44100_native_rate() {
    let src = signals::sine(1_000.0, -3.0, 1.0, 44_100);
    let (r, pcm, _) = decode(wav::wav(&src, 1, 44_100, wav::WavFormat::Pcm16, None)).unwrap();
    assert_eq!(r.info().sample_rate, 44_100);
    assert_eq!(pcm.len(), 44_100, "frames exact at the source rate");
    assert_eq!(r.declared_frames(), Some(44_100));
}

#[test]
fn mono_wav_reports_mono() {
    let src = signals::sine(1_000.0, -3.0, 0.1, 48_000);
    let (r, pcm, layout) = decode(wav::wav(&src, 1, 48_000, wav::WavFormat::F32, None)).unwrap();
    assert_eq!(r.info().channels, 1);
    assert_eq!(layout, ChannelLayout(vec![ChannelPos::C]));
    assert!(bits_eq(&pcm, &src));
    let canonical = fin_audio::channels::canonical(&pcm, &layout).unwrap();
    assert!(matches!(canonical, fin_audio::channels::Canonical::Mono(_)));
}

#[test]
fn vorbis_codec_mapped() {
    let (r, pcm, layout) = decode(ogg::vorbis_silence(2, 48_000, 40)).unwrap();
    assert_eq!(r.info().codec, AudioCodec::Vorbis);
    assert_eq!(r.info().sample_rate, 48_000);
    assert_eq!(layout, ChannelLayout(vec![ChannelPos::L, ChannelPos::R]));
    assert_eq!(pcm.len(), 39 * 128 * 2);
    assert!(pcm.iter().all(|&x| x == 0.0));
}

#[test]
fn truncated_files_typed() {
    let src = stereo(0.2, 48_000);
    let files = [
        (
            "wav16",
            wav::wav(&src, 2, 48_000, wav::WavFormat::Pcm16, None),
        ),
        (
            "wav24",
            wav::wav(&src, 2, 48_000, wav::WavFormat::Pcm24, Some(0x3)),
        ),
        (
            "wavf32",
            wav::wav(&src, 2, 48_000, wav::WavFormat::F32, None),
        ),
        ("aiff", aiff::aiff(&src, 2, 48_000, 16)),
        ("caf", caf::caf(&src, 2, 48_000, caf::CafFormat::I16Be)),
        ("flac", flac::flac(&src, 2, 48_000, 16, 1152)),
        ("ogg", ogg::vorbis_silence(2, 48_000, 60)),
    ];
    for (name, bytes) in files {
        let len = bytes.len();
        // Inside the headers, then across the payload.
        let cuts = [
            4,
            12,
            24,
            40,
            64,
            100,
            len / 4,
            len / 2,
            3 * len / 4,
            len - 1,
        ];
        for cut in cuts {
            let got = std::panic::catch_unwind(|| decode(bytes[..cut].to_vec()).map(|_| ()))
                .unwrap_or_else(|_| panic!("{name} cut at {cut} panicked"));
            let e = got.expect_err(&format!("{name} cut at {cut} of {len} is an error"));
            assert!(
                e.code == "MEDIA_CORRUPT" || e.code == "DECODE_FAILED",
                "{name} cut at {cut}: {} {}",
                e.code,
                e.message
            );
        }
        // The whole file decodes.
        decode(bytes).unwrap_or_else(|e| panic!("{name}: {e:?}"));
    }
}

#[test]
fn corrupt_bytes_never_panic() {
    let src = stereo(0.1, 48_000);
    let files = [
        (
            "wav",
            wav::wav(&src, 2, 48_000, wav::WavFormat::Pcm24, Some(0x3)),
        ),
        ("aiff", aiff::aiff(&src, 2, 48_000, 24)),
        ("caf", caf::caf(&src, 2, 48_000, caf::CafFormat::F32Le)),
        ("flac", flac::flac(&src, 2, 48_000, 24, 576)),
        ("ogg", ogg::vorbis_silence(2, 48_000, 30)),
    ];
    let typed = [
        "MEDIA_CORRUPT",
        "DECODE_FAILED",
        "CODEC_UNAVAILABLE",
        "MEDIA_LIMIT",
        "UNSUPPORTED_CONTAINER",
    ];
    for (name, bytes) in files {
        for k in 0..40 {
            let mut b = bytes.clone();
            // Hit the headers densely, then the payload.
            let at = if k < 20 {
                k * 3
            } else {
                (b.len() - 1) * (k - 20) / 20
            };
            b[at] ^= 0xA5;
            let got = std::panic::catch_unwind(|| decode(b).map(|_| ()))
                .unwrap_or_else(|_| panic!("{name} with byte {at} flipped panicked"));
            if let Err(e) = got {
                assert!(typed.contains(&e.code.as_str()), "{name} byte {at}: {e:?}");
            }
        }
    }
}

#[test]
fn decoder_class_is_software() {
    let src = stereo(0.05, 48_000);
    let r = AudioReader::open(
        Cursor::new(wav::wav(&src, 2, 48_000, wav::WavFormat::Pcm16, None)),
        &AudioLimits::default(),
    )
    .unwrap();
    assert_eq!(r.decoder_class(), VendorClass::Software);
    assert_eq!(r.backend().0, "symphonia");
}

#[test]
fn reads_are_bounded() {
    // 9 channels and 768 kHz are past the reader's bounds: MEDIA_LIMIT before decoding.
    let nine = vec![0.0f32; 9 * 16];
    let e = decode(wav::wav(&nine, 9, 48_000, wav::WavFormat::Pcm16, None)).unwrap_err();
    assert_eq!(e.code, "MEDIA_LIMIT", "{e:?}");
    let e = decode(wav::wav(
        &[0.0; 16],
        1,
        768_000,
        wav::WavFormat::Pcm16,
        None,
    ))
    .unwrap_err();
    assert_eq!(e.code, "MEDIA_LIMIT", "{e:?}");
    // A declared length past 24 h (a FLAC STREAMINFO saying 25 h at 8 kHz).
    let mut f = flac::flac(&[0.0; 64], 1, 8_000, 16, 64);
    let info = flac::streaminfo(1, 8_000, 16, 64, 25 * 3600 * 8_000);
    f[8..42].copy_from_slice(&info);
    let e = decode(f).unwrap_err();
    assert_eq!(e.code, "MEDIA_LIMIT", "{e:?}");
}

#[test]
fn not_audio_is_unsupported() {
    let e = decode(b"definitely not a media file".to_vec()).unwrap_err();
    assert_eq!(e.code, "UNSUPPORTED_CONTAINER", "{e:?}");
}

/// One fixture-cache row: `<FIN_MEDIA_FIXTURES>/audio/<file>` with `frames` (at the source rate)
/// and `rmsDbfs` (over all channels) recorded in `audio/manifest.json`.
#[test]
fn mp3_vorbis_alac_from_fixture_cache() {
    let Some(dir) = std::env::var_os("FIN_MEDIA_FIXTURES") else {
        if std::env::var("FIN_REQUIRE_MEDIA").as_deref() == Ok("1") {
            panic!("FIN_REQUIRE_MEDIA=1 but FIN_MEDIA_FIXTURES is not set");
        }
        eprintln!("notice: FIN_MEDIA_FIXTURES is not set; MP3, Vorbis and ALAC decode skipped");
        return;
    };
    let dir = std::path::PathBuf::from(dir).join("audio");
    let manifest: serde_json::Value =
        serde_json::from_slice(&std::fs::read(dir.join("manifest.json")).expect("manifest.json"))
            .expect("manifest.json is JSON");
    // (file, codec, one codec frame in samples)
    for (file, codec, frame) in [
        ("mp3.mp3", AudioCodec::Mp3, 1_152u64),
        ("vorbis.ogg", AudioCodec::Vorbis, 2_048),
        ("alac.caf", AudioCodec::Alac, 4_096),
    ] {
        let row = &manifest[file];
        let (r, pcm, layout) =
            decode(std::fs::read(dir.join(file)).unwrap_or_else(|e| panic!("{file}: {e}")))
                .unwrap_or_else(|e| panic!("{file}: {e:?}"));
        assert_eq!(r.info().codec, codec, "{file}");
        let frames = (pcm.len() / layout.channels()) as u64;
        let want = row["frames"].as_u64().expect("frames");
        assert!(
            frames.abs_diff(want) <= frame,
            "{file}: {frames} frames, recorded {want}"
        );
        let rms = analyse::rms_dbfs(&pcm);
        let want = row["rmsDbfs"].as_f64().expect("rmsDbfs");
        assert!(
            (rms - want).abs() <= 0.5,
            "{file}: {rms:.2} dBFS, recorded {want:.2}"
        );
    }
}

/// An MP4 with one audio track of `config`, 10 packets of 1,152 samples.
fn mp4_audio(config: fin_container::CodecConfig, priming: u32) -> Vec<u8> {
    let mut w = fin_container::Mp4Writer::new(Cursor::new(Vec::new()), Default::default()).unwrap();
    let t = w
        .add_audio(fin_container::AudioTrackConfig {
            config,
            sample_rate: 48_000,
            channels: 2,
            priming,
            presented: None,
        })
        .unwrap();
    for i in 0..10i64 {
        w.write(t, &[0x55; 200], i * 1152, i * 1152, 1152, true)
            .unwrap();
    }
    w.finish().unwrap().into_inner()
}

#[test]
fn mp4_audio_routes_by_codec() {
    use fin_container::CodecConfig;
    // Opus goes to libopus (Task 13; its round trips are `audio_opus.rs`): these packets are
    // not Opus, so the decode fails typed. AAC's routing is `audio_proxy_routing.rs`.
    let dops = vec![0, 2, 0x01, 0x38, 0, 0, 0xBB, 0x80, 0, 0, 0];
    let e = decode(mp4_audio(CodecConfig::Opus { dops }, 312)).unwrap_err();
    assert_eq!(
        (e.code.as_str(), &e.details["backend"]),
        ("DECODE_FAILED", &"libopus".into())
    );
    // ALAC in MP4 needs its `alac` box, which the demuxer does not hand out.
    let e = decode(mp4_audio(CodecConfig::Other { fourcc: *b"alac" }, 0)).unwrap_err();
    assert_eq!(
        (e.code.as_str(), &e.details["reason"]),
        ("CODEC_UNAVAILABLE", &"config".into())
    );
    // MP3 in MP4 opens symphonia's decoder from the track's rate and channels; these packets
    // are not MPEG audio, so the decode fails typed.
    let mut r = AudioReader::open(
        Cursor::new(mp4_audio(CodecConfig::Other { fourcc: *b".mp3" }, 0)),
        &AudioLimits::default(),
    )
    .unwrap();
    assert_eq!(
        (r.info().codec, r.backend().0),
        (AudioCodec::Mp3, "symphonia")
    );
    loop {
        match r.next() {
            Ok(Some(_)) => {}
            Ok(None) => break,
            Err(e) => {
                assert!(
                    ["DECODE_FAILED", "MEDIA_CORRUPT"].contains(&e.code.as_str()),
                    "{e:?}"
                );
                break;
            }
        }
    }
}

/// An MP4 of 12 silent stereo MP3 frames, priming 1.
fn mp4_mp3() -> Vec<u8> {
    mp4_mp3_with(12, 1)
}

/// An MP4 of `packets` silent stereo MP3 frames at 48 kHz with `priming`.
fn mp4_mp3_with(packets: i64, priming: u32) -> Vec<u8> {
    let mut w = fin_container::Mp4Writer::new(Cursor::new(Vec::new()), Default::default()).unwrap();
    let t = w
        .add_audio(fin_container::AudioTrackConfig {
            config: fin_container::CodecConfig::Other { fourcc: *b".mp3" },
            sample_rate: 48_000,
            channels: 2,
            priming,
            presented: None,
        })
        .unwrap();
    for i in 0..packets {
        let n = mp3::FRAME_SAMPLES as i64;
        w.write(t, &mp3::frame(2), i * n, i * n, n as u32, true)
            .unwrap();
    }
    w.finish().unwrap().into_inner()
}

#[test]
fn mp4_hostile_padding_is_corrupt() {
    let bytes = mp4_mp3();
    let (r, pcm, _) = decode(bytes.clone()).unwrap();
    assert_eq!(r.info().codec, AudioCodec::Mp3);
    assert_eq!(pcm.len() / 2, 12 * 1152 - 1, "priming 1 trimmed");
    // Every `stts` delta set to u32::MAX: the edit list then leaves almost all of it as padding,
    // which must not be held in memory (nor pass the decode budget).
    let at = bytes.windows(4).position(|w| w == b"stts").expect("stts");
    let mut bad = bytes.clone();
    let entries = u32::from_be_bytes(bad[at + 8..at + 12].try_into().unwrap()) as usize;
    for e in 0..entries {
        let d = at + 12 + e * 8 + 4;
        bad[d..d + 4].copy_from_slice(&u32::MAX.to_be_bytes());
    }
    let e = decode(bad).unwrap_err();
    assert!(
        ["MEDIA_CORRUPT", "MEDIA_LIMIT"].contains(&e.code.as_str()),
        "{e:?}"
    );
}

#[test]
fn wav_layout_after_a_large_chunk() {
    let src = vec![0.25f32; 4 * 64];
    let plain = wav::wav(&src, 4, 48_000, wav::WavFormat::Pcm16, None);
    let (_, _, layout) = decode(wav::with_junk(&plain, 70_000, 70_000)).unwrap();
    assert_eq!(
        layout,
        ChannelLayout::wave_default(4),
        "fmt after 70,000 bytes of JUNK"
    );
    // A chunk claiming more bytes than the file has, before `fmt `, is corrupt.
    let e = decode(wav::with_junk(&plain, 16, u32::MAX - 1)).unwrap_err();
    assert_eq!(e.code, "MEDIA_CORRUPT", "{e:?}");
}

#[test]
fn mp3_xing_length_is_exact() {
    let full = mp3::mp3(1, 40, true);
    let (r, pcm, _) = decode(full.clone()).unwrap();
    assert_eq!(r.info().codec, AudioCodec::Mp3);
    assert_eq!(
        r.declared_frames(),
        Some(pcm.len() as u64),
        "the Xing count is met"
    );
    // One byte short of the stated frames: corrupt, not short.
    let e = decode(full[..full.len() - 1].to_vec()).unwrap_err();
    assert_eq!(e.code, "MEDIA_CORRUPT", "{e:?}");
    // Without a Xing tag the length is an estimate: a cut file still decodes what is there.
    let plain = mp3::mp3(1, 40, false);
    decode(plain[..plain.len() - 1].to_vec()).unwrap();
}

#[test]
fn mp3_untagged_vbr_decodes_every_frame() {
    // Without a Xing/Info or VBRI frame symphonia guesses the length from the first frames'
    // bitrate: here 40 % of the file (a 320 kb/s start) and three times it (a 64 kb/s
    // start). Neither guess cuts the audio or is stated as the length.
    for (runs, frames) in [([(320, 20), (64, 60)], 80u64), ([(64, 20), (320, 20)], 40)] {
        let (r, pcm, _) = decode(mp3::vbr(2, &runs)).unwrap();
        assert_eq!(r.info().codec, AudioCodec::Mp3);
        assert_eq!(
            pcm.len() as u64 / 2,
            frames * mp3::FRAME_SAMPLES,
            "{runs:?}"
        );
        assert_eq!(
            r.declared_frames(),
            None,
            "{runs:?}: an estimate is no stated length"
        );
    }
}

#[test]
fn mp3_lame_tag_after_junk_keeps_its_length() {
    // symphonia re-syncs past junk after the ID3v2 tag and still reads the Xing and LAME tags:
    // the stated length holds and the encoder padding stays trimmed.
    for junk in [&[0u8][..], &[0x12, 0x34, 0x56]] {
        let mut file = mp3::id3(16);
        file.extend_from_slice(junk);
        file.extend_from_slice(&mp3::xing_lame(2, 40, 576, 1000));
        file.extend_from_slice(&mp3::mp3(2, 40, false));
        let (r, pcm, _) = decode(file).unwrap();
        let want = 40 * mp3::FRAME_SAMPLES - 576 - 1000;
        assert_eq!(pcm.len() as u64 / 2, want, "{junk:?}");
        assert_eq!(r.declared_frames(), Some(want), "{junk:?}");
    }
}

/// The offset of box type `kind` (its four-character code) in `b`.
fn find(b: &[u8], kind: &[u8; 4]) -> usize {
    b.windows(4)
        .position(|w| w == kind)
        .unwrap_or_else(|| panic!("{kind:?}"))
}

fn be32(b: &[u8], at: usize) -> u32 {
    u32::from_be_bytes(b[at..at + 4].try_into().unwrap())
}

fn put32(b: &mut [u8], at: usize, v: u32) {
    b[at..at + 4].copy_from_slice(&v.to_be_bytes());
}

/// The timescale field of the `mvhd`/`mdhd` whose type is at `at` (version 0 or 1).
fn timescale_at(b: &[u8], at: usize) -> usize {
    if b[at + 4] == 1 { at + 24 } else { at + 16 }
}

/// The `elst` (type at `at`) first entry's segment duration and media time: (offset, width).
fn elst_fields(b: &[u8], at: usize) -> ((usize, usize), (usize, usize)) {
    if b[at + 4] == 1 {
        ((at + 12, 8), (at + 20, 8))
    } else {
        ((at + 12, 4), (at + 16, 4))
    }
}

fn put(b: &mut [u8], (at, width): (usize, usize), v: u64) {
    b[at..at + width].copy_from_slice(&v.to_be_bytes()[8 - width..]);
}

#[test]
fn priming_does_not_widen_the_decode_budget() {
    // 100 packets (2.4 s at 48 kHz), 100,000 of them priming: 15,200 presented frames fit a
    // 1 s limit, but 2.4 s would be decoded. The budget is on what is decoded.
    let limits = AudioLimits {
        max_seconds: 1,
        ..AudioLimits::default()
    };
    let e = decode_with(mp4_mp3_with(100, 100_000), &limits).unwrap_err();
    assert_eq!(e.code, "MEDIA_LIMIT", "{e:?}");
}

#[test]
fn mp4_totals_in_samples_not_ticks() {
    // Media timescale 1,000 beside a 48 kHz sample entry: 24 ticks a packet, priming 10 ticks
    // (480 samples). The total is 12 × 1,152 samples, not 288.
    let mut b = mp4_mp3();
    let m = find(&b, b"mdhd");
    let ts = timescale_at(&b, m);
    put32(&mut b, ts, 1_000);
    let st = find(&b, b"stts");
    for e in 0..be32(&b, st + 8) as usize {
        put32(&mut b, st + 12 + e * 8 + 4, 24);
    }
    let el = find(&b, b"elst");
    let (_, media) = elst_fields(&b, el);
    put(&mut b, media, 10);
    let (r, pcm, _) = decode(b).unwrap();
    assert_eq!(r.info().priming, 480);
    assert_eq!(Some((pcm.len() / 2) as u64), r.declared_frames());
}

#[test]
fn shortened_edit_presents_exactly() {
    // 417 packets (10.008 s); the edit presents 5 s: decoded exactly 240,000 frames.
    let mut b = mp4_mp3_with(417, 1);
    let mv = find(&b, b"mvhd");
    let movie = be32(&b, timescale_at(&b, mv)) as u64;
    let el = find(&b, b"elst");
    let (segment, _) = elst_fields(&b, el);
    put(&mut b, segment, movie * 5);
    let (r, pcm, _) = decode(b).unwrap();
    assert_eq!(r.declared_frames(), Some(240_000));
    assert_eq!(pcm.len() / 2, 240_000);
}

#[test]
fn mp3_xing_after_several_id3_tags() {
    let mut full = Vec::new();
    for _ in 0..2 {
        full.extend_from_slice(&[0x49, 0x44, 0x33, 0x04, 0, 0, 0, 0, 0, 0]);
    }
    full.extend_from_slice(&mp3::mp3(1, 40, true));
    let (r, pcm, _) = decode(full.clone()).unwrap();
    assert_eq!(r.declared_frames(), Some(pcm.len() as u64));
    let e = decode(full[..full.len() - 1].to_vec()).unwrap_err();
    assert_eq!(e.code, "MEDIA_CORRUPT", "{e:?}");
}

/// 6C Task 17 review: what the reader decodes for MP3s without a stated length, the lengths
/// `fin-probe`'s `probe_mp3_without_xing_scans` and `probe_mp3_unaccepted_tags_count_frames`
/// report for the same constructions (the probe must present what decodes).
#[test]
fn mp3_lengths_the_probe_reports() {
    let frames = |file: Vec<u8>| decode(file).unwrap().1.len() as u64 / 2;
    let n = mp3::FRAME_SAMPLES;
    // Untagged VBR behind two ID3v2 tags, an ID3v1 tag after.
    let mut vbr = mp3::id3(100);
    vbr.extend(mp3::id3(7));
    vbr.extend(mp3::vbr(2, &[(128, 40), (320, 7), (32, 33)]));
    vbr.extend(b"TAG");
    vbr.extend([0u8; 125]);
    assert_eq!(frames(vbr), 80 * n);
    // A version 2 VBRI frame is no tag: it decodes as audio.
    let mut vbri = mp3::frame(2);
    vbri[36..40].copy_from_slice(b"VBRI");
    vbri[40..42].copy_from_slice(&[0, 2]);
    vbri[50..54].copy_from_slice(&1_000u32.to_be_bytes());
    vbri.extend(mp3::mp3(2, 30, false));
    assert_eq!(frames(vbri), 31 * n);
    // A Xing frame without a count is consumed as a tag.
    let mut xing = mp3::xing(2, 1_000, 0);
    xing[36 + 7] &= !1;
    xing.extend(mp3::mp3(2, 30, false));
    assert_eq!(frames(xing), 30 * n);
    // A LAME tag without a count: its delay is still trimmed.
    // Flags: bytes only; the frame-count field is removed, so the bytes field and the LAME
    // extension follow the flags directly (as symphonia reads them).
    let mut lame = mp3::xing_lame(2, 1_000, 576, 1000);
    let frame_len = lame.len();
    lame[40..44].copy_from_slice(&2u32.to_be_bytes());
    lame.drain(44..48);
    lame.resize(frame_len, 0);
    lame.extend(mp3::mp3(2, 30, false));
    assert_eq!(frames(lame), 30 * n - 576);
    // A FLAC whose STREAMINFO states 0 samples decodes its frames (`probe_flac_unknown_length`).
    let pcm: Vec<f32> = (0..20_000)
        .map(|i| (0.4 * (i as f64 * 0.01).sin()) as f32)
        .collect();
    let mut f = flac::flac(&pcm, 2, 48_000, 16, 4096);
    f[21] &= 0xF0;
    f[22..26].fill(0);
    assert_eq!(frames(f), 10_000);
    // Junk between frames is skipped; the frames after it decode.
    for junk in [&[0u8][..], &[0x12, 0x34, 0x56]] {
        let mut gap = mp3::mp3(2, 10, false);
        gap.extend_from_slice(junk);
        gap.extend(mp3::mp3(2, 5, false));
        assert_eq!(frames(gap), 15 * n, "{junk:?}");
    }
}
