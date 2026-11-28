use super::*;
use crate::fit::level_fit;
use crate::fit::sps::tests::sps;
use fin_media::jobs::Profile;

/// The fake encoder's minimal progressive SPSs (`testing/fake.rs`).
const HIGH_SPS: [u8; 7] = [0x67, 100, 0, 40, 0xac, 0xb4, 0xf2];
const MAIN_SPS: [u8; 6] = [0x67, 77, 0, 40, 0xda, 0x79];

/// An `avcC` record of `profile_idc` and `level_idc` with 4-byte lengths, `sps` and one PPS.
fn avcc(profile_idc: u8, level_idc: u8, sps: &[u8]) -> Vec<u8> {
    let mut a = vec![1, profile_idc, 0, level_idc, 0xff, 0xe1];
    a.extend((sps.len() as u16).to_be_bytes());
    a.extend(sps);
    a.extend([1, 0, 4, 0x68, 0xee, 0x3c, 0x80]);
    a
}

/// A sample of NAL units of these sizes, each after its 4-byte length.
fn sample(sizes: &[usize]) -> Vec<u8> {
    let mut s = Vec::new();
    for &n in sizes {
        s.extend((n as u32).to_be_bytes());
        s.push(0x65);
        s.resize(s.len() + n - 1, 0xaa);
    }
    s
}

/// The social template's export (1080 × 1920, 8,160 macroblocks, 30 fps ticks), High 4.0.
fn social() -> Measure {
    Measure::from_avcc("mf-ms", &avcc(100, 40, &HIGH_SPS), 8_160, 30).unwrap()
}

fn limit(e: &CoreError) -> (&Value, &Value, &Value, &Value) {
    let d = &e.details;
    (&d["reason"], &d["level"], &d["limit"], &d["accessUnit"])
}

/// Review finding 2 of c172d230a: the measure takes the level and the profile from the stream's
/// own `avcC` record (`profile_idc` at byte 1, `level_idc` at byte 3), so a Main 4.0 record is
/// held to Main's limits. 6E Task 35: a stream past its record's level is not refused but
/// measured on: Main's 4.0 decoder (20 Mb/s through 25 Mbit) underflows on 23 Mb/s, so the
/// level it fits is 4.1, raised by `hrd`.
#[test]
fn the_measure_reads_the_record() {
    assert_eq!(h264_profile(66), Profile::Baseline);
    assert_eq!(h264_profile(77), Profile::Main);
    assert_eq!(h264_profile(100), Profile::High);
    assert_eq!(h264_profile(110), Profile::High10);
    assert_eq!(h264_profile(122), Profile::High422);
    // 23 Mb/s for 15 s: High 4.0 admits it, Main 4.0 does not (the B2 stream).
    let run = |profile_idc, sps: &[u8]| {
        let mut m = Measure::from_avcc("mf-ms", &avcc(profile_idc, 40, sps), 99, 30).unwrap();
        let au = sample(&[23_000_000 / 30 / 8]);
        (0..450).try_for_each(|i| m.sample(i, &au)).unwrap();
        m
    };
    let high = run(100, &HIGH_SPS);
    assert_eq!((high.level(), high.raised_by()), (L40, None));
    let main = run(77, &MAIN_SPS);
    assert_eq!((main.signalled(), main.level()), (L40, L41));
    assert_eq!(main.raised_by(), Some("hrd"));
}

const L40: H264Level = H264Level { idc: 40 };
const L41: H264Level = H264Level { idc: 41 };

/// 6E Task 35 (owner decision 2026-11-28): the measure keeps the smallest level every access
/// unit so far fits. Access unit 0 of 7 Mbit is past High 4.0's MinCR limit for the social frame
/// (6,266,880 bits) and within 4.1's (MinCR 2), so 4.1 from the first sample on; a stream of 2
/// Mbit a frame (60 Mb/s) underflows 4.0's decoder (25 Mb/s through 31.25 Mbit) and fits 4.1's
/// (62.5 Mb/s through 78.125 Mbit). The level never goes back down.
#[test]
fn the_measure_keeps_the_smallest_level_that_fits() {
    let mut m = social();
    m.sample(0, &sample(&[875_000])).unwrap();
    assert_eq!((m.level(), m.raised_by()), (L41, Some("minCr")));
    for i in 1..60 {
        m.sample(i, &sample(&[100])).unwrap();
    }
    assert_eq!(m.level(), L41, "a level once broken stays broken");
    let mut m = social();
    let au = sample(&[250_000]);
    for i in 0..30 {
        m.sample(i, &au).unwrap();
    }
    assert_eq!((m.level(), m.raised_by()), (L41, Some("hrd")));
    let mut m = social();
    m.sample(0, &sample(&[100])).unwrap();
    assert_eq!((m.signalled(), m.level(), m.raised_by()), (L40, L40, None));
    assert_eq!(m.length(), 4);
}

