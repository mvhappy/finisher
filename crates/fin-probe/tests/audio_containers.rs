//! Audio-only containers (6C plan Task 17, Decision 14): AIFF, CAF, FLAC, Ogg (Vorbis, Opus) and
//! MP3 probe as media with their rate, channels and duration, through symphonia's format
//! readers; truncated files fail typed; `PROBE_VERSION` moved on. Every fixture is written at
//! test time (`fin_probe::fixtures::audio`); the MP3 rows of the local fixture cache
//! (`FIN_MEDIA_FIXTURES`) skip with a notice without it (`FIN_REQUIRE_MEDIA=1` fails them).

use std::path::{Path, PathBuf};

use fin_core::{AssetKind, Rational};
use fin_probe::fixtures::audio::caf::{CafFormat, PacketTable, caf, caf_aac, insert_chunks};
use fin_probe::fixtures::audio::{aiff::aiff, flac::flac, mp3, ogg};
use fin_probe::{PROBE_VERSION, Probe, probe};

fn sine(frames: usize, channels: u16) -> Vec<f32> {
    (0..frames * channels as usize)
        .map(|i| (0.4 * (i as f64 * 0.01).sin()) as f32)
        .collect()
}

fn write(dir: &Path, name: &str, bytes: &[u8]) -> PathBuf {
    let p = dir.join(name);
    std::fs::write(&p, bytes).unwrap();
    p
}

fn media(p: &Probe, rate: u32, channels: u16, frames: i64) {
    assert_eq!(p.kind, AssetKind::Media);
    let a = p.audio.as_ref().expect("an audio track");
    assert_eq!((a.sample_rate, a.channels), (rate, channels));
    assert!(p.video.is_none() && p.media.is_none());
    // Within one sample of what was written.
    let d = p.duration.expect("a duration");
    let want = Rational::new(frames, i64::from(rate)).unwrap();
    let diff = (d.num() as f64 / d.den() as f64 - want.num() as f64 / want.den() as f64).abs();
    assert!(diff * f64::from(rate) <= 1.0, "{d:?} vs {want:?}");
}

/// A 20 ms CELT packet with no payload (a valid Opus frame: what a decoder conceals).
fn opus_packet() -> Vec<u8> {
    vec![0xF8]
}

/// A `dOps` body (ISO/IEC 23003-5): version 0, `channels`, pre-skip 312, 48 kHz, gain 0,
/// family 0.
fn dops(channels: u8) -> Vec<u8> {
    let mut d = vec![0, channels];
    d.extend_from_slice(&312u16.to_be_bytes());
    d.extend_from_slice(&48_000u32.to_be_bytes());
    d.extend_from_slice(&0i16.to_be_bytes());
    d.push(0);
    d
}

/// Each container, with what it should probe to: (name, bytes, rate, channels, frames).
fn cases() -> Vec<(&'static str, Vec<u8>, u32, u16, i64)> {
    let packets: Vec<Vec<u8>> = (0..50).map(|_| opus_packet()).collect();
    vec![
        (
            "a.aiff",
            aiff(&sine(44_100, 2), 2, 44_100, 16),
            44_100,
            2,
            44_100,
        ),
        (
            "a24.aiff",
            aiff(&sine(12_345, 1), 1, 48_000, 24),
            48_000,
            1,
            12_345,
        ),
        (
            "a.caf",
            caf(&sine(48_000, 2), 2, 48_000, CafFormat::I16Be),
            48_000,
            2,
            48_000,
        ),
        (
            "f.caf",
            caf(&sine(4_801, 1), 1, 96_000, CafFormat::F32Le),
            96_000,
            1,
            4_801,
        ),
        (
            "a.flac",
            flac(&sine(10_000, 2), 2, 48_000, 16, 4096),
            48_000,
            2,
            10_000,
        ),
        (
            "m.flac",
            flac(&sine(3_333, 1), 1, 44_100, 24, 1152),
            44_100,
            1,
            3_333,
        ),
        (
            "v.ogg",
            ogg::vorbis_silence(2, 44_100, 101),
            44_100,
            2,
            100 * 128,
        ),
        // 50 packets of 960, 47,000 valid after the 312 pre-skip.
        (
            "o.opus",
            ogg::opus(&dops(2), &packets, 960, 47_000),
            48_000,
            2,
            47_000,
        ),
        ("x.mp3", mp3::mp3(2, 200, true), 48_000, 2, 200 * 1152),
    ]
}

