//! M4A files as Apple's tools write them (6C Task 15 follow-up): the probe reports what the
//! audio reader presents, the AudioSpecificConfig's channel count (a 5.1 file's sample entry
//! says 2) and the length after the `iTunSMPB` trim.

use fin_container::testing::apple::{AppleM4a, m4a, smpb};
use fin_core::Rational;
use fin_probe::{PROBE_VERSION, probe};

fn probe_bytes(bytes: Vec<u8>) -> fin_probe::Probe {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("apple.m4a");
    std::fs::write(&path, bytes).unwrap();
    probe(&path).unwrap()
}

/// afconvert `-c 6`: 1 s at 48 kHz in 49 packets, 2,112 priming and 64 padding.
#[test]
fn apple_five_one_probes_six_channels_and_its_length() {
    let spec = AppleM4a::new(&[0x11, 0xB0], 49, Some(&smpb(2112, 64, 48_000)));
    let p = probe_bytes(m4a(&spec));
    let a = p.audio.unwrap();
    assert_eq!((a.sample_rate, a.channels), (48_000, 6));
    assert_eq!(p.duration, Some(Rational::from_int(1)));
    let m = p.media.unwrap().audio.unwrap();
    assert_eq!((m.channels, m.priming, m.padding), (6, 2112, 64));
}

/// Without a usable `iTunSMPB` the length is the track's, as before.
#[test]
fn without_itunsmpb_the_length_is_the_track() {
    let p = probe_bytes(m4a(&AppleM4a::new(&[0x11, 0x90], 49, None)));
    assert_eq!(p.duration, Some(Rational::new(49 * 1024, 48_000).unwrap()));
    assert_eq!(p.audio.unwrap().channels, 2);
}

/// The version moved on from 8 (6C Task 17's audio containers): AAC channels and the
/// `iTunSMPB` trim change the probe's output for the same bytes.
#[test]
fn probe_version_bumped_for_apple_files() {
    assert_eq!(PROBE_VERSION, 8 + 1);
}
