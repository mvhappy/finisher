//! M4A files as Apple's tools (afconvert, Music/iTunes) write them: the AAC channel count is the
//! AudioSpecificConfig's (their sample entries say 2 for 5.1), and without an edit list the
//! gapless trim is the `iTunSMPB` item of `moov/udta/meta/ilst`, trusted only when it adds up
//! to the track. The configs marked "afconvert" are byte for byte what macOS 27's afconvert
//! wrote for those channel layouts.

mod common;

use std::io::Cursor;

use common::{data, dops};
use fin_container::testing::apple::{AppleM4a, freeform, m4a, smpb, splice_udta, udta};
use fin_container::{AudioRun, AudioTrackConfig, CodecConfig, Demuxer, Limits, Mp4Writer};
use fin_core::Rational;
use fin_media::AudioTrackInfo;

/// AAC-LC, 48 kHz, `channelConfiguration` 6 (afconvert `-c 6`).
const LC_51: [u8; 2] = [0x11, 0xB0];
/// AAC-LC, 48 kHz, stereo.
const LC_STEREO: [u8; 2] = [0x11, 0x90];

fn open(bytes: Vec<u8>) -> Demuxer<Cursor<Vec<u8>>> {
    Demuxer::open(Cursor::new(bytes), &Limits::default()).unwrap()
}

fn audio(d: &Demuxer<Cursor<Vec<u8>>>) -> AudioTrackInfo {
    d.info().audio.clone().unwrap()
}

fn hex(s: &str) -> Vec<u8> {
    (0..s.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&s[i..i + 2], 16).unwrap())
        .collect()
}

fn channels_of(asc: &[u8], entry: u16) -> u16 {
    let mut spec = AppleM4a::new(asc, 4, None);
    spec.entry_channels = entry;
    audio(&open(m4a(&spec))).channels
}

/// afconvert's 5.1: the entry says 2, the config 6; the track has 6 (what the decoder gives).
#[test]
fn five_one_channels_come_from_the_config() {
    let d = open(m4a(&AppleM4a::new(&LC_51, 49, None)));
    let a = audio(&d);
    assert_eq!((a.channels, a.sample_rate), (6, 48_000));
    assert_eq!(channels_of(&LC_STEREO, 2), 2);
    // The entry's count does not override the config either way.
    assert_eq!(channels_of(&LC_STEREO, 6), 2);
    assert_eq!(channels_of(&[0x11, 0x88], 2), 1, "mono");
    // channelConfiguration 7 (7.1), 11 (6.1), 12 (7.1 rear), 14 (7.1 top-front): afconvert's
    // AAC_7_1, AAC_6_1, AAC_7_1_B; 13 is 22.2.
    for (asc, n) in [
        ([0x11, 0xB8], 8),
        ([0x11, 0xD8], 7),
        ([0x11, 0xE0], 8),
        ([0x11, 0xF0], 8),
        ([0x11, 0xE8], 24),
    ] {
        assert_eq!(channels_of(&asc, 2), n, "{asc:02x?}");
    }
}

/// `channelConfiguration` 0: the program config element counts (afconvert's layouts without a
/// configuration of their own). afconvert's are complete: the comment's length (0) is there.
#[test]
fn a_program_config_element_counts_the_channels() {
    for (layout, asc, n) in [
        ("AAC_Quadraphonic", "118004c40400211000", 4),
        ("AAC_7_0", "118004c844000108c800", 7),
        ("AAC_Octagonal", "118004c848000108c82000", 8),
    ] {
        assert_eq!(channels_of(&hex(asc), 2), n, "{layout}");
    }
}

/// A reserved `channelConfiguration`, a cut PCE or an unparsable config states no count: the
/// sample entry's stands.
#[test]
fn the_entry_count_is_the_fallback() {
    // channelConfiguration 8 (reserved).
    assert_eq!(channels_of(&[0x11, 0xC0], 3), 3);
    // channelConfiguration 0 with the PCE cut short; afconvert's Octagonal without the
    // comment's length byte.
    assert_eq!(channels_of(&hex("118004c4"), 2), 2);
    assert_eq!(channels_of(&hex("118004c848000108c820"), 3), 3);
    // A reserved sampling frequency index (13).
    assert_eq!(channels_of(&[0x16, 0x98], 5), 5);
}

