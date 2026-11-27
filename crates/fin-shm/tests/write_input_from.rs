//! `write_input_from` (plan 8C Task 16, Decision 15): a host input streamed into a job's `in/`
//! at its declared length, made new below no link; and `read_checked`, the bounded whole read
//! of a checked file.

use std::io::Read;
use std::path::PathBuf;

use fin_core::CoreError;
use fin_shm::{read_checked, write_input_from};

fn tmp() -> (tempfile::TempDir, PathBuf) {
    let t = tempfile::tempdir().unwrap();
    let root = std::fs::canonicalize(t.path()).unwrap();
    std::fs::create_dir(root.join("in")).unwrap();
    (t, root)
}

fn reason(e: &CoreError) -> &str {
    assert_eq!(e.code, "SHM_REFUSED", "{e:?}");
    e.details["reason"].as_str().unwrap()
}

fn names(dir: &std::path::Path) -> Vec<String> {
    let mut v: Vec<String> = std::fs::read_dir(dir)
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    v.sort();
    v
}

/// A reader that fails after `ok` bytes.
struct Failing {
    ok: usize,
}

impl Read for Failing {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        if self.ok == 0 {
            return Err(std::io::Error::other("the source went away"));
        }
        let n = buf.len().min(self.ok);
        buf[..n].fill(7);
        self.ok -= n;
        Ok(n)
    }
}

#[test]
fn write_input_from_declared_length() {
    let (_t, root) = tmp();
    let dir = root.join("in");
    let bytes: Vec<u8> = (0..3_000_000u32).map(|i| (i % 251) as u8).collect();
    // A longer source: exactly the declared length is written.
    let mut src = std::io::Cursor::new([bytes.clone(), vec![9; 100]].concat());
    write_input_from(&dir, "pcm-0.f32", bytes.len() as u64, &mut src).unwrap();
    assert_eq!(std::fs::read(dir.join("pcm-0.f32")).unwrap(), bytes);

    // A short source is `truncated`, and nothing is left behind.
    let mut short = std::io::Cursor::new(vec![1u8; 10]);
    let e = write_input_from(&dir, "pcm-1.f32", 11, &mut short).unwrap_err();
    assert_eq!(reason(&e), "truncated");
    // A failing source is `io`, nothing left either.
    let e = write_input_from(&dir, "pcm-2.f32", 1 << 21, &mut Failing { ok: 1 << 20 }).unwrap_err();
    assert_eq!(reason(&e), "io");
    assert_eq!(names(&dir), vec!["pcm-0.f32"]);

    // Zero bytes make an empty file.
    write_input_from(&dir, "empty", 0, &mut std::io::empty()).unwrap();
    assert_eq!(std::fs::metadata(dir.join("empty")).unwrap().len(), 0);
}

#[test]
fn write_input_from_refuses_existing() {
    let (_t, root) = tmp();
    let dir = root.join("in");
    std::fs::write(dir.join("artifact-0.json"), b"{}").unwrap();
    let e = write_input_from(&dir, "artifact-0.json", 3, &mut &b"abc"[..]).unwrap_err();
    assert_eq!(reason(&e), "exists");
    // The file there is untouched.
    assert_eq!(std::fs::read(dir.join("artifact-0.json")).unwrap(), b"{}");
    // A name that is not plain is refused before anything is made.
    for bad in ["../x", "a/b", "", ".", ".."] {
        let e = write_input_from(&dir, bad, 1, &mut &b"a"[..]).unwrap_err();
        assert_eq!(reason(&e), "badName", "{bad}");
    }
    #[cfg(unix)]
    {
        // A link planted at the name is refused, never followed.
        std::fs::write(root.join("victim"), b"keep").unwrap();
        std::os::unix::fs::symlink(root.join("victim"), dir.join("pcm-0.f32")).unwrap();
        let e = write_input_from(&dir, "pcm-0.f32", 4, &mut &b"evil"[..]).unwrap_err();
        assert_eq!(reason(&e), "exists");
        assert_eq!(std::fs::read(root.join("victim")).unwrap(), b"keep");
        // A linked `in/` is refused too.
        std::fs::create_dir(root.join("other")).unwrap();
        std::os::unix::fs::symlink(root.join("other"), root.join("in2")).unwrap();
        let e = write_input_from(&root.join("in2"), "x", 1, &mut &b"a"[..]).unwrap_err();
        assert_eq!(reason(&e), "link");
        assert!(names(&root.join("other")).is_empty());
    }
}

#[test]
fn read_checked_is_bounded() {
    let (_t, root) = tmp();
    let f = root.join("in").join("chunk");
    std::fs::write(&f, vec![5u8; 64]).unwrap();
    assert_eq!(read_checked(&f, 64).unwrap(), vec![5u8; 64]);
    assert_eq!(reason(&read_checked(&f, 63).unwrap_err()), "overCap");
}