#[test]
fn probe_aiff_flac_caf_ogg() {
    let dir = tempfile::tempdir().unwrap();
    for (name, bytes, rate, channels, frames) in cases() {
        let p = probe(&write(dir.path(), name, &bytes)).unwrap_or_else(|e| panic!("{name}: {e:?}"));
        eprintln!("{name}: {:?} {:?}", p.duration, p.audio);
        media(&p, rate, channels, frames);
        assert!(p.fingerprint.starts_with("fp2:"), "{name}");
    }
}

/// An MP3 without a Xing/VBRI frame states no length: its frames are counted (CBR and VBR,
/// behind ID3v2 tags, with a trailing ID3v1 tag).
#[test]
fn probe_mp3_without_xing_scans() {
    let dir = tempfile::tempdir().unwrap();
    let p = probe(&write(dir.path(), "cbr.mp3", &mp3::mp3(1, 321, false))).unwrap();
    media(&p, 48_000, 1, 321 * 1152);
    let mut vbr = mp3::id3(100);
    vbr.extend(mp3::id3(7));
    vbr.extend(mp3::vbr(2, &[(128, 40), (320, 7), (32, 33)]));
    vbr.extend(b"TAG");
    vbr.extend([0u8; 125]);
    let p = probe(&write(dir.path(), "vbr.mp3", &vbr)).unwrap();
    media(&p, 48_000, 2, 80 * 1152);
    // A LAME tag's delay and padding are not presented.
    let mut lame = mp3::xing_lame(2, 100, 576, 1000);
    for _ in 0..100 {
        lame.extend(mp3::frame(2));
    }
    let p = probe(&write(dir.path(), "lame.mp3", &lame)).unwrap();
    media(&p, 48_000, 2, 100 * 1152 - 576 - 1000);
    // Junk after the ID3v2 tag: the stream re-syncs (as symphonia's reader does), the LAME
    // tag's length holds; junk between frames is skipped and the frames after it count.
    for junk in [&[0u8][..], &[0x12, 0x34, 0x56]] {
        let mut file = mp3::id3(16);
        file.extend_from_slice(junk);
        file.extend_from_slice(&lame);
        let p = probe(&write(dir.path(), "junk.mp3", &file)).unwrap();
        media(&p, 48_000, 2, 100 * 1152 - 576 - 1000);
        let mut file = mp3::mp3(2, 10, false);
        file.extend_from_slice(junk);
        file.extend(mp3::mp3(2, 5, false));
        let p = probe(&write(dir.path(), "gap.mp3", &file)).unwrap();
        media(&p, 48_000, 2, 15 * 1152);
    }
}

/// Each writer's output cut at ten points: a typed error (or, past a header that states the
/// length, a probe: the decode finds the cut), never a panic. Ogg must end on its last page.
#[test]
fn probe_truncated_audio_typed() {
    let dir = tempfile::tempdir().unwrap();
    for (name, bytes, ..) in cases() {
        for k in 0..10 {
            let cut = bytes.len() * k / 10;
            let path = write(dir.path(), name, &bytes[..cut]);
            match probe(&path) {
                Ok(p) => {
                    assert_eq!(p.kind, AssetKind::Media, "{name} at {cut}");
                    assert!(
                        !name.ends_with(".ogg") && !name.ends_with(".opus"),
                        "{name} at {cut}"
                    );
                }
                Err(e) => assert!(
                    matches!(
                        e.code.as_str(),
                        "MEDIA_CORRUPT" | "UNSUPPORTED_CONTAINER" | "MEDIA_LIMIT"
                    ),
                    "{name} at {cut}: {e:?}"
                ),
            }
        }
        // Garbage after a valid magic: typed too.
        let mut junk = bytes[..16.min(bytes.len())].to_vec();
        junk.extend((0..4096u32).map(|i| (i.wrapping_mul(2_654_435_761) >> 24) as u8));
        if let Err(e) = probe(&write(dir.path(), name, &junk)) {
            assert!(
                matches!(
                    e.code.as_str(),
                    "MEDIA_CORRUPT" | "UNSUPPORTED_CONTAINER" | "MEDIA_LIMIT"
                ),
                "{name} junk: {e:?}"
            );
        }
    }
}

