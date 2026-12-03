//! The store's removal never follows a symbolic link (8H Task 8, re-review 3): a folder swapped
//! for a link between its listing and its rename is unlinked, its target's files and modes
//! untouched.

#![cfg(unix)]

use std::fs;
use std::os::unix::fs::PermissionsExt;

use super::{remove_tree, set_read_only};

fn mode(p: &std::path::Path) -> u32 {
    fs::symlink_metadata(p).unwrap().permissions().mode() & 0o777
}

#[test]
fn cleanup_never_follows_a_link() {
    let tmp = tempfile::tempdir().unwrap();
    let target = tmp.path().join("target");
    fs::create_dir_all(target.join("sub")).unwrap();
    for f in ["a.txt", "sub/b.txt"] {
        let p = target.join(f);
        fs::write(&p, b"keep").unwrap();
        fs::set_permissions(&p, fs::Permissions::from_mode(0o444)).unwrap();
    }
    let link = tmp.path().join(".tmp-rm-x");
    std::os::unix::fs::symlink(&target, &link).unwrap();
    // The walk refuses the link rather than changing the files it points at.
    assert!(set_read_only(&link, false).is_err());
    assert_eq!(mode(&target.join("a.txt")), 0o444);
    // The delete unlinks it and leaves the target as it was.
    remove_tree(&link);
    assert!(fs::symlink_metadata(&link).is_err(), "the link is gone");
    for f in ["a.txt", "sub/b.txt"] {
        assert_eq!(fs::read(target.join(f)).unwrap(), b"keep");
        assert_eq!(mode(&target.join(f)), 0o444, "{f} keeps its mode");
    }
}

/// Re-review 5: the delete says when what it was given was a link it unlinked (a folder swapped
/// for one after the removal's own check), so the removal fails instead of reporting it gone.
#[test]
fn cleanup_reports_an_unlinked_link() {
    let tmp = tempfile::tempdir().unwrap();
    let target = tmp.path().join("target");
    fs::create_dir_all(&target).unwrap();
    let link = tmp.path().join(".tmp-rm-x");
    std::os::unix::fs::symlink(&target, &link).unwrap();
    assert!(remove_tree(&link), "a link is reported");
    assert!(target.is_dir());
    let real = tmp.path().join(".tmp-rm-y");
    fs::create_dir_all(real.join("sub")).unwrap();
    assert!(!remove_tree(&real), "a folder is not");
    assert!(!real.exists());
}
