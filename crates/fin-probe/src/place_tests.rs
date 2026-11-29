//! `place.rs`: the kinds the limits see, the limits checked before a probe, the bounded staged
//! copy (refused types and sizes leave no staging file; a link on the way is refused).

use super::*;

const PNG: &[u8] = b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR";

#[test]
fn kinds_follow_the_probe_sniff() {
    assert_eq!(kind_of(b"\0\0\0\x18ftypisom"), Ok("media"));
    assert_eq!(kind_of(PNG), Ok("image"));
    assert_eq!(kind_of(b"PK\x03\x04rest"), Ok("lottieTemplate"));
    assert_eq!(kind_of(b"OTTO\0\0"), Ok("font"));
    assert_eq!(kind_of(b"\xEF\xBB\xBF  \n<svg xmlns"), Ok("svg"));
    assert_eq!(kind_of(b"<?xml version"), Ok("svg"));
    assert_eq!(kind_of(b"LUT_3D_SIZE 2\n"), Ok("lut"));
    assert_eq!(kind_of(b"wOFF\0\0"), Err(Some("woff")));
    assert_eq!(kind_of(b"\x7fELF\x02\x01"), Err(None));
    assert_eq!(kind_of(b""), Err(None));
}

#[test]
fn limits_come_from_the_shared_table() {
    // A placed copy (#869): 2 GiB a media file or image.
    assert_eq!(max_bytes(Use::Placed, "media"), Some(2 << 30));
    assert_eq!(max_bytes(Use::Placed, "image"), Some(2 << 30));
    assert_eq!(max_bytes(Use::Placed, "svg"), Some(16 << 20));
    assert_eq!(max_bytes(Use::Placed, "lottieTemplate"), Some(16 << 20));
    assert_eq!(max_bytes(Use::Placed, "font"), Some(READ_LIMIT));
    // A linked file: no limit for a media file or image; an SVG or template is read whole.
    assert_eq!(max_bytes(Use::Linked, "media"), None);
    assert_eq!(max_bytes(Use::Linked, "image"), None);
    assert_eq!(max_bytes(Use::Linked, "svg"), Some(16 << 20));
    assert_eq!(max_bytes(Use::Linked, "lottieTemplate"), Some(16 << 20));
    assert_eq!(max_bytes(Use::Linked, "lut"), Some(READ_LIMIT));
}

/// A sparse file of `size` bytes starting with `head`.
fn sparse(path: &Path, head: &[u8], size: u64) {
    let f = File::create(path).unwrap();
    (&f).write_all(head).unwrap();
    f.set_len(size).unwrap();
}

#[test]
fn check_refuses_past_the_limit_from_the_size_alone() {
    let dir = tempfile::tempdir().unwrap();
    let root = std::fs::canonicalize(dir.path()).unwrap();
    let svg = root.join("big.svg");
    sparse(
        &svg,
        b"<svg xmlns='http://www.w3.org/2000/svg'>",
        (16 << 20) + 1,
    );
    let e = check(None, &svg).unwrap_err();
    assert_eq!(e.code, "ASSET_TOO_LARGE");
    assert_eq!(e.details["kind"], "svg");
    assert_eq!(e.details["size"], (16u64 << 20) + 1);
    assert_eq!(e.details["max"], 16u64 << 20);
    sparse(&svg, b"<svg xmlns='http://www.w3.org/2000/svg'>", 16 << 20);
    assert_eq!(check(Some(&root), &svg).unwrap().kind, "svg");
    // A linked media file or image has no limit (#869): past 2 GiB, 2^32 and 4 GiB.
    for (name, head) in [("big.mp4", &b"\0\0\0\x18ftypisom"[..]), ("big.png", PNG)] {
        let p = root.join(name);
        for size in [(2 << 30) + 1, (1 << 32) + 1, 5 << 30] {
            sparse(&p, head, size);
            assert_eq!(check(Some(&root), &p).unwrap().size, size, "{name}");
        }
    }
    let elf = root.join("tool");
    std::fs::write(&elf, b"\x7fELF\x02\x01\x01\0").unwrap();
    let e = check(None, &elf).unwrap_err();
    assert_eq!(e.code, "ASSET_TYPE_UNSUPPORTED");
    assert!(e.details.get("detected").is_none());
}

