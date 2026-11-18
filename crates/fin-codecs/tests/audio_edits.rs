//! `AudioReader` under MP4 audio edit lists (readiness audit MEDIAIO-1): an initial empty edit
//! is silence before the first audible sample (so delayed audio no longer plays early), an edit
//! list of several edits is presented run by run with silence in its gaps, and what cannot be
//! read forward (an edit that repeats or reorders the media) is refused, typed.

use std::io::Cursor;

use fin_audio::testing::signals;
use fin_codecs::{AudioEncoderConfig, AudioLimits, AudioReader, open_audio_encoder};
use fin_container::mux::knobs::TrackKnobs;
use fin_container::{AudioTrackConfig, Mp4Writer};
use fin_media::AudioCodec;
use fin_media::backend::EncodePurpose;

const RATE: u32 = 48_000;

/// One second of a mono 440 Hz tone as Opus: the MP4 track config and its packets.
fn encoded() -> (AudioTrackConfig, Vec<fin_codecs::EncodedPacket>, u32, u32) {
    let pcm = signals::sine(440.0, -6.0, 1.0, RATE);
    let cfg = AudioEncoderConfig {
        codec: AudioCodec::Opus,
        rate: RATE,
        channels: 1,
        bitrate: 64_000,
    };
    let mut e = open_audio_encoder(&cfg, EncodePurpose::Proxy).unwrap();
    let mut packets = Vec::new();
    e.send(&pcm, 0).unwrap();
    while let Some(p) = e.receive().unwrap() {
        packets.push(p);
    }
    let len = e.finish().unwrap();
    while let Some(p) = e.receive().unwrap() {
        packets.push(p);
    }
    let track = AudioTrackConfig {
        config: e.config(),
        sample_rate: RATE,
        channels: 1,
        priming: len.priming,
        presented: Some(len.valid),
    };
    (track, packets, len.priming, e.frame_size())
}

/// The tone in an audio-only MP4 (movie timescale 48,000) with the edit list `edits`
/// (`(movie ticks, media time)`, `None` an empty edit), or the muxer's own with `None`.
fn mp4(edits: Option<Vec<(u64, Option<u64>)>>) -> Vec<u8> {
    let (track, packets, _, frame) = encoded();
    let mut w = Mp4Writer::new(Cursor::new(Vec::new()), Default::default()).unwrap();
    let a = w.add_audio(track).unwrap();
    if let Some(edits) = edits {
        w.set_knobs(
            a,
            TrackKnobs {
                edits: Some(edits),
                ..Default::default()
            },
        );
    }
    for p in &packets {
        w.write(a, &p.data, p.pts, p.dts, frame, true).unwrap();
    }
    w.finish().unwrap().into_inner()
}

/// Every frame the reader gives (mono), checking the chunks are numbered contiguously.
fn decode(bytes: Vec<u8>) -> Result<Vec<f32>, fin_core::CoreError> {
    let mut r = AudioReader::open(Cursor::new(bytes), &AudioLimits::default())?;
    let declared = r.declared_frames();
    let mut pcm = Vec::new();
    while let Some(c) = r.next()? {
        assert_eq!(
            c.pts,
            pcm.len() as i64,
            "chunks are contiguous from frame 0"
        );
        pcm.extend_from_slice(&c.interleaved);
    }
    assert_eq!(
        declared,
        Some(pcm.len() as u64),
        "the declared length is what is read"
    );
    Ok(pcm)
}

fn bits(pcm: &[f32]) -> Vec<u32> {
    pcm.iter().map(|s| s.to_bits()).collect()
}

/// A 0.5 s empty edit: 24,000 frames of silence, then exactly what the track holds without it.
#[test]
fn initial_empty_edit_pads_silence() {
    let (_, _, priming, _) = encoded();
    let plain = decode(mp4(None)).unwrap();
    assert_eq!(plain.len(), RATE as usize, "the tone's own length");
    let edits = vec![(24_000, None), (RATE as u64, Some(priming as u64))];
    let delayed = decode(mp4(Some(edits))).unwrap();
    assert_eq!(delayed.len(), 24_000 + plain.len());
    assert!(delayed[..24_000].iter().all(|&s| s.to_bits() == 0));
    assert_eq!(bits(&delayed[24_000..]), bits(&plain));
}

/// Two runs with a gap: the first 1,000 frames, 500 of silence, then frames 5,000..7,000.
#[test]
fn multi_edit_lists_are_presented_run_by_run() {
    let (_, _, priming, _) = encoded();
    let plain = decode(mp4(None)).unwrap();
    let p = priming as u64;
    let edits = vec![(1000, Some(p)), (500, None), (2000, Some(p + 5000))];
    let got = decode(mp4(Some(edits))).unwrap();
    let mut want = plain[..1000].to_vec();
    want.extend(std::iter::repeat_n(0.0, 500));
    want.extend_from_slice(&plain[5000..7000]);
    assert_eq!(bits(&got), bits(&want));
}

/// Edits that go back in the media would need a second decode: `UNSUPPORTED_CONTAINER`.
#[test]
fn repeated_media_is_refused() {
    let (_, _, priming, _) = encoded();
    let p = priming as u64;
    for edits in [
        vec![(1000, Some(p)), (1000, Some(p))],
        vec![(1000, Some(p + 5000)), (1000, Some(p))],
    ] {
        let e = decode(mp4(Some(edits.clone()))).unwrap_err();
        assert_eq!(
            (e.code.as_str(), &e.details["reason"]),
            ("UNSUPPORTED_CONTAINER", &"audioEditOrder".into()),
            "{edits:?}: {e:?}"
        );
    }
}

/// A hostile empty edit (25 h) is refused from the declared length at open, before any
/// silence is made.
#[test]
fn a_huge_empty_edit_is_a_limit() {
    let (_, _, priming, _) = encoded();
    let edits = vec![
        (RATE as u64 * 3600 * 25, None),
        (1000, Some(priming as u64)),
    ];
    let e = decode(mp4(Some(edits))).unwrap_err();
    assert_eq!(e.code, "MEDIA_LIMIT", "{e:?}");
}

/// Review of 0479509c (finding 1): a final empty edit is silence after the media, and an edit
/// list of one empty edit is that much silence, never a zero-length track.
#[test]
fn trailing_and_empty_only_edits_pad_silence() {
    let (_, _, priming, _) = encoded();
    let plain = decode(mp4(None)).unwrap();
    let edits = vec![(RATE as u64, Some(priming as u64)), (24_000, None)];
    let got = decode(mp4(Some(edits))).unwrap();
    assert_eq!(got.len(), plain.len() + 24_000);
    assert_eq!(bits(&got[..plain.len()]), bits(&plain));
    assert!(got[plain.len()..].iter().all(|&s| s.to_bits() == 0));
    let got = decode(mp4(Some(vec![(24_000, None)]))).unwrap();
    assert_eq!(got.len(), 24_000);
    assert!(got.iter().all(|&s| s.to_bits() == 0));
}
