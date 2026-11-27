//! `DecodedSource` and `CachedSource` (6C plan Task 18): the streamed feed, random reads through
//! `PcmSource`, and a `pcm48` entry's chunks read back equal to the decode.
// Fixtures are written and opened by path (`clippy-allow.json`).
#![allow(clippy::disallowed_methods)]

use super::*;
use fin_codecs::audio::testing::wav::{WavFormat, wav};
use fin_media::cache::{CacheKey, EntryFile, KeyInput, META_FILE};
use fin_media::jobs::{CHUNK_BYTES, chunk_name, pcm_key_input};

/// A stereo (or mono) 16-bit WAV of `frames` frames at `rate`, two different tones.
fn wav_file(dir: &Path, frames: usize, rate: u32, channels: u16) -> PathBuf {
    // The checked open refuses a link at any segment (a temporary directory's `/var`).
    let dir = &std::fs::canonicalize(dir).unwrap();
    let mut pcm = Vec::with_capacity(frames * channels as usize);
    for i in 0..frames {
        let t = i as f64 / rate as f64;
        pcm.push((0.5 * (2.0 * std::f64::consts::PI * 440.0 * t).sin()) as f32);
        if channels == 2 {
            pcm.push((0.25 * (2.0 * std::f64::consts::PI * 1000.0 * t).sin()) as f32);
        }
    }
    let path = dir.join("tone.wav");
    std::fs::write(&path, wav(&pcm, channels, rate, WavFormat::Pcm16, None)).unwrap();
    path
}

fn open(path: &Path, recipe: PcmRecipe) -> DecodedSource {
    DecodedSource::open(fin_shm::checked_open(path, u64::MAX).unwrap(), recipe).unwrap()
}

fn stream(mut s: DecodedSource) -> Vec<f32> {
    let mut all = Vec::new();
    while let Some(b) = s.next_interleaved().unwrap() {
        assert!(!b.is_empty());
        all.extend(b);
    }
    all
}

/// `c` as interleaved samples.
fn interleave(c: &Canonical) -> Vec<f32> {
    match c {
        Canonical::Mono(m) => m.clone(),
        Canonical::Stereo(s) => s.l.iter().zip(&s.r).flat_map(|(l, r)| [*l, *r]).collect(),
    }
}

/// Writes `samples` as a PCM entry of `input` into `dir` (what `media.pcm` writes).
fn write_entry(dir: &Path, input: &KeyInput, samples: &[f32]) {
    let mut files = Vec::new();
    for (i, chunk) in samples.chunks(CHUNK_BYTES as usize / 4).enumerate() {
        let bytes: Vec<u8> = chunk.iter().flat_map(|s| s.to_le_bytes()).collect();
        std::fs::write(dir.join(chunk_name(i)), &bytes).unwrap();
        files.push(EntryFile {
            name: chunk_name(i),
            bytes: bytes.len() as u64,
            blake3: blake3::hash(&bytes).to_hex().to_string(),
        });
    }
    let meta = EntryMeta {
        key: CacheKey::compute(input).to_string(),
        fingerprint: input.fingerprint.clone(),
        recipe: input.recipe.clone(),
        recipe_version: input.recipe_version,
        params: input.params.clone(),
        render_version: input.render_version,
        decoder_class: input.decoder_class,
        encoder: None,
        files,
        media: None,
        tone_mapped: None,
        created_at: 0,
    };
    std::fs::write(dir.join(META_FILE), serde_json::to_vec(&meta).unwrap()).unwrap();
}

