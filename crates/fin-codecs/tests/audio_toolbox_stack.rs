//! AudioToolbox's AAC decode is the same wherever it is called from (#1114). Its decoder rounds
//! differently when the converter is called at one 64-byte phase of the caller's stack: on an
//! iPhone clip, 631,833 of 752,000 samples moved by at most 1.5e-8. An export's two mixing
//! passes call it from different stack depths, so the passes differed (`INTERNAL
//! {reason: mixDiffers}`). Here one stream is decoded from frames padded in 16-byte steps,
//! covering every phase twice over, and every decode must be bit-identical.
#![cfg(target_os = "macos")]

use std::hint::black_box;

use fin_audio::testing::signals;
use fin_codecs::{
    AudioConfig, AudioEncoderConfig, EncodedPacket, open_audio_decoder, open_audio_encoder,
};
use fin_container::CodecConfig;
use fin_media::backend::EncodePurpose;
use fin_media::{AudioCodec, AudioTrackInfo};

const RATE: u32 = 48_000;

/// Three seconds of stereo noise and a sweep through AudioToolbox's own AAC-LC encoder.
fn stream() -> (Vec<EncodedPacket>, CodecConfig) {
    let cfg = AudioEncoderConfig {
        codec: AudioCodec::Aac,
        rate: RATE,
        channels: 2,
        bitrate: 192_000,
    };
    let mut e = open_audio_encoder(&cfg, EncodePurpose::Export).expect("AudioToolbox AAC-LC");
    assert_eq!(e.backend().0, "audiotoolbox");
    let noise = signals::noise(7, 3.0, RATE);
    let sweep = signals::sweep(40.0, 16_000.0, 3.0, RATE);
    let pcm: Vec<f32> = noise
        .iter()
        .zip(&sweep)
        .flat_map(|(n, s)| [0.3 * n + 0.3 * s, 0.4 * s - 0.2 * n])
        .collect();
    let mut packets = Vec::new();
    for piece in pcm.chunks(2 * 1024) {
        e.send(piece, 0).unwrap();
        while let Some(p) = e.receive().unwrap() {
            packets.push(p);
        }
    }
    e.finish().unwrap();
    while let Some(p) = e.receive().unwrap() {
        packets.push(p);
    }
    (packets, e.config())
}

/// Every sample the AudioToolbox decoder gives for `packets`.
#[inline(never)]
fn decode(packets: &[EncodedPacket], config: &CodecConfig) -> Vec<f32> {
    let info = AudioTrackInfo {
        codec: AudioCodec::Aac,
        fourcc: "mp4a".into(),
        sample_rate: RATE,
        channels: 2,
        priming: 0,
        padding: 0,
        start: 0,
    };
    let mut d = open_audio_decoder(&info, &AudioConfig::Record(config.clone())).unwrap();
    assert_eq!(d.backend().0, "audiotoolbox");
    let mut pcm = Vec::new();
    for p in packets {
        d.send(&p.data, p.pts).unwrap();
        while let Some(a) = d.receive().unwrap() {
            pcm.extend(a.interleaved);
        }
    }
    d.finish().unwrap();
    while let Some(a) = d.receive().unwrap() {
        pcm.extend(a.interleaved);
    }
    pcm
}

type Decode = fn(&[EncodedPacket], &CodecConfig) -> Vec<f32>;

/// [`decode`] from a frame `$n` bytes deeper.
macro_rules! deeper {
    ($name:ident, $n:expr) => {
        #[inline(never)]
        fn $name(packets: &[EncodedPacket], config: &CodecConfig) -> Vec<f32> {
            let pad = black_box([0u8; $n]);
            let pcm = decode(packets, config);
            black_box(&pad);
            pcm
        }
    };
}
deeper!(d16, 16);
deeper!(d32, 32);
deeper!(d48, 48);
deeper!(d64, 64);
deeper!(d80, 80);
deeper!(d96, 96);
deeper!(d112, 112);
deeper!(d128, 128);

#[test]
fn toolbox_aac_decode_is_the_same_at_every_stack_depth() {
    let (packets, config) = stream();
    let want = decode(&packets, &config);
    assert!(
        want.len() >= 2 * 3 * RATE as usize,
        "{} samples",
        want.len()
    );
    let depths: [(usize, Decode); 8] = [
        (16, d16),
        (32, d32),
        (48, d48),
        (64, d64),
        (80, d80),
        (96, d96),
        (112, d112),
        (128, d128),
    ];
    for (n, f) in depths {
        let got = f(&packets, &config);
        let differ = got
            .iter()
            .zip(&want)
            .filter(|(a, b)| a.to_bits() != b.to_bits())
            .count();
        assert!(
            got.len() == want.len() && differ == 0,
            "{n} bytes deeper: {differ} of {} samples differ",
            want.len()
        );
    }
}