/// The version moved on from the integration value this task found (7, MEDIAIO's edit lists):
/// audio containers changed the probe's output, so every catalogued file is probed again (5D).
/// 9 since Apple's AAC files (`tests/audio_apple.rs`), 10 since #224's worker limit.
#[test]
fn probe_version_bumped() {
    assert_eq!(PROBE_VERSION, 7 + 3);
}

/// MP3 rows from the fixture cache (`FIN_MEDIA_FIXTURES`): every `*.mp3` there probes as media
/// with a positive duration (lengths are pinned by `fin-codecs`' decode rows).
#[test]
fn probe_mp3_from_fixture_cache() {
    let Some(dir) = std::env::var_os("FIN_MEDIA_FIXTURES") else {
        assert!(
            std::env::var("FIN_REQUIRE_MEDIA").as_deref() != Ok("1"),
            "FIN_REQUIRE_MEDIA=1 but FIN_MEDIA_FIXTURES is not set"
        );
        eprintln!("notice: FIN_MEDIA_FIXTURES is not set; the MP3 fixture rows are skipped");
        return;
    };
    let mut seen = 0;
    for e in std::fs::read_dir(dir).unwrap().flatten() {
        let path = e.path();
        if path.extension().is_some_and(|x| x == "mp3") {
            let p = probe(&path).unwrap_or_else(|e| panic!("{}: {e:?}", path.display()));
            eprintln!("{}: {:?} {:?}", path.display(), p.duration, p.audio);
            assert_eq!(p.kind, AssetKind::Media);
            assert!(p.duration.is_some_and(|d| d.is_positive()));
            seen += 1;
        }
    }
    assert!(
        seen > 0 || std::env::var("FIN_REQUIRE_MEDIA").as_deref() != Ok("1"),
        "FIN_REQUIRE_MEDIA=1 but the fixture cache has no MP3"
    );
}

/// Ogg's CRC-32 (polynomial 0x04C11DB7, MSB first), rewritten into a page after an edit.
fn recrc(page: &mut [u8]) {
    page[22..26].fill(0);
    let mut c = 0u32;
    for &b in page.iter() {
        c ^= (b as u32) << 24;
        for _ in 0..8 {
            c = if c & 0x8000_0000 != 0 {
                (c << 1) ^ 0x04C1_1DB7
            } else {
                c << 1
            };
        }
    }
    page[22..26].copy_from_slice(&c.to_le_bytes());
}

/// Review fix: an Opus stream whose first audio page ends at granule 48,960 starts at 48,000,
/// so with a pre-skip of 100 it presents 1,820 frames (what `fin-codecs`' reader decodes:
/// `ogg_opus_nonzero_start_granule`), not the last granule less the pre-skip.
#[test]
fn probe_opus_nonzero_start_granule() {
    let dir = tempfile::tempdir().unwrap();
    let mut d = dops(1);
    d[2..4].copy_from_slice(&100u16.to_be_bytes());
    let mut tags = b"OpusTags".to_vec();
    tags.extend_from_slice(&[0; 8]);
    let file = ogg::ogg(
        0x0905,
        &[
            (ogg::opus_head(&d), 0),
            (tags, 0),
            (opus_packet(), 48_960),
            (opus_packet(), 49_920),
        ],
    );
    let p = probe(&write(dir.path(), "late.opus", &file)).unwrap();
    media(&p, 48_000, 1, 1_820);
}

