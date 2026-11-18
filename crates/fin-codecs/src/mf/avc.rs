//! H.264 as Media Foundation's encoders give it (Annex B, start codes) and as MP4 keeps it
//! (`avcC` and 4-byte NAL lengths), plan 6B-1 Task 7: the configuration record built from the
//! SPS and PPS of the encoder's sequence header (ISO/IEC 14496-15 §5.3.3, with the High
//! profile extension), and each access unit rewritten without its AUD, SPS and PPS (they live
//! in the record; a stream whose sets change is refused by the caller).

/// The NAL units of an Annex B stream (3- or 4-byte start codes), without them.
pub(crate) fn nals(b: &[u8]) -> Vec<&[u8]> {
    let mut starts = Vec::new();
    let mut i = 0;
    while i + 3 <= b.len() {
        if b[i] == 0 && b[i + 1] == 0 && b[i + 2] == 1 {
            starts.push(i + 3);
            i += 3;
        } else {
            i += 1;
        }
    }
    let mut out = Vec::with_capacity(starts.len());
    for (k, &s) in starts.iter().enumerate() {
        let mut end = starts.get(k + 1).map_or(b.len(), |&n| n - 3);
        // A 4-byte start code's leading zero, and trailing zeros, belong to no NAL.
        while end > s && b[end - 1] == 0 {
            end -= 1;
        }
        if end > s {
            out.push(&b[s..end]);
        }
    }
    out
}

/// The SPS and PPS of an Annex B sequence header (or access unit), in order, each once.
pub(crate) fn parameter_sets(b: &[u8]) -> (Vec<Vec<u8>>, Vec<Vec<u8>>) {
    let (mut sps, mut pps) = (Vec::new(), Vec::new());
    for n in nals(b) {
        let v = n.to_vec();
        match n[0] & 0x1f {
            7 if !sps.contains(&v) => sps.push(v),
            8 if !pps.contains(&v) => pps.push(v),
            _ => {}
        }
    }
    (sps, pps)
}

/// An `avcC` record (4-byte NAL lengths) for `sps` and `pps`, `None` without both. Profiles
/// 100, 110, 122 and 144 get the extension: 4:2:0, 8-bit (what the encoders here make).
pub(crate) fn avcc(sps: &[Vec<u8>], pps: &[Vec<u8>]) -> Option<Vec<u8>> {
    let first = sps.first().filter(|s| s.len() >= 4)?;
    if pps.is_empty() || sps.len() > 31 || pps.len() > 255 {
        return None;
    }
    let mut r = vec![
        1,
        first[1],
        first[2],
        first[3],
        0xff,
        0xe0 | sps.len() as u8,
    ];
    for s in sps {
        r.extend_from_slice(&u16::try_from(s.len()).ok()?.to_be_bytes());
        r.extend_from_slice(s);
    }
    r.push(pps.len() as u8);
    for p in pps {
        r.extend_from_slice(&u16::try_from(p.len()).ok()?.to_be_bytes());
        r.extend_from_slice(p);
    }
    if matches!(first[1], 100 | 110 | 122 | 144) {
        r.extend_from_slice(&[0xfc | 1, 0xf8, 0xf8, 0]);
    }
    Some(r)
}

/// One encoded access unit as MP4 samples carry it: each NAL behind its 4-byte length, the
/// AUD, SPS and PPS left out. Also returns the SPS and PPS it carried (to compare with the
/// record) and whether it holds an IDR slice.
pub(crate) fn sample(au: &[u8]) -> (Vec<u8>, Vec<Vec<u8>>, bool) {
    let (mut out, mut sets, mut idr) = (Vec::with_capacity(au.len()), Vec::new(), false);
    for n in nals(au) {
        match n[0] & 0x1f {
            9 => {}
            7 | 8 => sets.push(n.to_vec()),
            t => {
                idr |= t == 5;
                out.extend_from_slice(&(n.len() as u32).to_be_bytes());
                out.extend_from_slice(n);
            }
        }
    }
    (out, sets, idr)
}

#[cfg(test)]
mod tests {
    use super::*;

    const SPS: [u8; 5] = [0x67, 100, 0, 31, 0xac];
    const PPS: [u8; 3] = [0x68, 0xee, 0x3c];

    fn annex_b(nals: &[&[u8]]) -> Vec<u8> {
        nals.iter()
            .flat_map(|n| [0, 0, 0, 1].iter().chain(n.iter()).copied())
            .collect()
    }

    #[test]
    fn record_from_the_sequence_header() {
        let (s, p) = parameter_sets(&annex_b(&[&SPS, &PPS, &SPS]));
        assert_eq!((s.len(), p.len()), (1, 1));
        let r = avcc(&s, &p).unwrap();
        assert_eq!(&r[..6], [1, 100, 0, 31, 0xff, 0xe1]);
        assert_eq!(&r[6..8], [0, 5]);
        assert_eq!(&r[8..13], SPS);
        assert_eq!(&r[13..16], [1, 0, 3]);
        assert_eq!(&r[16..19], PPS);
        assert_eq!(&r[19..], [0xfd, 0xf8, 0xf8, 0], "High profile extension");
        assert_eq!(avcc(&s, &[]), None);
    }

    #[test]
    fn samples_lose_aud_and_sets_and_keep_lengths() {
        let idr = [0x65, 0x88, 0x80];
        let au = [&[0u8, 0, 1, 0x09, 0xf0][..], &annex_b(&[&SPS, &PPS, &idr])].concat();
        let (out, sets, key) = sample(&au);
        assert_eq!(out, [0, 0, 0, 3, 0x65, 0x88, 0x80]);
        assert_eq!(sets, vec![SPS.to_vec(), PPS.to_vec()]);
        assert!(key);
        let (out, sets, key) = sample(&annex_b(&[&[0x41, 0x9a, 0]]));
        assert_eq!(
            (out, sets.is_empty(), key),
            (vec![0, 0, 0, 2, 0x41, 0x9a], true, false)
        );
    }

    #[test]
    fn three_byte_start_codes_split_too() {
        let b = [0, 0, 1, 0x67, 1, 0, 0, 1, 0x68, 2, 0, 0, 0, 1, 0x65, 3];
        assert_eq!(nals(&b), vec![&[0x67, 1][..], &[0x68, 2], &[0x65, 3]]);
    }
}