/// 8C Task 16 design decision 1: `CachedSource` reads through fin-media's one checked reader
/// (`PcmReader`), the one fin-node's `copyPcmRange` uses: the same meta, the same samples, the
/// same refusals.
#[test]
fn cached_source_reads_through_the_shared_reader() {
    let tmp = tempfile::tempdir().unwrap();
    let entry = std::fs::canonicalize(tmp.path()).unwrap().join("entry");
    std::fs::create_dir(&entry).unwrap();
    let input = pcm_key_input(
        "fp",
        PcmRecipe::Pcm16m,
        PcmLayout::Mono,
        VendorClass::Software,
    );
    let per = PcmLayout::Mono.chunk_frames() as usize;
    let samples: Vec<f32> = (0..per + 500).map(|i| (i % 977) as f32 / 977.0).collect();
    write_entry(&entry, &input, &samples);
    let key = CacheKey::compute(&input).to_string();
    let dir = entry.clone();
    let mut shared = PcmReader::open(
        move |name: &str, cap| fin_shm::read_checked(&dir.join(name), cap),
        &key,
    )
    .unwrap();
    let mut cached = CachedSource::open(&entry, &key).unwrap();
    assert_eq!(cached.meta(), shared.meta());
    assert_eq!(cached.entry(), shared.entry());
    let mut want = Vec::new();
    shared
        .read_range(per as u64 - 100, 300, |s| {
            want.extend_from_slice(s);
            Ok(())
        })
        .unwrap();
    let mut got = Canonical::Mono(Vec::new());
    cached.read(per as i64 - 100, 300, &mut got).unwrap();
    assert_eq!(got, Canonical::Mono(want));
    // A chunk that is not its digest: the shared reader's refusal, naming the chunk.
    let mut bytes = std::fs::read(entry.join(chunk_name(1))).unwrap();
    bytes[0] ^= 1;
    std::fs::write(entry.join(chunk_name(1)), bytes).unwrap();
    let mut c = CachedSource::open(&entry, &key).unwrap();
    let e = c.read(per as i64, 1, &mut got).unwrap_err();
    assert_eq!(
        (e.code.as_str(), e.details["file"].as_str()),
        ("PLAN_MISMATCH", Some(chunk_name(1).as_str()))
    );
}

#[test]
fn decoded_stream_is_the_resampled_canonical_feed() {
    let tmp = tempfile::tempdir().unwrap();
    // 44.1 kHz: the resampler runs; the length is exactly resampled_len.
    let path = wav_file(tmp.path(), 30_000, 44_100, 2);
    let s = open(&path, PcmRecipe::Pcm48);
    assert_eq!(
        (s.feed_layout(), s.backend()),
        (PcmLayout::Stereo, "symphonia")
    );
    assert_eq!(
        s.expected_frames(),
        Some(fin_audio::resampled_len(30_000, 44_100, 48_000))
    );
    let all = stream(s);
    assert_eq!(
        all.len() as u64,
        2 * fin_audio::resampled_len(30_000, 44_100, 48_000)
    );
    // The 16 kHz feed is mono and folded.
    let m = stream(open(&path, PcmRecipe::Pcm16m));
    assert_eq!(
        m.len() as u64,
        fin_audio::resampled_len(30_000, 44_100, 16_000)
    );
}

#[test]
fn pcm_source_reads_equal_the_stream() {
    let tmp = tempfile::tempdir().unwrap();
    let path = wav_file(tmp.path(), 20_000, 44_100, 2);
    let all = stream(open(&path, PcmRecipe::Pcm48));
    let mut s = open(&path, PcmRecipe::Pcm48);
    assert_eq!(PcmSource::layout(&s), SourceLayout::Stereo);
    let mut c = Canonical::Mono(Vec::new());
    // From before the start to past the end, in uneven blocks: zeros outside.
    let mut got = Vec::new();
    let mut at = -500i64;
    while at < all.len() as i64 / 2 + 700 {
        s.read(at, 777, &mut c).unwrap();
        got.extend(interleave(&c));
        at += 777;
    }
    let mut want = vec![0.0f32; 1000];
    want.extend(&all);
    want.resize(got.len(), 0.0);
    assert_eq!(got, want);
    // A read before what the source still holds is refused, never wrong samples.
    assert_eq!(s.read(0, 10, &mut c).unwrap_err().code, "INTERNAL");
}

#[test]
fn mono_source_keeps_one_channel() {
    let tmp = tempfile::tempdir().unwrap();
    let path = wav_file(tmp.path(), 4_800, 48_000, 1);
    let mut s = open(&path, PcmRecipe::Pcm48);
    assert_eq!(s.feed_layout(), PcmLayout::Mono);
    let mut c = Canonical::Stereo(Stereo::default());
    s.read(0, 4_800, &mut c).unwrap();
    // Identity rate, one channel: the decoded samples themselves, never upmixed.
    let Canonical::Mono(m) = c else {
        panic!("not mono")
    };
    assert_eq!(m.len(), 4_800);
    assert!(
        (m[100] - (0.5 * (2.0 * std::f64::consts::PI * 440.0 * 100.0 / 48_000.0).sin()) as f32)
            .abs()
            < 1e-4
    );
}