/// Review fix: an Ogg file whose last page is an empty end-of-stream page (27 header bytes, no
/// segments) ends on a complete page.
#[test]
fn probe_ogg_empty_last_page() {
    let dir = tempfile::tempdir().unwrap();
    let mut file = ogg::vorbis_silence(2, 44_100, 101);
    // The last page: clear its EOS flag, then append an empty EOS page after it.
    let last = (0..file.len() - 27)
        .rev()
        .find(|&i| &file[i..i + 4] == b"OggS")
        .unwrap();
    file[last + 5] &= !4;
    let (granule, serial) = (
        file[last + 6..last + 14].to_vec(),
        file[last + 14..last + 18].to_vec(),
    );
    let seq = u32::from_le_bytes(file[last + 18..last + 22].try_into().unwrap()) + 1;
    recrc(&mut file[last..]);
    let mut page = b"OggS\0\x04".to_vec();
    page.extend_from_slice(&granule);
    page.extend_from_slice(&serial);
    page.extend_from_slice(&seq.to_le_bytes());
    page.extend_from_slice(&[0, 0, 0, 0, 0]);
    recrc(&mut page);
    file.extend_from_slice(&page);
    let p = probe(&write(dir.path(), "empty-eos.ogg", &file)).unwrap();
    media(&p, 44_100, 2, 100 * 128);
}

/// Review fix: tags symphonia does not accept give no stated length. A VBRI tag of version 2 is
/// no tag (its frame decodes as audio); a Xing tag without a frame count is a tag (its frame is
/// consumed) that states no length. Both count what the demuxer yields.
#[test]
fn probe_mp3_unaccepted_tags_count_frames() {
    let dir = tempfile::tempdir().unwrap();
    let mut vbri = mp3::frame(2);
    vbri[36..40].copy_from_slice(b"VBRI");
    vbri[40..42].copy_from_slice(&[0, 2]);
    vbri[50..54].copy_from_slice(&1_000u32.to_be_bytes()); // a frame count it must not use
    let mut file = vbri;
    file.extend(mp3::mp3(2, 30, false));
    let p = probe(&write(dir.path(), "vbri2.mp3", &file)).unwrap();
    media(&p, 48_000, 2, 31 * 1152);
    let mut xing = mp3::xing(2, 1_000, 0);
    xing[36 + 7] &= !1; // no frame count
    let mut file = xing;
    file.extend(mp3::mp3(2, 30, false));
    let p = probe(&write(dir.path(), "xing-nocount.mp3", &file)).unwrap();
    media(&p, 48_000, 2, 30 * 1152);
    // Re-check S1: a LAME tag without a frame count still trims its delay (576) at decode.
    // Flags: bytes only; the frame-count field is removed, so the bytes field and the LAME
    // extension follow the flags directly (as symphonia reads them).
    let mut lame = mp3::xing_lame(2, 1_000, 576, 1000);
    let frame_len = lame.len();
    lame[40..44].copy_from_slice(&2u32.to_be_bytes());
    lame.drain(44..48);
    lame.resize(frame_len, 0);
    lame.extend(mp3::mp3(2, 30, false));
    let p = probe(&write(dir.path(), "lame-nocount.mp3", &lame)).unwrap();
    media(&p, 48_000, 2, 30 * 1152 - 576);
}

/// Re-check S2: a FLAC whose STREAMINFO states 0 samples (an encoder that could not seek back)
/// is media of its frames' length, as it decodes.
#[test]
fn probe_flac_unknown_length() {
    let dir = tempfile::tempdir().unwrap();
    let mut file = flac(&sine(10_000, 2), 2, 48_000, 16, 4096);
    // STREAMINFO's 36-bit total: the low nibble of byte 21 and bytes 22..26.
    file[21] &= 0xF0;
    file[22..26].fill(0);
    let p = probe(&write(dir.path(), "unknown.flac", &file)).unwrap();
    media(&p, 48_000, 2, 10_000);
}

