use super::*;
use std::os::unix::fs::MetadataExt;

fn three(tmp: &tempfile::TempDir) -> (std::path::PathBuf, std::path::PathBuf, std::path::PathBuf) {
    let (a, b, c) = (
        tmp.path().join("a"),
        tmp.path().join("b"),
        tmp.path().join("c"),
    );
    fs::write(&a, b"a").unwrap();
    fs::write(&b, b"b").unwrap();
    (a, b, c)
}

fn both(a: &Path, b: &Path) -> (Vec<u8>, Vec<u8>) {
    (fs::read(a).unwrap(), fs::read(b).unwrap())
}

#[test]
fn place_once_never_replaces() {
    let tmp = tempfile::tempdir().unwrap();
    let (a, b, c) = three(&tmp);
    assert!(!place_once(&a, &b).unwrap());
    assert_eq!(both(&a, &b), (b"a".to_vec(), b"b".to_vec()));
    assert!(place_once(&a, &c).unwrap());
    assert_eq!(fs::read(&c).unwrap(), b"a");
    assert!(!a.exists());
}

/// Where hard links are refused (SMB, exFAT): the no-replace rename, never a replacement.
#[test]
fn place_once_without_hard_links() {
    let tmp = tempfile::tempdir().unwrap();
    let (a, b, c) = three(&tmp);
    refuse_next_links_for_test(1);
    assert!(!place_once(&a, &b).unwrap());
    assert_eq!(REFUSE_LINKS.with(Cell::get), 0, "the link was tried first");
    assert_eq!(both(&a, &b), (b"a".to_vec(), b"b".to_vec()));
    refuse_next_links_for_test(1);
    assert!(place_once(&a, &c).unwrap());
    assert_eq!(fs::read(&c).unwrap(), b"a");
    assert!(!a.exists());
    assert_eq!(fs::metadata(&c).unwrap().nlink(), 1, "moved, not linked");
}

/// Neither hard links nor the no-replace rename (the last fallback): an existing name is
/// still refused, a free one placed.
#[test]
fn place_once_by_its_last_fallback() {
    let tmp = tempfile::tempdir().unwrap();
    let (a, b, c) = three(&tmp);
    refuse_next_links_for_test(1);
    refuse_next_exclusive_renames_for_test(1);
    assert!(!place_once(&a, &b).unwrap());
    assert_eq!(
        (
            REFUSE_LINKS.with(Cell::get),
            REFUSE_EXCLUSIVE.with(Cell::get)
        ),
        (0, 0),
        "both earlier steps were tried"
    );
    assert_eq!(both(&a, &b), (b"a".to_vec(), b"b".to_vec()));
    refuse_next_links_for_test(1);
    refuse_next_exclusive_renames_for_test(1);
    assert!(place_once(&a, &c).unwrap());
    assert_eq!(fs::read(&c).unwrap(), b"a");
    assert!(!a.exists());
}

/// The last fallback's window: a copy of the same bytes appears under the (content-addressed)
/// name after the check. The rename swaps it for identical bytes: the name still holds its
/// content, whole, and both writers count it as theirs (module docs).
#[test]
fn last_fallback_race_swaps_identical_bytes() {
    let tmp = tempfile::tempdir().unwrap();
    let from = tmp.path().join("tmp");
    fs::write(&from, b"the matte").unwrap();
    let hash = blake3_file(&from).unwrap();
    let to = tmp.path().join(format!("matte-{hash}.mp4"));
    refuse_next_links_for_test(1);
    refuse_next_exclusive_renames_for_test(1);
    between_check_and_rename_for_test(|to: &Path| fs::write(to, b"the matte").unwrap());
    let placed = place_content_once(&from, tmp.path(), "matte-", ".mp4").unwrap();
    assert_eq!(
        placed,
        Placed {
            name: format!("matte-{hash}.mp4"),
            created: true
        }
    );
    assert!(
        BETWEEN.with(|b| b.borrow().is_none()),
        "the racing writer ran"
    );
    assert_eq!(fs::read(&to).unwrap(), b"the matte");
    assert_eq!(blake3_file(&to).unwrap(), hash);
    assert!(!from.exists());
}

