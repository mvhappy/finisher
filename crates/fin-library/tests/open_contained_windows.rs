//! The safe opener inside an AppContainer (#870): the container is granted a source file and
//! none of the folders above it, so the root's open is refused and the file is opened by its
//! full path (`open::windows::leaf`). The container is pretended (`pretend_contained`: the root
//! is never opened); the real one is `fin-workers`' `media_sandbox_windows`.
// Tests build and inspect trees by path; never a library reader (`clippy-allow.json`).
#![allow(clippy::disallowed_methods)]
#![cfg(windows)]

mod win_support;

use std::fs;
use std::path::{Path, PathBuf};

use fin_library::open::pretend_contained;
use fin_library::{Expect, OpenError, RawRel, open_for_read};
use win_support::{err, expect_of, junction, read, rel, skip, tempdir};

/// `p` resolved, in the drive form (`C:\…`) `mklink` takes: the host spells bindings so.
fn canon(p: &Path) -> PathBuf {
    let c = fs::canonicalize(p).unwrap();
    let s = c.to_string_lossy();
    PathBuf::from(s.strip_prefix(r"\\?\").unwrap_or(&s).to_owned())
}

/// `open_for_read` as a contained worker runs it.
fn contained(root: &Path, r: &RawRel, expect: &Expect) -> Result<fs::File, OpenError> {
    pretend_contained(true);
    let got = open_for_read(root, r, expect, false);
    pretend_contained(false);
    got
}

fn any(size: u64) -> Expect {
    Expect {
        size,
        mtime_ns: 0,
        file_id: None,
        dev: None,
    }
}

#[test]
fn a_plain_source_opens_by_its_full_path() {
    let t = tempdir();
    let root = canon(t.path());
    fs::create_dir(root.join("clips")).unwrap();
    fs::write(root.join("clips/a.mov"), b"clip bytes").unwrap();
    // One component below its folder, as a manifest's original is split; and a deeper chain.
    let dir = root.join("clips");
    let f = contained(&dir, &rel("a.mov"), &expect_of(&dir, &rel("a.mov"))).unwrap();
    assert_eq!(read(f), b"clip bytes");
    let r = rel("clips/a.mov");
    let f = contained(&root, &r, &expect_of(&root, &r)).unwrap();
    assert_eq!(read(f), b"clip bytes");
}

#[test]
fn a_source_behind_a_junction_above_it_is_refused() {
    let t = tempdir();
    let root = canon(t.path());
    fs::create_dir(root.join("real")).unwrap();
    fs::write(root.join("real/f.mov"), b"inside").unwrap();
    junction(&root.join("via"), &root.join("real"));
    let via = root.join("via");
    let expect = expect_of(&root, &rel("real/f.mov"));
    // The root itself reached through the junction: unconfined, the root is resolved as given.
    assert!(open_for_read(&via, &rel("f.mov"), &expect, false).is_ok());
    let got = err(contained(&via, &rel("f.mov"), &expect));
    assert!(matches!(got, OpenError::NameSurrogate), "{got:?}");
    // The junction inside the chain.
    let got = err(contained(&root, &rel("via/f.mov"), &expect));
    assert!(matches!(got, OpenError::NameSurrogate), "{got:?}");
    // A junction higher up.
    fs::create_dir_all(root.join("top/deep")).unwrap();
    fs::write(root.join("top/deep/g.mov"), b"deep").unwrap();
    junction(&root.join("up"), &root.join("top"));
    let deep = root.join("up").join("deep");
    let got = err(contained(&deep, &rel("g.mov"), &any(4)));
    assert!(matches!(got, OpenError::NameSurrogate), "{got:?}");
}

#[test]
fn a_source_that_is_itself_a_link_is_refused() {
    let t = tempdir();
    let root = canon(t.path());
    let outside = tempdir();
    let outside = canon(outside.path());
    fs::write(outside.join("o.mov"), b"outside").unwrap();
    // A junction as the file.
    junction(&root.join("j"), &outside);
    let got = err(contained(&root, &rel("j"), &any(7)));
    assert!(matches!(got, OpenError::NameSurrogate), "{got:?}");
    match std::os::windows::fs::symlink_file(outside.join("o.mov"), root.join("l.mov")) {
        Ok(()) => {
            let got = err(contained(&root, &rel("l.mov"), &any(7)));
            assert!(matches!(got, OpenError::NameSurrogate), "{got:?}");
        }
        Err(_) => skip(
            "a_source_that_is_itself_a_link_is_refused",
            "file symlinks need Developer Mode or SeCreateSymbolicLinkPrivilege",
        ),
    }
}

#[test]
fn a_contained_open_refuses_as_the_walk_does() {
    let t = tempdir();
    let root = canon(t.path());
    fs::write(root.join("f.mov"), b"one").unwrap();
    fs::write(root.join("g.mov"), b"two").unwrap();
    fs::create_dir(root.join("d")).unwrap();
    let good = expect_of(&root, &rel("f.mov"));
    // Another file's facts, a directory, a file that is gone, one with a stub: as unconfined.
    let got = err(contained(&root, &rel("g.mov"), &good));
    assert!(matches!(got, OpenError::Changed), "{got:?}");
    let got = err(contained(&root, &rel("d"), &any(0)));
    assert!(matches!(got, OpenError::Changed), "{got:?}");
    let got = err(contained(&root, &rel("gone.mov"), &any(0)));
    assert!(matches!(got, OpenError::NotFound), "{got:?}");
    fs::write(root.join("s.mov.nextcloud"), b"").unwrap();
    let got = err(contained(&root, &rel("s.mov"), &any(0)));
    assert!(matches!(got, OpenError::CloudOnly), "{got:?}");
    // Another volume's device in the facts.
    let mut elsewhere = good.clone();
    elsewhere.dev = Some("00000000deadbeef".into());
    let got = err(contained(&root, &rel("f.mov"), &elsewhere));
    assert!(matches!(got, OpenError::Changed), "{got:?}");
    assert_eq!(
        read(contained(&root, &rel("f.mov"), &good).unwrap()),
        b"one"
    );
}