/// AAC in CAF: the `pakt` chunk's valid frames over the `desc` rate (no decode: these packets
/// are not AAC), the length `fin-codecs`' reader presents (its `toolbox_caf_aac_*` tests).
#[test]
fn probe_caf_aac_valid_frames() {
    let dir = tempfile::tempdir().unwrap();
    // The ES_Descriptor around AAC-LC 48 kHz stereo (AudioSpecificConfig 11 90).
    let cookie = [
        0x03, 0x19, 0, 0, 0, 0x04, 0x11, 0x40, 0x15, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0x05, 0x02,
        0x11, 0x90, 0x06, 0x01, 0x02,
    ];
    let packets = vec![vec![0x21; 300]; 47];
    // A remainder that does not add up is not trusted, as the reader ignores it.
    for (valid, priming, remainder) in [
        (45_000i64, 2112, 1_016),
        (47 * 1024, 0, 0),
        (45_000, 2112, 0),
    ] {
        let table = PacketTable {
            valid,
            priming,
            remainder,
        };
        let bytes = caf_aac(&packets, &cookie, 48_000, 2, 1024, table);
        let p = probe(&write(dir.path(), "a.caf", &bytes)).unwrap();
        media(&p, 48_000, 2, valid);
        assert_eq!(p.duration, Some(Rational::new(valid, 48_000).unwrap()));
    }
}

/// AAC in CAF whose table the reader refuses is refused here too (`fin_container::caf`'s rule,
/// shared): priming and valid frames past the packets', two tables, a table past the chunks
/// walked.
#[test]
fn probe_caf_aac_refuses_what_the_reader_refuses() {
    let dir = tempfile::tempdir().unwrap();
    let cookie = [
        0x03, 0x19, 0, 0, 0, 0x04, 0x11, 0x40, 0x15, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0x05, 0x02,
        0x11, 0x90, 0x06, 0x01, 0x02,
    ];
    let packets = vec![vec![0x21; 300]; 47];
    let file = |valid: i64, priming: i32| {
        let table = PacketTable {
            valid,
            priming,
            remainder: 0,
        };
        caf_aac(&packets, &cookie, 48_000, 2, 1024, table)
    };
    let good = file(45_000, 2112);
    let mut second = 47i64.to_be_bytes().to_vec();
    second.extend_from_slice(&(47 * 1024i64).to_be_bytes());
    second.extend_from_slice(&[0; 8]);
    second.extend(std::iter::repeat_n([0x82, 0x2c], 47).flatten());
    let frees = vec![(b"free", &[][..]); 1100];
    for (what, bytes) in [
        ("one frame past the packets", file(47 * 1024 - 2111, 2112)),
        ("past the packets, no priming", file(47 * 1024 + 1, 0)),
        (
            "two tables",
            insert_chunks(&good, b"data", &[(b"pakt", &second)]),
        ),
        (
            "a table past the walk",
            insert_chunks(&good, b"pakt", &frees),
        ),
    ] {
        let e = probe(&write(dir.path(), "bad.caf", &bytes)).expect_err(what);
        assert_eq!(e.code, "MEDIA_CORRUPT", "{what}: {e:?}");
    }
    // The edge: priming and valid frames that fill the packets exactly.
    let p = probe(&write(
        dir.path(),
        "full.caf",
        &file(47 * 1024 - 2112, 2112),
    ))
    .unwrap();
    media(&p, 48_000, 2, 47 * 1024 - 2112);
}

/// HE-AAC v2 in CAF (afconvert's `aacp` config, its `desc` at the 24 kHz mono core): the probe
/// reports what the decoder outputs, 48 kHz stereo, for the stated duration. On every OS (the
/// config is read, not decoded).
#[test]
fn probe_caf_he_aac_reports_the_decoders_rate() {
    let dir = tempfile::tempdir().unwrap();
    let asc = [0x13, 0x08, 0x56, 0xE5, 0x9D, 0x48, 0x80];
    let cookie = [
        &[0x03, 0x1E, 0, 0, 0, 0x04, 0x16, 0x40, 0x15][..],
        &[0; 11],
        &[0x05, 0x07],
        &asc,
        &[0x06, 0x01, 0x02],
    ]
    .concat();
    let table = PacketTable {
        valid: 24_000,
        priming: 2112,
        remainder: 512,
    };
    let bytes = caf_aac(&vec![vec![0x21; 200]; 26], &cookie, 24_000, 1, 1024, table);
    let p = probe(&write(dir.path(), "he.caf", &bytes)).unwrap();
    let a = p.audio.clone().unwrap();
    assert_eq!((a.sample_rate, a.channels), (48_000, 2));
    assert_eq!(p.duration, Some(Rational::from_int(1)));
}

