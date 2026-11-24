//! `open_absolute` (#583): a file named by an absolute path, opened as the look worker opens a
//! manifest's original (its directory the root, its name the one component), checked against the
//! recorded size, mtime and id with no device (the handle must be on the directory's volume).
// Tests build and inspect trees by path; never a library reader (`scripts/clippy-allow.json`).
#![allow(clippy::disallowed_methods)]
#![cfg(any(unix, windows))]

#[cfg(unix)]
mod support;
#[cfg(windows)]
mod win_support;

use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};

use fin_library::{AbsoluteOpenError, Expect, OpenError, open_absolute};

/// What a manifest records of the file at `path`: its size, mtime and id, no device.
fn recorded(path: &Path) -> Expect {
    #[cfg(unix)]
    let e = support::expect_of(path);
    #[cfg(windows)]
    let e = win_support::expect_of(
        path.parent().unwrap(),
        &win_support::rel(path.file_name().unwrap().to_str().unwrap()),
    );
    Expect { dev: None, ..e }
}

fn tempdir() -> tempfile::TempDir {
    #[cfg(windows)]
    return win_support::tempdir();
    #[cfg(unix)]
    tempfile::tempdir().unwrap()
}

fn file(dir: &Path, name: &str, bytes: &[u8]) -> PathBuf {
    let p = dir.join(name);
    fs::write(&p, bytes).unwrap();
    p
}

fn changed(r: Result<fs::File, AbsoluteOpenError>) -> bool {
    matches!(r, Err(AbsoluteOpenError::Open(OpenError::Changed)))
}

#[test]
fn the_recorded_file_opens() {
    let t = tempdir();
    let p = file(t.path(), "face.ttf", b"font bytes");
    let mut f = open_absolute(&p, &recorded(&p), false).unwrap();
    let mut v = Vec::new();
    f.read_to_end(&mut v).unwrap();
    assert_eq!(v, b"font bytes");
}

#[test]
fn another_size_mtime_or_id_is_changed() {
    let t = tempdir();
    let p = file(t.path(), "face.ttf", b"font bytes");
    let e = recorded(&p);
    assert!(changed(open_absolute(
        &p,
        &Expect {
            size: e.size + 1,
            ..e.clone()
        },
        false
    )));
    assert!(changed(open_absolute(
        &p,
        &Expect {
            mtime_ns: e.mtime_ns + 1,
            ..e.clone()
        },
        false
    )));
    let mut id = e.file_id.clone().expect("this host's opener reads an id");
    id[0] ^= 1;
    assert!(changed(open_absolute(
        &p,
        &Expect {
            file_id: Some(id),
            ..e.clone()
        },
        false
    )));
    // The id compared whole: a byte of a 128-bit id's high half differing (#583, ReFS: what
    // Node's 64-bit index cannot see) is another file.
    #[cfg(windows)]
    {
        let mut high = e.file_id.clone().unwrap();
        assert_eq!(high.len(), 16);
        high[15] ^= 0x80;
        assert!(changed(open_absolute(
            &p,
            &Expect {
                file_id: Some(high),
                ..e.clone()
            },
            false
        )));
    }
    // A record without an id is matched by size and mtime (Decision 22).
    assert!(open_absolute(&p, &Expect { file_id: None, ..e }, false).is_ok());
}

#[test]
fn a_link_is_refused() {
    let t = tempdir();
    let target = file(t.path(), "real.ttf", b"font bytes");
    let link = t.path().join("link.ttf");
    #[cfg(unix)]
    std::os::unix::fs::symlink(&target, &link).unwrap();
    #[cfg(windows)]
    if std::os::windows::fs::symlink_file(&target, &link).is_err() {
        eprintln!("skipped: no symlink privilege");
        return;
    }
    let got = open_absolute(&link, &recorded(&target), false);
    assert!(
        matches!(got, Err(AbsoluteOpenError::Open(OpenError::NameSurrogate))),
        "{got:?}"
    );
}

#[test]
fn a_relative_path_or_none_is_refused() {
    let e = Expect {
        size: 1,
        mtime_ns: 1,
        file_id: None,
        dev: None,
    };
    let got = open_absolute(Path::new("face.ttf"), &e, false);
    assert!(
        matches!(got, Err(AbsoluteOpenError::NotAbsolute)),
        "{got:?}"
    );
    #[cfg(unix)]
    let root = Path::new("/");
    #[cfg(windows)]
    let root = Path::new("C:\\");
    let got = open_absolute(root, &e, false);
    assert!(matches!(got, Err(AbsoluteOpenError::NoFile)), "{got:?}");
}

#[cfg(unix)]
#[test]
fn a_name_that_is_not_utf8_is_refused() {
    use std::os::unix::ffi::OsStrExt;
    let p = Path::new("/tmp").join(std::ffi::OsStr::from_bytes(b"f\xff.ttf"));
    let e = Expect {
        size: 1,
        mtime_ns: 1,
        file_id: None,
        dev: None,
    };
    let got = open_absolute(&p, &e, false);
    assert!(matches!(got, Err(AbsoluteOpenError::NotUtf8)), "{got:?}");
}