/// Parametric stereo decodes a mono config as stereo: HE-AAC v2 signalled hierarchically
/// (object type 29) or backward-compatibly (afconvert `-d aacp`).
#[test]
fn parametric_stereo_is_two_channels() {
    // 29, 24 kHz, mono, extension 48 kHz, AAC-LC.
    assert_eq!(channels_of(&[0xEB, 0x09, 0x88, 0x00], 1), 2);
    // afconvert `-d aacp`: AAC-LC 24 kHz mono, sync 0x2b7 SBR at 48 kHz, sync 0x548 PS.
    assert_eq!(channels_of(&hex("130856e59d4880"), 2), 2);
    // HE-AAC v1 mono (sync 0x2b7 SBR, no PS) stays mono.
    assert_eq!(channels_of(&hex("130856e598"), 2), 1);
}

/// afconvert's 1 s at 48 kHz: 49 packets, 2,112 priming, 64 padding; the track presents exactly
/// the 48,000 original samples, and the duration is theirs.
#[test]
fn itunsmpb_trims_priming_and_padding() {
    let d = open(m4a(&AppleM4a::new(
        &LC_51,
        49,
        Some(&smpb(2112, 64, 48_000)),
    )));
    let a = audio(&d);
    assert_eq!((a.priming, a.padding, a.start), (2112, 64, 0));
    let t = d.audio().unwrap();
    assert_eq!(
        t.runs(),
        &[AudioRun {
            at: 0,
            from: 2112,
            to: 50_112
        }]
    );
    assert_eq!(t.presented(), 48_000);
    assert_eq!(d.info().duration, Rational::from_int(1));
}

/// Without `iTunSMPB` (or the edit list) nothing is trimmed: today's reading.
fn untrimmed(d: &Demuxer<Cursor<Vec<u8>>>, packets: u64) {
    let a = audio(d);
    let total = packets * 1024;
    assert_eq!((a.priming, a.padding), (0, 0));
    let t = d.audio().unwrap();
    assert_eq!(
        t.runs(),
        &[AudioRun {
            at: 0,
            from: 0,
            to: total
        }]
    );
    assert_eq!(t.presented(), total);
    assert_eq!(
        d.info().duration,
        Rational::new(total as i64, 48_000).unwrap()
    );
}

/// Values that do not add up to the track's samples are not trusted: the whole item is ignored
/// (an edited or re-muxed file can keep a stale one), as is text that is not the layout.
#[test]
fn inconsistent_itunsmpb_is_ignored() {
    let bad = [
        smpb(2112, 64, 48_001),                    // one past the track
        smpb(2112, 64, 47_999),                    // one short: the padding does not match
        smpb(60_000, 0, 0),                        // priming past the track
        smpb(2112, 48_064, 0),                     // nothing presented
        smpb(u32::MAX, u32::MAX, u64::MAX),        // overflowing sums
        " 00000000 00000840 00000040".to_string(), // no length
        " 00000000 00000840 0000004G 000000000000BB80".to_string(), // not hex
        " 00000000 000000840 00000040 000000000000BB80".to_string(), // priming of 9 digits
        "".to_string(),
    ];
    for text in bad {
        untrimmed(&open(m4a(&AppleM4a::new(&LC_STEREO, 49, Some(&text)))), 49);
    }
    // Trailing NULs and other whitespace around the words are fine.
    let padded = format!("{}\0\0", smpb(2112, 64, 48_000).replace(' ', "\t "));
    let d = open(m4a(&AppleM4a::new(&LC_STEREO, 49, Some(&padded))));
    assert_eq!(d.audio().unwrap().presented(), 48_000);
}

/// An edit list, when there is one, is the presentation; `iTunSMPB` is not read.
#[test]
fn an_edit_list_wins_over_itunsmpb() {
    let mut spec = AppleM4a::new(&LC_STEREO, 49, Some(&smpb(2112, 64, 48_000)));
    spec.edit = Some((1024, 40_000));
    let d = open(m4a(&spec));
    let a = audio(&d);
    assert_eq!((a.priming, a.padding), (1024, 49 * 1024 - 1024 - 40_000));
    assert_eq!(d.audio().unwrap().presented(), 40_000);
}

