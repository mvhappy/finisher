//! HE-AAC M4A files as Apple's `afconvert -d aach` / `-d aacp` write them: the sample entry and
//! the media timescale state the 24 kHz core, the AudioSpecificConfig signals SBR (and PS for
//! v2) by its backward-compatible sync extensions, and the `iTunSMPB` counts in core samples.
//! The decoder outputs the SBR rate, so the track is at 48 kHz and the trim is scaled to it;
//! the exact-sum rule holds at the scaled values. The configs are byte for byte afconvert's.

use std::io::Cursor;

use fin_container::demux::aac;
use fin_container::testing::apple::{AppleM4a, m4a, smpb};
use fin_container::{AudioRun, Demuxer, Limits};
use fin_core::Rational;

/// afconvert `-d aach` stereo, `-d aacp`, `-d aach` mono.
const AACH: [u8; 5] = [0x13, 0x10, 0x56, 0xE5, 0x98];
const AACP: [u8; 7] = [0x13, 0x08, 0x56, 0xE5, 0x9D, 0x48, 0x80];
const AACH_MONO: [u8; 5] = [0x13, 0x08, 0x56, 0xE5, 0x98];

fn open(bytes: Vec<u8>) -> Demuxer<Cursor<Vec<u8>>> {
    Demuxer::open(Cursor::new(bytes), &Limits::default()).unwrap()
}

/// 1 s at 48 kHz as afconvert encodes it: 26 packets of 1,024 core samples at 24 kHz, the
/// `iTunSMPB` `smpb` (afconvert's: 2,112 priming, 512 padding, 24,000 core samples).
fn he(asc: &[u8], smpb: Option<&str>) -> AppleM4a {
    let mut spec = AppleM4a::new(asc, 26, smpb);
    spec.rate = 24_000;
    spec
}

#[test]
fn he_aac_reads_at_the_sbr_rate_with_the_trim_scaled() {
    for (asc, channels) in [(&AACH[..], 2), (&AACP, 2), (&AACH_MONO, 1)] {
        let d = open(m4a(&he(asc, Some(&smpb(2112, 512, 24_000)))));
        let a = d.info().audio.clone().unwrap();
        assert_eq!(
            (a.sample_rate, a.channels, a.priming, a.padding, a.start),
            (48_000, channels, 4224, 1024, 0),
            "{asc:02x?}"
        );
        let t = d.audio().unwrap();
        let run = AudioRun {
            at: 0,
            from: 4224,
            to: 52_224,
        };
        assert_eq!(t.runs(), &[run]);
        assert_eq!(t.presented(), 48_000);
        assert_eq!(d.info().duration, Rational::from_int(1));
    }
}

/// Without the item the whole track is presented, at the SBR rate.
#[test]
fn he_aac_without_itunsmpb_is_the_track_at_the_sbr_rate() {
    let d = open(m4a(&he(&AACH, None)));
    let a = d.info().audio.clone().unwrap();
    assert_eq!((a.sample_rate, a.priming, a.padding), (48_000, 0, 0));
    assert_eq!(d.audio().unwrap().presented(), 26 * 2048);
    assert_eq!(d.info().duration, Rational::new(26 * 1024, 24_000).unwrap());
}

/// The exact-sum rule holds at the scaled values: an item that is off by one core sample (or
/// already counts at the SBR rate) is ignored whole.
#[test]
fn he_aac_inconsistent_itunsmpb_is_ignored() {
    for text in [
        smpb(2112, 512, 24_001),
        smpb(2112, 511, 24_000),
        smpb(4224, 1024, 48_000),
    ] {
        let d = open(m4a(&he(&AACH, Some(&text))));
        let a = d.info().audio.clone().unwrap();
        assert_eq!(
            (a.sample_rate, a.priming, a.padding),
            (48_000, 0, 0),
            "{text}"
        );
        assert_eq!(d.audio().unwrap().presented(), 26 * 2048, "{text}");
    }
}

/// Implicit (in-band only) SBR is not signalled in the config: the stated rate stands, as
/// AudioToolbox then outputs the core (its `FirstPlayableFormat` is AAC-LC). Media Foundation
/// outputs the SBR rate, so on Windows such a file is refused `DECODE_FAILED` (a known limit).
#[test]
fn plain_lc_at_24_khz_keeps_its_rate() {
    let d = open(m4a(&he(&[0x13, 0x10], Some(&smpb(2112, 512, 24_000)))));
    let a = d.info().audio.clone().unwrap();
    assert_eq!((a.sample_rate, a.priming, a.padding), (24_000, 2112, 512));
    assert_eq!(d.audio().unwrap().presented(), 24_000);
}

/// What the config says the decoder outputs, as `fin-probe` and the reader read it.
#[test]
fn the_config_facts() {
    let out = aac::from_asc(&AACP).unwrap();
    assert_eq!(
        (out.core_rate, out.rate, out.channels, out.sbr, out.ps),
        (24_000, 48_000, Some(2), true, true)
    );
    let out = aac::from_asc(&AACH_MONO).unwrap();
    assert_eq!(
        (out.rate, out.channels, out.sbr, out.ps),
        (48_000, Some(1), true, false)
    );
    let out = aac::from_asc(&AACH).unwrap();
    assert_eq!(
        (out.rate, out.channels, out.sbr_factor(24_000)),
        (48_000, Some(2), 2)
    );
    let out = aac::from_asc(&[0x11, 0x90]).unwrap();
    assert_eq!(
        (out.rate, out.sbr, out.sbr_factor(24_000)),
        (48_000, false, 1)
    );
    assert_eq!(aac::from_asc(&[0x11]), None);
}