#[test]
fn stage_copies_hashes_and_syncs() {
    let dir = tempfile::tempdir().unwrap();
    let root = std::fs::canonicalize(dir.path()).unwrap();
    std::fs::create_dir(root.join("s")).unwrap();
    let src = root.join("s/logo.png");
    let bytes = [PNG, &[7u8; 3000][..]].concat();
    std::fs::write(&src, &bytes).unwrap();
    let dest = root.join("stage");
    let s = stage(&root, &src, &dest).unwrap();
    assert_eq!(s.kind, "image");
    assert_eq!(s.size, bytes.len() as u64);
    assert_eq!(s.blake3, blake3::hash(&bytes).to_hex().to_string());
    assert_eq!(std::fs::read(&dest).unwrap(), bytes);
    // The name is created exclusively: a second stage to it is refused, the first kept.
    assert_eq!(stage(&root, &src, &dest).unwrap_err().code, "IO_ERROR");
    assert_eq!(std::fs::read(&dest).unwrap(), bytes);
}

#[test]
fn stage_refusals_leave_no_staging_file() {
    let dir = tempfile::tempdir().unwrap();
    let root = std::fs::canonicalize(dir.path()).unwrap();
    let big = root.join("big.svg");
    sparse(
        &big,
        b"<svg xmlns='http://www.w3.org/2000/svg'>",
        (16 << 20) + 1,
    );
    let dest = root.join("stage");
    assert_eq!(
        stage(&root, &big, &dest).unwrap_err().code,
        "ASSET_TOO_LARGE"
    );
    assert!(!dest.exists());
    // A placed media file or image keeps 2 GiB (#869), refused from the size before a byte is copied.
    for (name, head, kind) in [
        ("big.mp4", &b"\0\0\0\x18ftypisom"[..], "media"),
        ("big.png", PNG, "image"),
    ] {
        let p = root.join(name);
        sparse(&p, head, (2 << 30) + 1);
        let e = stage(&root, &p, &dest).unwrap_err();
        assert_eq!(
            (e.code.as_str(), &e.details["kind"], &e.details["max"]),
            ("ASSET_TOO_LARGE", &json!(kind), &json!(2u64 << 30))
        );
        assert!(!dest.exists());
    }
    let elf = root.join("tool");
    std::fs::write(&elf, b"\x7fELF\x02\x01\x01\0").unwrap();
    assert_eq!(
        stage(&root, &elf, &dest).unwrap_err().code,
        "ASSET_TYPE_UNSUPPORTED"
    );
    assert!(!dest.exists());
    // A file that grows past its limit while it is copied: refused at the limit, nothing kept.
    let grows = root.join("grows.svg");
    std::fs::write(&grows, [b"<svg>".as_slice(), &[b' '; CHUNK]].concat()).unwrap();
    let g = grows.clone();
    after_first_piece_for_test(&grows, move || {
        let f = OpenOptions::new().write(true).open(&g).unwrap();
        f.set_len((16 << 20) + 4096).unwrap();
    });
    let e = stage(&root, &grows, &dest).unwrap_err();
    assert_eq!(
        (e.code.as_str(), &e.details["kind"]),
        ("ASSET_TOO_LARGE", &json!("svg"))
    );
    assert!(!dest.exists());
}

#[cfg(unix)]
#[test]
fn stage_never_follows_a_link() {
    let dir = tempfile::tempdir().unwrap();
    let root = std::fs::canonicalize(dir.path()).unwrap();
    let outside = tempfile::tempdir().unwrap();
    std::fs::write(outside.path().join("secret.png"), PNG).unwrap();
    // The file itself a link, and a folder on its path a link.
    std::os::unix::fs::symlink(outside.path().join("secret.png"), root.join("x.png")).unwrap();
    std::os::unix::fs::symlink(outside.path(), root.join("d")).unwrap();
    let dest = root.join("stage");
    for p in [root.join("x.png"), root.join("d/secret.png")] {
        let e = stage(&root, &p, &dest).unwrap_err();
        assert_eq!(
            (e.code.as_str(), &e.details["reason"]),
            ("PATH_NOT_ALLOWED", &json!("symlink")),
            "{p:?}"
        );
        assert!(!dest.exists());
    }
}