#[test]
fn place_content_once_names_by_content_and_reuses_the_same_bytes() {
    let tmp = tempfile::tempdir().unwrap();
    let (one, two) = (tmp.path().join("one"), tmp.path().join("two"));
    fs::write(&one, b"bytes").unwrap();
    fs::write(&two, b"bytes").unwrap();
    let first = place_content_once(&one, tmp.path(), "matte-", ".mp4").unwrap();
    assert_eq!(
        first.name,
        format!("matte-{}.mp4", blake3::hash(b"bytes").to_hex())
    );
    assert!(first.created);
    let again = place_content_once(&two, tmp.path(), "matte-", ".mp4").unwrap();
    assert_eq!(
        again,
        Placed {
            name: first.name.clone(),
            created: false
        }
    );
    assert!(two.exists(), "not moved: the same bytes were there");
    // A server-written file that no longer holds its name's bytes is refused, never reused.
    fs::write(tmp.path().join(&first.name), b"rewritten").unwrap();
    let e = place_content_once(&two, tmp.path(), "matte-", ".mp4").unwrap_err();
    assert_eq!(e.kind(), ErrorKind::InvalidData);
    let e = place_content_once(&two, tmp.path(), "../x", ".mp4").unwrap_err();
    assert_eq!(e.kind(), ErrorKind::InvalidInput);
}

/// SYNC-3: a NAS share that refuses `link()` with `EACCES` has no hard links, as the lease
/// publish already reads it: `write_once` (export, compaction) takes the no-replace rename
/// instead of failing, and still never replaces.
#[test]
fn write_once_where_links_are_refused_with_eacces() {
    let tmp = tempfile::tempdir().unwrap();
    for errno in [libc::EACCES, libc::EPERM, libc::ENOTSUP, libc::ENOSYS] {
        let name = format!("seg-{errno}");
        refuse_next_links_with_for_test(1, errno);
        super::super::write_once(tmp.path(), &name, b"records").unwrap();
        assert_eq!(
            REFUSE_LINKS.with(Cell::get),
            0,
            "{errno}: the link was tried"
        );
        assert_eq!(fs::read(tmp.path().join(&name)).unwrap(), b"records");
        refuse_next_links_with_for_test(1, errno);
        let e = super::super::write_once(tmp.path(), &name, b"other").unwrap_err();
        assert_eq!(e.kind(), ErrorKind::AlreadyExists, "{errno}");
        assert_eq!(fs::read(tmp.path().join(&name)).unwrap(), b"records");
    }
    // A real failure (not "no hard links") is still an error.
    refuse_next_links_with_for_test(1, libc::EIO);
    let e = super::super::write_once(tmp.path(), "seg-eio", b"x").unwrap_err();
    assert_eq!(e.raw_os_error(), Some(libc::EIO));
    assert!(!tmp.path().join("seg-eio").exists());
    let leftovers = fs::read_dir(tmp.path()).unwrap().count();
    assert_eq!(leftovers, 4, "no temp file left behind");
}

/// 7G Decision 9: a workspace file placed as `<stem>-<blake3:16>.<ext>`: the same bytes land on
/// the same name (the second call creates nothing), a name that is no plain file name is
/// refused, other bytes under the name are `InvalidData`.
#[test]
fn place_content_named_is_write_once_by_content() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path().join("assets");
    fs::create_dir(&dir).unwrap();
    let short = |h: &str| format!("logo-{}.svg", &h[..16]);
    let a = tmp.path().join("a");
    fs::write(&a, b"<svg/>").unwrap();
    let first = super::place_content_named(&a, &dir, short).unwrap();
    assert!(first.created);
    assert_eq!(
        first.name,
        short(&super::blake3_file(&dir.join(&first.name)).unwrap())
    );
    let b = tmp.path().join("b");
    fs::write(&b, b"<svg/>").unwrap();
    let again = super::place_content_named(&b, &dir, short).unwrap();
    assert_eq!(
        (again.name.as_str(), again.created),
        (first.name.as_str(), false)
    );
    assert!(b.exists(), "nothing moved when the name was taken");
    for bad in ["", ".hidden", "a/b", "a b"] {
        let e = super::place_content_named(&b, &dir, |_| bad.to_string()).unwrap_err();
        assert_eq!(e.kind(), ErrorKind::InvalidInput, "{bad:?}");
    }
    fs::write(&b, b"<svg>other</svg>").unwrap();
    let e = super::place_content_named(&b, &dir, |_| first.name.clone()).unwrap_err();
    assert_eq!(e.kind(), ErrorKind::InvalidData);
}