#[test]
fn cached_entry_reads_equal_the_decode() {
    let tmp = tempfile::tempdir().unwrap();
    // 25 s at 48 kHz stereo: two chunks (1,048,576 frames, then 151,424).
    let path = wav_file(tmp.path(), 1_200_000, 48_000, 2);
    let all = stream(open(&path, PcmRecipe::Pcm48));
    let entry = std::fs::canonicalize(tmp.path()).unwrap().join("entry");
    std::fs::create_dir(&entry).unwrap();
    let input = pcm_key_input(
        "fp",
        PcmRecipe::Pcm48,
        PcmLayout::Stereo,
        VendorClass::Software,
    );
    write_entry(&entry, &input, &all);
    let key = CacheKey::compute(&input).to_string();
    let mut cached = CachedSource::open(&entry, &key).unwrap();
    assert_eq!(cached.entry().frames, 1_200_000);
    assert_eq!(cached.entry().chunks.len(), 2);
    let mut decoded = open(&path, PcmRecipe::Pcm48);
    let (mut a, mut b) = (Canonical::Mono(Vec::new()), Canonical::Mono(Vec::new()));
    // Across the chunk boundary and past the end.
    for at in [-10i64, 1_048_500, 1_199_990] {
        cached.read(at, 200, &mut a).unwrap();
        decoded.read(at, 200, &mut b).unwrap();
        assert_eq!(a, b, "at {at}");
    }
    // Another key, or a chunk that is not its digest, is refused.
    let other = CacheKey::compute(&pcm_key_input(
        "fp2",
        PcmRecipe::Pcm48,
        PcmLayout::Stereo,
        VendorClass::Software,
    ));
    assert_eq!(
        CachedSource::open(&entry, other.as_str())
            .err()
            .unwrap()
            .code,
        "PLAN_MISMATCH"
    );
    let mut bytes = std::fs::read(entry.join(chunk_name(1))).unwrap();
    bytes[0] ^= 1;
    std::fs::write(entry.join(chunk_name(1)), bytes).unwrap();
    let mut c = CachedSource::open(&entry, &key).unwrap();
    assert_eq!(
        c.read(1_100_000, 10, &mut a).unwrap_err().code,
        "PLAN_MISMATCH"
    );
}

#[test]
fn a_read_far_into_the_source_holds_only_about_a_block() {
    // 20 s at 48 kHz: a read at 18 s decodes the 18 s before it but keeps none of them, and frames
    // behind a read are released, not just dropped from view (6C Task 21 review B1).
    let tmp = tempfile::tempdir().unwrap();
    let path = wav_file(tmp.path(), 20 * 48_000, 48_000, 2);
    let want = stream(open(&path, PcmRecipe::Pcm48));
    let mut s = open(&path, PcmRecipe::Pcm48);
    let mut out = Canonical::Mono(Vec::new());
    s.read(18 * 48_000, 1_000, &mut out).unwrap();
    let at = 2 * 18 * 48_000;
    assert_eq!(interleave(&out), want[at..at + 2_000]);
    assert!(
        s.held_capacity() <= 96_000,
        "{} frames held",
        s.held_capacity()
    );
    // Forward reads keep the bound.
    for k in 1..50 {
        s.read(18 * 48_000 + k * 1_000, 1_000, &mut out).unwrap();
        assert!(
            s.held_capacity() <= 96_000,
            "{} frames held",
            s.held_capacity()
        );
    }
}

/// One second of a mono 440 Hz tone as Opus in an audio-only MP4, with the edit list `edits`
/// (`(movie ticks at 48 kHz, media time)`) in place of the muxer's own when given.
fn opus_mp4(dir: &Path, name: &str, edits: Option<Vec<(u64, Option<u64>)>>) -> (PathBuf, u64) {
    opus_mp4_of(dir, name, edits, 1.0)
}

