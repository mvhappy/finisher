//! The H.264 level an export's mux measures and writes (6E Tasks 33 and 35; owner decision
//! 2026-11-28: an export signals the smallest level its stream fits, and fails only when no
//! level up to 5.1 fits). A scripted encoder stands in for Media Foundation's and
//! VideoToolbox's (the mux treats them alike): three seconds of the social template (1080 ×
//! 1920 at 30 fps, High 4.0, a keyframe every 60 frames), its SPS and PPS in band before each
//! keyframe's slice as Media Foundation gives them.

use std::fs::File;

use fin_codecs::fit::sps_levels;
use fin_container::CodecConfig;
use fin_media::export::fit::H264Level;

use super::*;
use crate::media::render_level::{LevelWritten, report_level};

const L40: H264Level = H264Level { idc: 40 };
const L41: H264Level = H264Level { idc: 41 };

/// The social export of a scripted stream: `level` in its record and in-band SPSs, packet `n`
/// of `sizes[n]` bytes; the result and the file's bytes (when written).
fn scripted(level: u8, sizes: Vec<usize>) -> (Result<VideoOut, JobError>, Option<Vec<u8>>) {
    let t = fixture("social-9x16-1080p").unwrap();
    let size = Size::new(1080, 1920);
    let cfg = export_config(t, size, Rational::from_int(30), RenderPurpose::Export).unwrap();
    let (j, r) = (job(), range(3));
    let m = mux(&j.job, &r, None);
    let script = H264Script {
        profile_idc: 100,
        level_idc: level,
        sizes,
        in_band: true,
    };
    let fake = FakeEncoderBackend::new("mf-ms", false, &[VideoCodec::H264]).scripting(script);
    let caps = probe(vec![fake.arc()]);
    let mut src = Pattern::new(size, r.frames);
    let out = export(&caps, &cfg, &m, &mut src, &mut Ctl::default(), None);
    (out, std::fs::read(&m.path).ok())
}

/// `(AVCLevelIndication, the record's SPS level_idc)` and every in-band SPS's `level_idc`, in
/// decode order.
fn levels(bytes: &[u8]) -> ((u8, u8), Vec<u8>) {
    let path = tempfile::NamedTempFile::new().unwrap();
    std::fs::write(path.path(), bytes).unwrap();
    let d = Demuxer::open(File::open(path.path()).unwrap(), &Limits::default()).unwrap();
    let v = d.video().unwrap();
    let CodecConfig::Avc { avcc } = &v.config else {
        panic!("not avcC: {:?}", v.config);
    };
    assert_eq!(avcc[8] & 0x1f, 7, "the record's first set is an SPS");
    let mut in_band = Vec::new();
    for i in 0..v.sample_count() {
        let s = v.sample(i).unwrap();
        let data = &bytes[s.offset as usize..(s.offset + u64::from(s.size)) as usize];
        in_band.extend(sps_levels(data, 4).unwrap().into_iter().map(|(_, l)| l));
    }
    ((avcc[3], avcc[11]), in_band)
}

/// A stream whose first IDR (7 Mbit) is past High 4.0's MinCR limit for access unit 0
/// (6,266,880 bits) and within 4.1's is written as 4.1: in the `avcC` record, its SPS and both
/// in-band SPSs (the keyframes at 0 and 60); the result names the levels and the limit broken.
#[test]
fn export_signals_the_smallest_level_it_fits() {
    let (out, bytes) = scripted(40, vec![875_000, 6_250]);
    let e = out.unwrap().encoded;
    let want = LevelWritten {
        written: L41,
        signalled: L40,
        raised_by: Some("minCr"),
    };
    assert_eq!(e.level, Some(want));
    assert_eq!(levels(&bytes.unwrap()), ((41, 41), vec![41, 41]));
}