/// Only `com.apple.iTunes`/`iTunSMPB` counts, wherever it is among the items; QuickTime's
/// `meta` without version and flags is read too.
#[test]
fn only_the_itunsmpb_item_counts() {
    let text = smpb(2112, 64, 48_000);
    let with = |items: Vec<Vec<u8>>, full: bool| {
        let mut spec = AppleM4a::new(&LC_STEREO, 49, None);
        spec.udta = Some(udta(&items, full));
        open(m4a(&spec))
    };
    let norm = freeform("com.apple.iTunes", "iTunNORM", b" 00000001 00000002");
    let named = {
        let data = [
            &[
                0u8, 0, 0, 21, b'd', b'a', b't', b'a', 0, 0, 0, 1, 0, 0, 0, 0,
            ][..],
            b"Title",
        ]
        .concat();
        [&[0u8, 0, 0, 29][..], b"\xa9nam", &data].concat()
    };
    let d = with(
        vec![
            named.clone(),
            norm.clone(),
            freeform("com.apple.iTunes", "iTunSMPB", text.as_bytes()),
        ],
        true,
    );
    assert_eq!(d.audio().unwrap().presented(), 48_000);
    let d = with(
        vec![freeform("com.apple.iTunes", "iTunSMPB", text.as_bytes())],
        false,
    );
    assert_eq!(d.audio().unwrap().presented(), 48_000, "QuickTime meta");
    for items in [
        vec![freeform("com.example", "iTunSMPB", text.as_bytes())],
        vec![freeform("com.apple.iTunes", "iTunSMPb", text.as_bytes())],
        vec![norm, named],
        vec![],
    ] {
        untrimmed(&with(items, true), 49);
    }
}

/// A broken metadata box is metadata lost, not a file refused.
#[test]
fn broken_metadata_is_ignored() {
    // A `meta` that declares more bytes than its `udta` has.
    let mut u = udta(
        &[freeform(
            "com.apple.iTunes",
            "iTunSMPB",
            smpb(2112, 64, 48_000).as_bytes(),
        )],
        true,
    );
    u[8..12].copy_from_slice(&0xFFFFu32.to_be_bytes());
    let mut spec = AppleM4a::new(&LC_STEREO, 49, None);
    spec.udta = Some(u);
    untrimmed(&open(m4a(&spec)), 49);
    // A `data` box cut short.
    let mut item = freeform("com.apple.iTunes", "iTunSMPB", b"");
    let n = item.len();
    item[n - 16..n - 12].copy_from_slice(&12u32.to_be_bytes());
    item.truncate(n - 4);
    let len = item.len() as u32;
    item[..4].copy_from_slice(&len.to_be_bytes());
    spec.udta = Some(udta(&[item], true));
    untrimmed(&open(m4a(&spec)), 49);
    // A `meta` too short for its version and flags (empty, or 2 bytes), a box after it.
    for body in [&[][..], &[0u8, 0][..]] {
        let meta = boxed(b"meta", body);
        let next = boxed(b"XXXX", &[0u8; 16]);
        spec.udta = Some(boxed(b"udta", &[meta, next].concat()));
        untrimmed(&open(m4a(&spec)), 49);
    }
}

fn boxed(kind: &[u8; 4], body: &[u8]) -> Vec<u8> {
    let len = (body.len() + 8) as u32;
    [&len.to_be_bytes()[..], kind, body].concat()
}

/// `iTunSMPB` is AAC's (Apple's encoders): an Opus track keeps its `dOps` pre-skip.
#[test]
fn itunsmpb_is_read_for_aac_only() {
    let mut w = Mp4Writer::new(Cursor::new(Vec::new()), Default::default()).unwrap();
    let a = w
        .add_audio(AudioTrackConfig {
            config: CodecConfig::Opus { dops: dops(0) },
            sample_rate: 48_000,
            channels: 2,
            priming: 0,
            presented: None,
        })
        .unwrap();
    for k in 0..50u32 {
        let s = k as i64 * 960;
        w.write(a, &data(k), s, s, 960, true).unwrap();
    }
    let file = w.finish().unwrap().into_inner();
    let item = freeform(
        "com.apple.iTunes",
        "iTunSMPB",
        smpb(312, 0, 47_688).as_bytes(),
    );
    let d = open(splice_udta(&file, &udta(&[item], true)));
    let a = audio(&d);
    assert_eq!((a.priming, a.padding), (0, 0));
    assert_eq!(d.audio().unwrap().presented(), 48_000);
}