/// [`opus_mp4`] of `secs` seconds (a decoder pool's fixture: listen tests).
pub(crate) fn opus_mp4_of(
    dir: &Path,
    name: &str,
    edits: Option<Vec<(u64, Option<u64>)>>,
    secs: f64,
) -> (PathBuf, u64) {
    use fin_codecs::{AudioEncoderConfig, open_audio_encoder};
    let dir = &std::fs::canonicalize(dir).unwrap();
    let pcm = fin_audio::testing::signals::sine(440.0, -6.0, secs, 48_000);
    let cfg = AudioEncoderConfig {
        codec: fin_media::AudioCodec::Opus,
        rate: 48_000,
        channels: 1,
        bitrate: 64_000,
    };
    let mut e = open_audio_encoder(&cfg, fin_media::backend::EncodePurpose::Proxy).unwrap();
    let mut packets = Vec::new();
    e.send(&pcm, 0).unwrap();
    while let Some(p) = e.receive().unwrap() {
        packets.push(p);
    }
    let len = e.finish().unwrap();
    while let Some(p) = e.receive().unwrap() {
        packets.push(p);
    }
    let mut w = fin_container::Mp4Writer::new(std::io::Cursor::new(Vec::new()), Default::default())
        .unwrap();
    let a = w
        .add_audio(fin_container::AudioTrackConfig {
            config: e.config(),
            sample_rate: 48_000,
            channels: 1,
            priming: len.priming,
            presented: Some(len.valid),
        })
        .unwrap();
    if let Some(edits) = edits {
        let knobs = fin_container::mux::knobs::TrackKnobs {
            edits: Some(edits),
            ..Default::default()
        };
        w.set_knobs(a, knobs);
    }
    for p in &packets {
        w.write(a, &p.data, p.pts, p.dts, e.frame_size(), true)
            .unwrap();
    }
    let path = dir.join(name);
    std::fs::write(&path, w.finish().unwrap().into_inner()).unwrap();
    (path, len.priming as u64)
}

/// MEDIAIO-1: audio after a 0.5 s empty edit reaches the mixer 0.5 s in (24,000 frames of
/// silence, then the audio), as the video beside it does; it played 0.5 s early before.
#[test]
fn an_initial_empty_edit_delays_the_feed() {
    let tmp = tempfile::tempdir().unwrap();
    let (plain, priming) = opus_mp4(tmp.path(), "plain.mp4", None);
    let edits = vec![(24_000, None), (48_000, Some(priming))];
    let (delayed, _) = opus_mp4(tmp.path(), "delayed.mp4", Some(edits));
    let plain = stream(open(&plain, PcmRecipe::Pcm48));
    let s = open(&delayed, PcmRecipe::Pcm48);
    assert_eq!(s.info().start, 24_000);
    assert_eq!(s.expected_frames(), Some(72_000));
    let all = stream(s);
    assert_eq!(all.len(), 24_000 + plain.len());
    assert!(all[..24_000].iter().all(|&x| x == 0.0));
    assert_eq!(&all[24_000..], &plain[..]);
    // The mixer's reads see the same: silence up to 0.5 s, the tone's first frames after.
    let mut s = open(&delayed, PcmRecipe::Pcm48);
    let mut c = Canonical::Stereo(Stereo::default());
    s.read(23_990, 20, &mut c).unwrap();
    let got = interleave(&c);
    assert!(got[..10].iter().all(|&x| x == 0.0));
    assert_eq!(&got[10..], &plain[..10]);
}

/// A replayed `pcm48` entry changed after the bind (#675): its directory, or one above it,
/// swapped for a link to the same entry is refused, never followed, both by a new open and by a
/// chunk read of an entry opened before the swap.
#[cfg(unix)]
#[test]
fn a_replayed_entry_swapped_for_a_link_is_not_followed() {
    use fin_media::jobs::InputName;
    use std::os::unix::fs::symlink;
    let input = pcm_key_input(
        "fp",
        PcmRecipe::Pcm48,
        PcmLayout::Mono,
        VendorClass::Software,
    );
    let key = CacheKey::compute(&input).to_string();
    let name = InputName::cache(&key).unwrap();
    for swapped in [
        format!("inputs/cache/{}", super::super::bound::hex(&key)),
        "inputs".into(),
    ] {
        let tmp = tempfile::tempdir().unwrap();
        let root = std::fs::canonicalize(tmp.path()).unwrap();
        let entry = root
            .join("inputs/cache")
            .join(super::super::bound::hex(&key));
        std::fs::create_dir_all(&entry).unwrap();
        write_entry(&entry, &input, &[0.25; 64]);
        let inputs = super::super::bound::Inputs::replayed(std::slice::from_ref(&name), &root);
        let dir = inputs.dir(&name).expect("bound").path().to_path_buf();
        let mut held = CachedSource::open(&dir, &key).unwrap();
        let moved = root.join("moved");
        std::fs::rename(root.join(&swapped), &moved).unwrap();
        symlink(&moved, root.join(&swapped)).unwrap();
        assert!(CachedSource::open(&dir, &key).is_err(), "{swapped}");
        let mut out = Canonical::Mono(Vec::new());
        assert!(held.read(0, 8, &mut out).is_err(), "{swapped}");
    }
}

