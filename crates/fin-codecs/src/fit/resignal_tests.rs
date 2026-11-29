use super::*;
use crate::fit::sps::tests::sps;

/// Length-prefixed (4 bytes) NAL units.
fn sample(nals: &[&[u8]]) -> Vec<u8> {
    let mut s = Vec::new();
    for n in nals {
        s.extend((n.len() as u32).to_be_bytes());
        s.extend(*n);
    }
    s
}

const PPS: [u8; 4] = [0x68, 0xee, 0x3c, 0x80];

/// Each in-band SPS's `level_idc`: its offset in the sample (after the length, the header,
/// `profile_idc` and the constraint flags) and the level it says; PPSs, SEIs and slices are
/// passed over.
#[test]
fn finds_every_in_band_sps_level() {
    let sps = sps(true, true);
    let sei = [0x06, 5, 1, 0xff, 0x80];
    let idr = [0x65, 0x88, 0x84, 0, 0, 3, 1];
    let s = sample(&[&sei, &sps, &PPS, &idr]);
    let at = 4 + sei.len() + 4 + SPS_LEVEL_AT;
    assert_eq!(s[at], 40);
    assert_eq!(sps_levels(&s, 4), Ok(vec![(at, 40)]));
    // Two SPSs, two-byte lengths.
    let mut two = Vec::new();
    for n in [&sps[..], &PPS, &sps, &idr] {
        two.extend((n.len() as u16).to_be_bytes());
        two.extend(n);
    }
    let second = 2 + sps.len() + 2 + PPS.len() + 2 + SPS_LEVEL_AT;
    assert_eq!(
        sps_levels(&two, 2),
        Ok(vec![(2 + SPS_LEVEL_AT, 40), (second, 40)])
    );
    // A slice alone.
    assert_eq!(sps_levels(&sample(&[&idr]), 4), Ok(vec![]));
}

/// The level byte is SPS byte 3 whatever follows: no emulation prevention byte can come
/// before it unless `profile_idc` and the constraint flags are both zero (`00 00`), which the
/// check refuses, as it refuses an SPS too short to hold the byte and lengths that do not walk
/// the sample.
#[test]
fn refuses_what_it_cannot_patch() {
    assert_eq!(
        sps_levels(&sample(&[&[0x67, 0, 0, 3, 40]]), 4),
        Err(Unpatchable::Sps)
    );
    assert_eq!(
        sps_levels(&sample(&[&[0x67, 100, 0]]), 4),
        Err(Unpatchable::Sps)
    );
    assert_eq!(
        sps_levels(&[0, 0, 0, 9, 0x67], 4),
        Err(Unpatchable::Lengths)
    );
    assert_eq!(sps_levels(&[0, 0, 0, 0], 4), Err(Unpatchable::Lengths));
    assert_eq!(sps_levels(&[], 4), Ok(vec![]));
    // A level byte of 0 (no level; an emulation prevention byte after it may hang on it) too.
    let nal = [0x67, 100, 0, 0, 0, 3, 1];
    assert_eq!(sps_levels(&sample(&[&nal]), 4), Err(Unpatchable::Level));
}

/// The record at a new level: `AVCLevelIndication` (byte 3) and every SPS's `level_idc`, the
/// rest byte-equal (the High profile's trailing chroma fields included).
#[test]
fn rewrites_the_record_level() {
    let sps = sps(true, false);
    let mut avcc = vec![1, 100, 0, 40, 0xff, 0xe2];
    for n in [&sps[..], &sps] {
        avcc.extend((n.len() as u16).to_be_bytes());
        avcc.extend(n);
    }
    avcc.push(1);
    avcc.extend((PPS.len() as u16).to_be_bytes());
    avcc.extend(PPS);
    avcc.extend([0xfd, 0xf8, 0xf8, 0]);
    let got = avcc_at_level(&avcc, H264Level { idc: 41 }).unwrap();
    let changed: Vec<usize> = (0..avcc.len()).filter(|&i| got[i] != avcc[i]).collect();
    let second = 8 + sps.len() + 2;
    assert_eq!(changed, vec![3, 8 + SPS_LEVEL_AT, second + SPS_LEVEL_AT]);
    assert!(changed.iter().all(|&i| got[i] == 41));
    assert_eq!(got.len(), avcc.len());
    // Too short, an SPS past its end, or one that cannot take the byte.
    assert_eq!(
        avcc_at_level(&avcc[..5], H264Level { idc: 41 }),
        Err(Unpatchable::Record)
    );
    assert_eq!(
        avcc_at_level(&avcc[..12], H264Level { idc: 41 }),
        Err(Unpatchable::Record)
    );
    let mut zeros = avcc.clone();
    (zeros[9], zeros[10]) = (0, 0);
    assert_eq!(
        avcc_at_level(&zeros, H264Level { idc: 41 }),
        Err(Unpatchable::Sps)
    );
}