/// CAFs from macOS's own `afconvert -f caff -d aac` probe as the source's frames: what the
/// reader decodes from the same files (`fin-codecs`' `toolbox_caf_from_afconvert`). HE-AAC's
/// `desc` states its 24 kHz core (mono for v2): the probe reports what the decoder outputs and
/// the reader presents, the SBR rate (and PS's stereo), for the same duration.
#[cfg(target_os = "macos")]
#[test]
fn probe_caf_from_afconvert() {
    let dir = tempfile::tempdir().unwrap();
    for (format, channels, n) in [
        ("aac", 2u16, 48_001usize),
        ("aac", 1, 30_000),
        ("aach", 2, 48_000),
        ("aach", 1, 48_000),
        ("aacp", 2, 48_000),
    ] {
        let src = write(
            dir.path(),
            "src.caf",
            &caf(&sine(n, channels), channels, 48_000, CafFormat::I16Be),
        );
        let out = dir.path().join("out.caf");
        let status = std::process::Command::new("/usr/bin/afconvert")
            .args(["-f", "caff", "-d", format])
            .arg(&src)
            .arg(&out)
            .status();
        if !matches!(status, Ok(s) if s.success()) {
            assert!(
                std::env::var("FIN_REQUIRE_PLATFORM_CODECS").as_deref() != Ok("1"),
                "FIN_REQUIRE_PLATFORM_CODECS=1 but afconvert failed: {status:?}"
            );
            eprintln!("notice: afconvert is not usable here ({status:?}); skipped");
            return;
        }
        let p = probe(&out).unwrap_or_else(|e| panic!("{format}: {e:?}"));
        eprintln!("afconvert {format}: {:?} {:?}", p.duration, p.audio);
        let a = p.audio.clone().unwrap();
        let want = Rational::new(n as i64, 48_000).unwrap();
        let d = p.duration.unwrap();
        assert_eq!(
            d.num() * want.den(),
            want.num() * d.den(),
            "{format}: {d:?}"
        );
        // afconvert's `aacp` is stereo from a stereo source (a mono core with PS).
        assert_eq!((a.sample_rate, a.channels), (48_000, channels), "{format}");
    }
}

/// The fixture writers are a `fin-codecs`-free copy of `fin-codecs`' `audio::testing` ones
/// (`fin-probe` must not link `fin-codecs`): the copies stay byte for byte the same.
#[test]
fn fixture_writers_match_fin_codecs() {
    let pairs = [
        (
            "aiff",
            include_str!("../src/fixtures/audio/aiff.rs"),
            include_str!("../../fin-codecs/src/audio/testing/aiff.rs"),
        ),
        (
            "caf",
            include_str!("../src/fixtures/audio/caf.rs"),
            include_str!("../../fin-codecs/src/audio/testing/caf.rs"),
        ),
        (
            "flac",
            include_str!("../src/fixtures/audio/flac.rs"),
            include_str!("../../fin-codecs/src/audio/testing/flac.rs"),
        ),
        (
            "mp3",
            include_str!("../src/fixtures/audio/mp3.rs"),
            include_str!("../../fin-codecs/src/audio/testing/mp3.rs"),
        ),
        (
            "ogg",
            include_str!("../src/fixtures/audio/ogg.rs"),
            include_str!("../../fin-codecs/src/audio/testing/ogg.rs"),
        ),
    ];
    for (name, probe, codecs) in pairs {
        assert!(
            probe == codecs,
            "fixtures/audio/{name}.rs differs from fin-codecs' copy"
        );
    }
}