/// #788: a source opened from another's share reads through its own handle with the first
/// one's sample table (one allocation), from its own position, and decodes exactly what a
/// source opened afresh decodes, while the first one reads elsewhere.
#[test]
fn a_shared_source_holds_the_first_ones_table_and_decodes_the_same() {
    let tmp = tempfile::tempdir().unwrap();
    let (path, _) = opus_mp4_of(tmp.path(), "a.mp4", None, 6.0);
    let file = || fin_shm::checked_open(&path, u64::MAX).unwrap();
    let mut first = open(&path, PcmRecipe::Pcm48);
    let share = first.share();
    let mut shared = DecodedSource::open_shared(file(), PcmRecipe::Pcm48, &share).unwrap();
    let mut again = DecodedSource::open_shared(file(), PcmRecipe::Pcm48, &share).unwrap();
    assert!(shared.share().same_table(&share));
    assert!(again.share().same_table(&first.share()));
    // A source opened afresh parses its own table.
    let mut fresh = open(&path, PcmRecipe::Pcm48);
    assert!(!fresh.share().same_table(&share));
    assert_eq!(shared.info(), fresh.info());
    assert_eq!(shared.expected_frames(), fresh.expected_frames());
    let read = |s: &mut DecodedSource, at: i64| {
        let mut out = Canonical::Mono(Vec::new());
        s.read(at, 4_800, &mut out).unwrap();
        match out {
            Canonical::Mono(v) => v,
            Canonical::Stereo(_) => unreachable!("a mono source"),
        }
    };
    // The first source reads ahead of the others, then on; each keeps its own position.
    let ahead = read(&mut first, 4 * 48_000);
    for at in [0, 48_000, 2 * 48_000 + 100, 5 * 48_000] {
        let want = read(&mut fresh, at);
        assert!(want.iter().any(|v| *v != 0.0), "{at}: audio, not silence");
        assert_eq!(read(&mut shared, at), want, "{at}");
    }
    assert_eq!(read(&mut again, 4 * 48_000), ahead);
    assert_eq!(read(&mut first, 5 * 48_000), read(&mut again, 5 * 48_000));
}

/// #788, through an edit list: 0.5 s of silence, then 3 s of the media from 1 s past its
/// priming. Shared sources read out of order (one skips ahead first, another starts in the empty
/// edit) and decode exactly what a source opened afresh streams in order.
#[test]
fn shared_sources_through_an_edit_list_read_out_of_order_as_a_fresh_one_streams() {
    let tmp = tempfile::tempdir().unwrap();
    let (plain, priming) = opus_mp4_of(tmp.path(), "plain.mp4", None, 6.0);
    let edits = vec![(24_000, None), (3 * 48_000, Some(priming + 48_000))];
    let (path, _) = opus_mp4_of(tmp.path(), "edited.mp4", Some(edits), 6.0);
    let file = || fin_shm::checked_open(&path, u64::MAX).unwrap();
    let first = open(&path, PcmRecipe::Pcm48);
    assert_eq!(first.info().start, 24_000);
    let share = first.share();
    let mut ahead = DecodedSource::open_shared(file(), PcmRecipe::Pcm48, &share).unwrap();
    let mut from_start = DecodedSource::open_shared(file(), PcmRecipe::Pcm48, &share).unwrap();
    assert!(ahead.share().same_table(&from_start.share()));
    let all = stream(open(&path, PcmRecipe::Pcm48));
    assert_eq!(all.len(), 24_000 + 3 * 48_000);
    // The edit presents the media from 1 s on: what the plain file has 1 s in.
    let plain = stream(open(&plain, PcmRecipe::Pcm48));
    assert_eq!(all[24_000..24_000 + 4_800], plain[48_000..48_000 + 4_800]);
    let read = |s: &mut DecodedSource, at: i64, n: usize| {
        let mut out = Canonical::Mono(Vec::new());
        s.read(at, n, &mut out).unwrap();
        let Canonical::Mono(v) = out else {
            unreachable!("a mono source")
        };
        v
    };
    let want = |at: usize, n: usize| all[at..at + n].to_vec();
    assert_eq!(read(&mut ahead, 150_000, 10_000), want(150_000, 10_000));
    assert_eq!(read(&mut from_start, 0, 30_000), want(0, 30_000));
    assert!(want(0, 24_000).iter().all(|v| *v == 0.0), "the empty edit");
    assert_eq!(read(&mut ahead, 160_000, 8_000), want(160_000, 8_000));
    assert_eq!(read(&mut from_start, 100_000, 4_000), want(100_000, 4_000));
}
