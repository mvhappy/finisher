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

use fin_library::open::{between_leaf_opens, deny_dos_final_path, nt_placed, pretend_contained};
use fin_library::{Expect, OpenError, RawRel, open_for_read};
use win_support::{err, expect_of, junction, read, rel, run, skip, tempdir};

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

/// `expect_of` without its file id (a binding the file system gave none).
fn no_id(root: &Path, r: &RawRel) -> Expect {
    Expect {
        file_id: None,
        ..expect_of(root, r)
    }
}

/// Writes `bytes` to `path` with `like`'s modification time.
fn write_like(path: &Path, bytes: &[u8], like: &Path) {
    fs::write(path, bytes).unwrap();
    let t = fs::metadata(like).unwrap().modified().unwrap();
    let f = fs::OpenOptions::new().write(true).open(path).unwrap();
    f.set_modified(t).unwrap();
}

#[test]
fn a_file_swapped_between_the_two_opens_is_refused() {
    let t = tempdir();
    let root = canon(t.path());
    fs::write(root.join("f.mov"), b"one").unwrap();
    // Another file with the same size and mtime: only the leaf's id tells them apart.
    write_like(&root.join("g.mov"), b"two", &root.join("f.mov"));
    let expect = no_id(&root, &rel("f.mov"));
    let (g, f) = (root.join("g.mov"), root.join("f.mov"));
    between_leaf_opens(move || fs::rename(g, f).unwrap());
    let got = err(contained(&root, &rel("f.mov"), &expect));
    assert!(matches!(got, OpenError::Changed), "{got:?}");
    // Unswapped, the same facts open the file now there.
    let now = no_id(&root, &rel("f.mov"));
    assert_eq!(read(contained(&root, &rel("f.mov"), &now).unwrap()), b"two");
}

#[test]
fn a_folder_swapped_for_a_junction_between_the_two_opens_is_refused() {
    let t = tempdir();
    let root = canon(t.path());
    fs::create_dir_all(root.join("d")).unwrap();
    fs::create_dir_all(root.join("other")).unwrap();
    fs::write(root.join("d/f.mov"), b"one").unwrap();
    write_like(&root.join("other/f.mov"), b"two", &root.join("d/f.mov"));
    let expect = no_id(&root, &rel("d/f.mov"));
    let r2 = root.clone();
    between_leaf_opens(move || {
        fs::rename(r2.join("d"), r2.join("d0")).unwrap();
        junction(&r2.join("d"), &r2.join("other"));
    });
    let got = err(contained(&root, &rel("d/f.mov"), &expect));
    assert!(matches!(got, OpenError::NameSurrogate), "{got:?}");
}

/// Makes `dir` (new, empty) case-sensitive: `false` where this Windows cannot, or where two
/// names differing only in case still collide in it (on some hosts `setCaseSensitiveInfo`
/// succeeds and a sibling of another case does not: #870's Windows 11 run, `mklink /J A a` →
/// "file already exists"). Any other failure of the probe fails the test.
fn case_sensitive(dir: &Path) -> bool {
    fs::create_dir(dir).unwrap();
    let d = dir.to_str().unwrap();
    if run("fsutil.exe", &["file", "setCaseSensitiveInfo", d, "enable"]).is_none() {
        return false;
    }
    fs::create_dir(dir.join("probe")).unwrap();
    let coexist = match fs::create_dir(dir.join("PROBE")) {
        Ok(()) => {
            fs::remove_dir(dir.join("PROBE")).unwrap();
            true
        }
        Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => false,
        Err(e) => panic!("{}: {e}", dir.join("PROBE").display()),
    };
    fs::remove_dir(dir.join("probe")).unwrap();
    coexist
}

#[test]
fn a_junction_to_a_sibling_of_another_case_is_refused_without_an_id() {
    let t = tempdir();
    let root = canon(t.path());
    if !case_sensitive(&root.join("cs")) {
        return skip(
            "a_junction_to_a_sibling_of_another_case_is_refused_without_an_id",
            "no case-sensitive folder here (fsutil setCaseSensitiveInfo, or names differing in case collide)",
        );
    }
    fs::create_dir(root.join("cs/a")).unwrap();
    fs::write(root.join("cs/a/f.mov"), b"lower").unwrap();
    junction(&root.join("cs").join("A"), &root.join("cs").join("a"));
    let real = rel("cs/a/f.mov");
    // `A` is a junction: only the final path's case shows it.
    let got = err(contained(&root, &rel("cs/A/f.mov"), &no_id(&root, &real)));
    assert!(matches!(got, OpenError::NameSurrogate), "{got:?}");
    // With the binding's id the file reached is the bound one.
    let f = contained(&root, &rel("cs/A/f.mov"), &expect_of(&root, &real)).unwrap();
    assert_eq!(read(f), b"lower");
}

#[test]
fn a_path_spelled_in_another_case_opens_with_an_id() {
    let t = tempdir();
    let root = canon(t.path());
    fs::create_dir(root.join("Sub")).unwrap();
    fs::write(root.join("Sub/f.mov"), b"sub").unwrap();
    let r = rel("Sub/f.mov");
    let f = contained(&root, &rel("sub/f.mov"), &expect_of(&root, &r)).unwrap();
    assert_eq!(read(f), b"sub");
    let got = err(contained(&root, &rel("sub/f.mov"), &no_id(&root, &r)));
    assert!(matches!(got, OpenError::NameSurrogate), "{got:?}");
    // The drive letter's case is never a folder's: a lower-case one opens without an id.
    let s = root.to_string_lossy().into_owned();
    let lower = PathBuf::from(format!("{}{}", s[..1].to_lowercase(), &s[1..]));
    let f = contained(&lower, &r, &no_id(&root, &r)).unwrap();
    assert_eq!(read(f), b"sub");
}

/// GitHub's Windows runner refused a contained worker the final path with the DOS volume name
/// (#870): every check above holds with the NT final path under the requested volume part.
#[test]
fn every_contained_check_holds_with_the_dos_volume_name_refused() {
    deny_dos_final_path(true);
    let before = nt_placed();
    a_plain_source_opens_by_its_full_path();
    a_source_behind_a_junction_above_it_is_refused();
    a_source_that_is_itself_a_link_is_refused();
    a_contained_open_refuses_as_the_walk_does();
    a_file_swapped_between_the_two_opens_is_refused();
    a_folder_swapped_for_a_junction_between_the_two_opens_is_refused();
    a_junction_to_a_sibling_of_another_case_is_refused_without_an_id();
    a_path_spelled_in_another_case_opens_with_an_id();
    let placed = nt_placed() - before;
    deny_dos_final_path(false);
    assert!(placed > 0, "no open was placed by its NT final path");
}