/// A stream within its level keeps it: nothing is patched, no warning.
#[test]
fn export_within_its_level_keeps_it() {
    let (out, bytes) = scripted(40, vec![6_250]);
    let e = out.unwrap().encoded;
    assert_eq!(e.level.map(|l| (l.written, l.raised_by)), Some((L40, None)));
    assert_eq!(levels(&bytes.unwrap()), ((40, 40), vec![40, 40]));
    let (level, warning) = report_level(Some(L40), e.level.as_ref());
    assert_eq!((level, warning.map(|w| w.code)), (Some(L40), None));
}

/// A first IDR past 5.1's MinCR limit for the social frame (1,566,720 bytes) fails the export
/// at access unit 0, `fits: null`, and leaves no file.
#[test]
fn export_past_5_1_fails() {
    let (out, bytes) = scripted(40, vec![1_600_000, 6_250]);
    let e = out.unwrap_err();
    assert_eq!(e.code, "ENCODE_FAILED", "{e:?}");
    let d = &e.details;
    assert_eq!(
        (&d["reason"], &d["level"], &d["fits"], &d["ceiling"]),
        (&json!("level"), &json!("4.0"), &json!(null), &json!("5.1")),
        "{e:?}"
    );
    assert_eq!(
        (&d["limit"], &d["accessUnit"], &d["measuredAccessUnits"]),
        (&json!("minCr"), &json!(0), &json!(1))
    );
    assert!(bytes.is_none(), "no file");
}

/// The level is the only thing patched: the file raised from 4.0 to 4.1 is byte-equal to the
/// one the same stream makes when the encoder signals 4.1 itself (which fits it, so nothing is
/// patched there), and differs from the stream as encoded in exactly the four level bytes.
#[test]
fn in_band_sps_patch_leaves_the_rest_byte_equal() {
    let sizes = vec![875_000, 6_250];
    let (raised, a) = scripted(40, sizes.clone());
    let (kept, b) = scripted(41, sizes);
    assert_eq!(raised.unwrap().encoded.level.unwrap().written, L41);
    assert_eq!(kept.unwrap().encoded.level.unwrap().raised_by, None);
    let (a, b) = (a.unwrap(), b.unwrap());
    assert_eq!(a.len(), b.len());
    assert!(a == b, "the raised file differs from the one signalled 4.1");
}

/// `LEVEL_RAISED {derived, written, limit}` is a typed warning of the catalogue, raised only
/// above the template's derived level; an export without an H.264 level reports the derived
/// one (none for AV1) and no warning.
#[test]
fn level_raised_warning_is_typed() {
    let written = LevelWritten {
        written: L41,
        signalled: L40,
        raised_by: Some("minCr"),
    };
    let (level, warning) = report_level(Some(L40), Some(&written));
    assert_eq!(level, Some(L41));
    let w = warning.expect("a warning");
    assert_eq!(w.code, "LEVEL_RAISED");
    assert_eq!(
        w.details,
        json!({ "derived": "4.0", "written": "4.1", "limit": "minCr" })
    );
    let row = fin_errors::find("LEVEL_RAISED").expect("a catalogue row");
    (row.check)(&w.details).unwrap();
    assert!(!row.open);
    assert!((row.check)(&json!({ "derived": "4.0" })).is_err());
    assert!(w.fix.unwrap().contains("av1-web"));
    // The encoder's record above the derived level: raised by the record.
    let own = LevelWritten {
        raised_by: None,
        ..written
    };
    let (_, w) = report_level(Some(L40), Some(&own));
    let w = w.unwrap();
    assert_eq!(w.details["limit"], json!("record"));
    // Nothing was measured against the derived level: the warning says the encoder signalled
    // it, not that the stream breaks it (review of 6E Task 35).
    assert!(w.message.contains("signals level 4.1"), "{}", w.message);
    assert!(!w.message.contains("breaks"), "{}", w.message);
    assert_eq!(
        report_level(Some(L41), Some(&written)).1.map(|w| w.code),
        None
    );
    assert_eq!(report_level(None, None), (None, None));
    assert_eq!(report_level(Some(L40), None), (Some(L40), None));
}