/// 6E Task 35: the measure fails only once no level up to 5.1 fits (`fits: null`, the limit
/// 5.1 broke and where). Access unit 0 of the social frame may hold 384 × 8,160 ÷ 2 = 1,566,720
/// bytes at 5.1 (983,040 ÷ 172 macroblocks a second is less than the frame): one more byte
/// fails, though 5.2 would admit it. A stream of 11 Mbit a frame (330 Mb/s) underflows 5.1's
/// decoder (300 Mb/s through 300 Mbit) after about ten seconds: `limit: hrd`.
#[test]
fn the_measure_fails_past_5_1() {
    social().sample(0, &sample(&[1_566_720])).unwrap();
    let e = social().sample(0, &sample(&[1_566_721])).unwrap_err();
    assert_eq!(
        limit(&e),
        (&json!("level"), &json!("4.0"), &json!("minCr"), &json!(0))
    );
    assert_eq!(e.code, "ENCODE_FAILED");
    assert_eq!(
        (
            &e.details["fits"],
            &e.details["ceiling"],
            &e.details["measuredAccessUnits"]
        ),
        (&Value::Null, &json!("5.1"), &json!(1))
    );
    // The ceiling is the highest level measured; the level that broke last is its own detail
    // (MinCR does not rise with the level, so the two can differ; review of 6E Task 35).
    assert_eq!(e.details["broke"], json!("5.1"));
    assert!(e.message.contains("5.1"), "{}", e.message);
    assert!(e.fix.as_deref().unwrap_or("").contains("av1-web"), "{e:?}");
    let mut m = social();
    let au = sample(&[11_000_000 / 8]);
    let e = (0..400)
        .find_map(|i| m.sample(i, &au).err())
        .expect("an underflow at 5.1");
    let at = e.details["accessUnit"].as_u64().unwrap();
    assert!((250..330).contains(&at), "{e:?}");
    assert_eq!(
        (&e.details["limit"], &e.details["measuredAccessUnits"]),
        (&json!("hrd"), &json!(at + 1))
    );
    assert!(
        e.details["worstSecondBits"].as_u64().unwrap() >= 330_000_000,
        "{e:?}"
    );
    assert!(
        e.message
            .contains(&format!("(measured up to access unit {at})")),
        "{}",
        e.message
    );
}

/// A record whose level is already above 5.1 is held to its own level: nothing lower, and it
/// fails past it.
#[test]
fn a_record_above_5_1_is_its_own_ceiling() {
    let l52 = H264Level { idc: 52 };
    let mut m = Measure::from_avcc("videotoolbox", &avcc(100, 52, &HIGH_SPS), 8_160, 30).unwrap();
    m.sample(0, &sample(&[1_566_721])).unwrap();
    assert_eq!((m.level(), m.raised_by()), (l52, None));
    let e = m.sample(1, &sample(&[2_000_000_000 / 8])).unwrap_err();
    assert_eq!(
        (
            &e.details["fits"],
            &e.details["ceiling"],
            &e.details["level"]
        ),
        (&Value::Null, &json!("5.2"), &json!("5.2"))
    );
    assert_eq!(e.details["broke"], json!("5.2"));
}

/// Review finding 3: a stream whose SPS may code fields (`frame_mbs_only_flag` 0) is refused
/// typed, not measured as frames; so is a record the check cannot read.
#[test]
fn a_field_stream_or_an_unreadable_record_is_refused() {
    let ok = Measure::from_avcc("mf-ms", &avcc(100, 40, &sps(true, true)), 8_160, 30);
    assert!(ok.is_ok(), "{ok:?}");
    let e = Measure::from_avcc("mf-ms", &avcc(100, 40, &sps(false, false)), 8_160, 30).unwrap_err();
    assert_eq!(e.code, "ENCODE_FAILED");
    assert_eq!(
        (
            &e.details["reason"],
            &e.details["level"],
            &e.details["limit"]
        ),
        (&json!("level"), &json!("4.0"), &json!("fields"))
    );
    assert!(e.details.get("fits").is_none(), "{e:?}");
    let refused = |a: &[u8]| {
        let e = Measure::from_avcc("mf-ms", a, 8_160, 30).unwrap_err();
        (e.details["limit"].clone(), e.details["level"].clone())
    };
    assert_eq!(refused(&[1, 100, 0]), (json!("record"), Value::Null));
    // No SPS (a count of 0), a truncated one, and level_idc 45, which Table A-1 lacks.
    let mut none = avcc(100, 40, &HIGH_SPS);
    none[5] = 0xe0;
    assert_eq!(refused(&none), (json!("record"), json!("4.0")));
    assert_eq!(
        refused(&avcc(100, 40, &HIGH_SPS[..5])),
        (json!("record"), json!("4.0"))
    );
    assert_eq!(
        refused(&avcc(100, 45, &HIGH_SPS)),
        (json!("record"), json!("4.5"))
    );
}

