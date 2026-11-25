//! `open.rs`: the no-`openat2` walk refuses a symlink at every level; a path outside the root
//! or with `..` is refused.
use super::*;

#[cfg(unix)]
#[test]
fn the_walk_refuses_symlinks_at_every_level() {
    use std::os::unix::ffi::OsStringExt;
    use std::os::unix::fs::symlink;
    let t = tempfile::tempdir().unwrap();
    let root = t.path().join("root");
    std::fs::create_dir_all(root.join("sub")).unwrap();
    std::fs::write(root.join("sub/a.txt"), b"a").unwrap();
    std::fs::write(t.path().join("secret"), b"s").unwrap();
    symlink(t.path().join("secret"), root.join("sub/link")).unwrap();
    symlink(root.join("sub"), root.join("dirlink")).unwrap();
    symlink("/nonexistent", root.join("dangling")).unwrap();
    let dir = File::open(&root).unwrap();
    let walk = |rel: &str| sys::walk(&dir, Path::new(rel)).map_err(sys::refused);
    assert!(walk("sub/a.txt").is_ok());
    for rel in ["sub/link", "dirlink/a.txt", "dangling"] {
        assert!(
            matches!(walk(rel), Err(Refused::Outside("symlink"))),
            "{rel}: {:?}",
            walk(rel)
        );
    }
    // A FIFO opens at once (to be refused as not a file); a file is not a folder.
    let fifo = std::ffi::CString::new(root.join("fifo").into_os_string().into_vec()).unwrap();
    // SAFETY: a NUL-terminated path.
    assert_eq!(unsafe { libc::mkfifo(fifo.as_ptr(), 0o600) }, 0);
    let opened = walk("fifo").unwrap();
    assert!(matches!(regular(opened), Err(Refused::NotAFile)));
    let through = walk("sub/a.txt/b").unwrap_err();
    assert!(matches!(through, Refused::Io(e) if e.raw_os_error() == Some(libc::ENOTDIR)));
}

#[test]
fn a_path_outside_or_with_dot_dot_is_refused() {
    let t = tempfile::tempdir().unwrap();
    let root = t.path().join("root");
    std::fs::create_dir_all(&root).unwrap();
    std::fs::write(t.path().join("x"), b"x").unwrap();
    for p in [t.path().join("x"), root.join("..").join("x")] {
        assert!(
            matches!(open_beneath(&root, &p), Err(Refused::Outside(_))),
            "{p:?}"
        );
    }
    assert!(matches!(open_beneath(&root, &root), Err(Refused::NotAFile)));
}
