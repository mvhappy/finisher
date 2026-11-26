//! The environment a hardware encoder's quality check speaks for (6E Task 30, #285, #391,
//! #392): a digest of the encoder adapter's full driver version and the OS build, carried as
//! `envId` on the capability row, the check and the plan's qualified encoder.

use fin_media::backend::VendorClass;
use fin_media::jobs::{EncoderCaps, EncoderCheck, QualifiedEncoder, env_id, umd_version};

fn hex16(s: &str) -> bool {
    s.len() == 16
        && s.bytes()
            .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
}

#[test]
fn the_digest_is_16_lowercase_hex() {
    for d in [None, Some("32.0.32015.7029")] {
        let id = env_id(d, "22631.4317");
        assert!(hex16(&id), "{id}");
        // Stable: the same inputs give the same digest.
        assert_eq!(id, env_id(d, "22631.4317"));
    }
}

#[test]
fn a_driver_build_changes_the_digest() {
    // #392: the full user-mode driver version, not its major.
    assert_ne!(
        env_id(Some("32.0.32015.7029"), "22631.4317"),
        env_id(Some("32.0.32015.7030"), "22631.4317")
    );
}

#[test]
fn an_update_build_revision_changes_the_digest() {
    // #391: a cumulative update (another UBR) may change the inbox MFTs.
    assert_ne!(
        env_id(Some("32.0.32015.7029"), "22631.4317"),
        env_id(Some("32.0.32015.7029"), "22631.4391")
    );
}

#[test]
fn an_absent_driver_is_not_an_empty_one() {
    assert_ne!(env_id(None, "x"), env_id(Some(""), "x"));
    // Parts never run together.
    assert_ne!(env_id(Some("a"), "b"), env_id(Some("ab"), ""));
    assert_ne!(env_id(Some(""), "ab"), env_id(Some("a"), "b"));
}

#[test]
fn the_umd_version_is_four_16_bit_parts() {
    let v = (32u64 << 48) | (32015 << 16) | 7029;
    assert_eq!(umd_version(v), "32.0.32015.7029");
    assert_eq!(umd_version(u64::MAX), "65535.65535.65535.65535");
}

#[test]
fn env_id_is_optional_on_the_wire() {
    // Additive (fin-node and the worker ship together; an older file or answer has none).
    let row = serde_json::json!({
        "backend": "videotoolbox", "class": "os", "codec": "h264", "hw": true, "intraOnly": false,
    });
    let caps: EncoderCaps = serde_json::from_value(row.clone()).unwrap();
    assert_eq!(caps.env_id, None);
    assert!(!serde_json::to_string(&caps).unwrap().contains("envId"));
    let mut with = row;
    with["envId"] = "0123456789abcdef".into();
    let caps: EncoderCaps = serde_json::from_value(with).unwrap();
    assert_eq!(caps.env_id.as_deref(), Some("0123456789abcdef"));

    let check = serde_json::json!({
        "backend": "videotoolbox", "class": "os", "codec": "h264", "pass": true,
        "fps": 300, "frames": 60, "bytes": 1000,
    });
    let c: EncoderCheck = serde_json::from_value(check.clone()).unwrap();
    assert_eq!((c.env_id, c.class), (None, VendorClass::Os));
    let mut with = check;
    with["envId"] = "0123456789abcdef".into();
    let c: EncoderCheck = serde_json::from_value(with).unwrap();
    assert_eq!(c.env_id.as_deref(), Some("0123456789abcdef"));

    // `QualifiedEncoder` refuses unknown fields: `envId` is one of its own.
    let q = serde_json::json!({
        "backend": "videotoolbox", "codec": "h264", "checkVersion": 3, "psnr": 50.0, "ssim": 0.99,
    });
    let p: QualifiedEncoder = serde_json::from_value(q.clone()).unwrap();
    assert_eq!(p.env_id, None);
    assert!(!serde_json::to_string(&p).unwrap().contains("envId"));
    let mut with = q;
    with["envId"] = "0123456789abcdef".into();
    let p: QualifiedEncoder = serde_json::from_value(with).unwrap();
    assert_eq!(p.env_id.as_deref(), Some("0123456789abcdef"));
}