/// Review finding 4: each access unit counts NumBytesInNALunit exactly, its SEI included and
/// its 4-byte length prefixes not. Access unit 0 of the social frame may hold 783,360 bytes at
/// High 4.0: an SEI of 40 bytes and a slice of 783,320 (783,368 bytes in the sample) pass, one
/// more byte does not.
#[test]
fn the_count_is_num_bytes_in_nal_units() {
    let at_limit = sample(&[40, 783_320]);
    assert_eq!(at_limit.len(), 783_368);
    assert_eq!(nal_bytes(&at_limit, 4), 783_360);
    let mut m = social();
    m.sample(0, &at_limit).unwrap();
    assert_eq!(m.level(), L40);
    let mut m = social();
    m.sample(0, &sample(&[41, 783_320])).unwrap();
    assert_eq!((m.level(), m.raised_by()), (L41, Some("minCr")));
    let o = level_fit(
        &[AccessUnit {
            dts: 0,
            bits: 8 * 783_361,
        }],
        social().shape,
        H264Level { idc: 40 },
    );
    assert_eq!(
        o.oversize.map(|o| (o.bits, o.limit)),
        Some((6_266_888, 6_266_880))
    );
    // Lengths that do not walk the sample exactly: counted whole.
    assert_eq!(nal_bytes(&[0, 0, 0, 9, 1, 2], 4), 6);
    assert_eq!(nal_bytes(&[0, 0, 0, 2, 1, 2, 0, 0], 4), 8);
    assert_eq!(nal_bytes(&[0, 0, 0, 0, 1], 4), 5);
    assert_eq!(nal_bytes(&[0, 2, 1, 2, 0, 1, 7], 2), 3);
    assert_eq!(nal_bytes(&[], 4), 0);
}

/// Re-check of 7a44c1154, finding 1: the prefix length is the record's `lengthSizeMinusOne`
/// (byte 4's low two bits), not a fixed 4. A record of 2-byte lengths (`0xfd`) and samples of
/// twelve NAL units each (2-byte lengths hold at most 65,535): 783,360 bytes of NAL units pass
/// access unit 0's limit at High 4.0, one more does not.
#[test]
fn the_prefix_length_is_the_records() {
    let mut record = avcc(100, 40, &HIGH_SPS);
    record[4] = 0xfd;
    let two = |last: usize| {
        let mut s = Vec::new();
        for n in [65_535; 11].into_iter().chain([last]) {
            s.extend((n as u16).to_be_bytes());
            s.push(0x65);
            s.resize(s.len() + n - 1, 0xaa);
        }
        s
    };
    let (at_limit, past) = (two(62_475), two(62_476));
    assert_eq!(at_limit.len(), 783_360 + 2 * 12);
    let measure = || Measure::from_avcc("mf-ms", &record, 8_160, 30).unwrap();
    let mut m = measure();
    m.sample(0, &at_limit).unwrap();
    assert_eq!(m.level(), L40);
    let mut m = measure();
    m.sample(0, &past).unwrap();
    assert_eq!((m.level(), m.raised_by()), (L41, Some("minCr")));
}

/// Re-check of 7a44c1154, finding 2: a failure covers the stream only up to where it stopped,
/// and says so: `measuredAccessUnits` and the message's "measured up to access unit".
#[test]
fn a_failure_names_how_much_was_measured() {
    let mut m = social();
    m.sample(0, &sample(&[100])).unwrap();
    let e = m.sample(1, &sample(&[7_000_000])).unwrap_err();
    assert_eq!(e.details["accessUnit"], json!(1));
    assert_eq!(e.details["measuredAccessUnits"], json!(2));
    assert!(
        e.message.contains("(measured up to access unit 1)"),
        "{}",
        e.message
    );
}
