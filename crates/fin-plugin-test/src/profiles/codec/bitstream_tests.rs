use super::*;

fn obu(kind: u8, payload: &[u8]) -> Vec<u8> {
    let mut v = vec![(kind << 3) | 0x02, payload.len() as u8];
    v.extend_from_slice(payload);
    v
}

/// `head` filled to `len` bytes with a byte that makes no start code.
fn filled(head: &[u8], len: usize) -> Vec<u8> {
    let mut v = head.to_vec();
    v.resize(len, 0x11);
    v
}

#[test]
fn av1_key_and_inter_frames() {
    let td = obu(2, &[]);
    let seq = obu(OBU_SEQUENCE_HEADER, &[0x00, 0x00]);
    let key = [td.clone(), seq, obu(OBU_FRAME, &[0x10, 0xaa])].concat();
    let inter = [td.clone(), obu(OBU_FRAME, &[0x30, 0xaa])].concat();
    let shown = [td, obu(OBU_FRAME_HEADER, &[0x80])].concat();
    assert_eq!(keyframe("av1", &key), Some(true));
    assert_eq!(keyframe("av1", &inter), Some(false));
    assert_eq!(keyframe("av1", &shown), Some(false));
    assert_eq!(keyframe("av1", &[0x80]), None);
    // A reduced still-picture header makes every frame a key frame.
    let still = [obu(OBU_SEQUENCE_HEADER, &[0x18]), obu(OBU_FRAME, &[0x30])].concat();
    assert_eq!(keyframe("av1", &still), Some(true));
}

#[test]
fn h264_and_hevc_in_both_framings() {
    let idr = [0, 0, 0, 3, 0x65, 0x88, 2];
    let slice = [0, 0, 0, 2, 0x41, 9];
    let sps_idr = [&[0, 0, 0, 2, 0x67, 1][..], &idr].concat();
    assert_eq!(keyframe("h264", &sps_idr), Some(true));
    assert_eq!(keyframe("h264", &slice), Some(false));
    assert_eq!(
        keyframe("h264", &[0, 0, 0, 1, 0x65, 0x88, 0, 0, 1, 0x41]),
        Some(true)
    );
    assert_eq!(keyframe("h264", &[0, 0, 1, 0x41, 3]), Some(false));
    // IDR_W_RADL (19) and TRAIL_R (1), base layer, temporal id 0.
    assert_eq!(keyframe("hevc", &[0, 0, 0, 3, 19 << 1, 1, 7]), Some(true));
    assert_eq!(keyframe("hevc", &[0, 0, 0, 3, 1 << 1, 1, 7]), Some(false));
    assert_eq!(keyframe("hevc", &[7, 7, 7]), None);
    assert_eq!(keyframe("raw", &[0, 0, 1, 0x65]), None);
}

/// 3-byte Annex B packets whose first four bytes are also a length that covers the rest: read
/// as one length-prefixed unit they would be a non-key frame (review round 1).
#[test]
fn three_byte_annex_b_is_not_read_as_length_prefixed() {
    // SPS, PPS, IDR: [0, 0, 1, 0x67] is 359, the bytes after it.
    let multi = [
        filled(&[0, 0, 1, 0x67, 0x64], 300),
        filled(&[0, 0, 1, 0x68, 0xee], 20),
        filled(&[0, 0, 1, 0x65, 0x88], 43),
    ]
    .concat();
    assert_eq!(multi.len(), 363);
    assert_eq!(
        u32::from_be_bytes([0, 0, 1, 0x67]) as usize,
        multi.len() - 4
    );
    assert_eq!(keyframe("h264", &multi), Some(true));
    // One IDR NAL unit: [0, 0, 1, 0x65] is 357.
    let single = filled(&[0, 0, 1, 0x65, 0x88], 361);
    assert_eq!(
        u32::from_be_bytes([0, 0, 1, 0x65]) as usize,
        single.len() - 4
    );
    assert_eq!(keyframe("h264", &single), Some(true));
    // HEVC IDR_W_RADL: [0, 0, 1, 0x26] is 294.
    let hevc = filled(&[0, 0, 1, 0x26, 0x01, 0xaf], 298);
    assert_eq!(u32::from_be_bytes([0, 0, 1, 0x26]) as usize, hevc.len() - 4);
    assert_eq!(keyframe("hevc", &hevc), Some(true));
    // As one stream with its P frames.
    let p = filled(&[0, 0, 1, 0x41, 0x9a], 100);
    let stream: Vec<&[u8]> = vec![&multi, &p, &single, &p];
    assert_eq!(
        keys("h264", &stream, true),
        Keys::Checked(vec![true, false, true, false])
    );
}

/// A length-prefixed unit of 256–511 bytes starts `00 00 01`: still length-prefixed.
#[test]
fn length_prefixed_unit_of_annex_b_shape() {
    let p = filled(&[0, 0, 1, 0x2c, 0x41, 0x9a], 304);
    assert_eq!(keyframe("h264", &p), Some(false));
    let key = filled(&[0, 0, 0, 20, 0x65, 0x88], 24);
    assert_eq!(
        keys("h264", &[&key, &p], true),
        Keys::Checked(vec![true, false])
    );
}

#[test]
fn stream_reads_all_some_or_none() {
    let key = [0u8, 0, 0, 3, 0x65, 0x88, 2];
    let junk = [0x10u8; 64];
    assert_eq!(keys("raw", &[&key], true), Keys::Unsupported);
    // A plugin's own payload under a codec's name: nothing reads, not required.
    assert_eq!(keys("h264", &[&junk, &junk], false), Keys::Unsupported);
    assert!(matches!(keys("h264", &[&junk], true), Keys::Malformed(_)));
    // Some packets read and others do not: always malformed.
    let Keys::Malformed(why) = keys("h264", &[&key, &junk], false) else {
        panic!("a partly readable stream");
    };
    assert!(why.contains("[1]"), "{why}");
    assert!(matches!(
        keys("av1", &[&obu(OBU_FRAME, &[0x10]), &[0x80]], false),
        Keys::Malformed(_)
    ));
}
