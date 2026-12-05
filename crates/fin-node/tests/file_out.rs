//! An export's outputs (`src/plugin_files/out.rs`, 8L Task 6, Decision 6): after the plugin's
//! process exited, each file the answer declares is opened in `out/` by fin-shm's rule 1 (no link
//! at any component, a regular file with one link), is the declared size, has an extension of a
//! declared `produces` type and is hashed while read; nothing else may be in `out/`. Each refusal
//! is `FILE_OUTPUT_INVALID {file, reason}`, one case per reason. The crate is a napi `cdylib`, so
//! this includes the napi-free module.

// Tests build and inspect temporary trees by path; none is a library reader.
#![allow(clippy::disallowed_methods)]

#[path = "../src/plugin_files/out.rs"]
mod out;

use std::fs;
use std::path::PathBuf;

use fin_plugin_api::protocol::FileOutput;
use out::{Held, check_outputs, file_is, file_matches};

const VTT: &str = "WEBVTT\n\n00:00.000 --> 00:01.000\nhello\n";

struct Fx {
    _tmp: tempfile::TempDir,
    /// A job's `out/`, under a canonical `jobs/<id>/`.
    out: PathBuf,
}

fn fx() -> Fx {
    let tmp = tempfile::tempdir().unwrap();
    let base = dunce::canonicalize(tmp.path()).unwrap();
    let out = base.join("jobs").join("01job").join("out");
    fs::create_dir_all(&out).unwrap();
    Fx { _tmp: tmp, out }
}

fn vtt() -> Vec<String> {
    vec!["text/vtt".into()]
}

fn declared(name: &str, bytes: usize) -> FileOutput {
    FileOutput {
        name: name.into(),
        media_type: "text/vtt".into(),
        bytes: bytes as u64,
    }
}

/// The refusal's `(file, reason)`, after checking its code.
fn refused(e: fin_core::CoreError) -> (String, String) {
    assert_eq!(e.code, "FILE_OUTPUT_INVALID", "{e:?}");
    // Never a server path in the message.
    assert!(!e.message.contains('/'), "{}", e.message);
    (
        e.details["file"].as_str().unwrap_or_default().to_string(),
        e.details["reason"].as_str().unwrap_or_default().to_string(),
    )
}

#[test]
fn outputs_checked_after_exit_pass_and_hash() {
    let f = fx();
    fs::write(f.out.join("subs.vtt"), VTT).unwrap();
    fs::write(f.out.join("more.vtt"), "WEBVTT\n").unwrap();
    let files = [declared("subs.vtt", VTT.len()), declared("more.vtt", 7)];
    let got = check_outputs(&f.out, &files, &vtt(), &[]).unwrap();
    assert_eq!(got.len(), 2);
    assert_eq!(got[0].name, "subs.vtt");
    assert_eq!(got[0].media_type, "text/vtt");
    assert_eq!(got[0].bytes, VTT.len() as u64);
    assert_eq!(
        got[0].blake3.as_deref(),
        Some(blake3::hash(VTT.as_bytes()).to_hex().as_str())
    );
    assert_eq!(got[1].name, "more.vtt");
    // Checking reads only: both are still there.
    assert!(f.out.join("subs.vtt").is_file() && f.out.join("more.vtt").is_file());
}

#[cfg(unix)]
#[test]
fn outputs_checked_after_exit_link() {
    let f = fx();
    let elsewhere = f.out.parent().unwrap().join("secret.vtt");
    fs::write(&elsewhere, VTT).unwrap();
    std::os::unix::fs::symlink(&elsewhere, f.out.join("subs.vtt")).unwrap();
    let e = check_outputs(&f.out, &[declared("subs.vtt", VTT.len())], &vtt(), &[]).unwrap_err();
    assert_eq!(refused(e), ("subs.vtt".into(), "link".into()));
}

#[test]
fn outputs_checked_after_exit_not_regular() {
    let f = fx();
    fs::create_dir(f.out.join("subs.vtt")).unwrap();
    let e = check_outputs(&f.out, &[declared("subs.vtt", 0)], &vtt(), &[]).unwrap_err();
    assert_eq!(refused(e), ("subs.vtt".into(), "notRegular".into()));
}

#[test]
fn outputs_checked_after_exit_linked() {
    let f = fx();
    let elsewhere = f.out.parent().unwrap().join("other.vtt");
    fs::write(&elsewhere, VTT).unwrap();
    fs::hard_link(&elsewhere, f.out.join("subs.vtt")).unwrap();
    let e = check_outputs(&f.out, &[declared("subs.vtt", VTT.len())], &vtt(), &[]).unwrap_err();
    assert_eq!(refused(e), ("subs.vtt".into(), "linked".into()));
}

#[test]
fn outputs_checked_after_exit_size() {
    let f = fx();
    fs::write(f.out.join("subs.vtt"), VTT).unwrap();
    // Declared shorter, and longer, than what is in `out/`.
    for bytes in [VTT.len() - 1, VTT.len() + 1] {
        let e = check_outputs(&f.out, &[declared("subs.vtt", bytes)], &vtt(), &[]).unwrap_err();
        assert_eq!(refused(e), ("subs.vtt".into(), "size".into()));
    }
}

#[test]
fn outputs_checked_after_exit_extension() {
    let f = fx();
    fs::write(f.out.join("subs.srt"), VTT).unwrap();
    // A `.srt` declared as `text/vtt`, and a type the command does not produce.
    let e = check_outputs(&f.out, &[declared("subs.srt", VTT.len())], &vtt(), &[]).unwrap_err();
    assert_eq!(refused(e), ("subs.srt".into(), "extension".into()));
    let srt = FileOutput {
        name: "subs.srt".into(),
        media_type: "application/x-subrip".into(),
        bytes: VTT.len() as u64,
    };
    let e = check_outputs(&f.out, &[srt], &vtt(), &[]).unwrap_err();
    assert_eq!(refused(e), ("subs.srt".into(), "extension".into()));
}

#[test]
fn outputs_checked_after_exit_undeclared() {
    let f = fx();
    fs::write(f.out.join("subs.vtt"), VTT).unwrap();
    fs::write(f.out.join("extra.vtt"), VTT).unwrap();
    let e = check_outputs(&f.out, &[declared("subs.vtt", VTT.len())], &vtt(), &[]).unwrap_err();
    assert_eq!(refused(e), ("extra.vtt".into(), "undeclared".into()));
    // A folder left in `out/` is undeclared too; a name that is not plain is never echoed.
    fs::remove_file(f.out.join("extra.vtt")).unwrap();
    fs::create_dir(f.out.join("a dir")).unwrap();
    let e = check_outputs(&f.out, &[declared("subs.vtt", VTT.len())], &vtt(), &[]).unwrap_err();
    assert_eq!(refused(e), ("#out".into(), "undeclared".into()));
}

#[test]
fn outputs_checked_after_exit_missing_and_name() {
    let f = fx();
    let e = check_outputs(&f.out, &[declared("subs.vtt", 1)], &vtt(), &[]).unwrap_err();
    assert_eq!(refused(e), ("subs.vtt".into(), "missing".into()));
    let e = check_outputs(&f.out, &[declared("../subs.vtt", 1)], &vtt(), &[]).unwrap_err();
    assert_eq!(refused(e), ("#0".into(), "name".into()));
}

#[test]
fn placed_outputs_may_be_gone() {
    // A restart's re-run: a file an earlier run placed is gone from `out/`; it is answered
    // without a check (no hash), and the others are checked as before.
    let f = fx();
    fs::write(f.out.join("more.vtt"), "WEBVTT\n").unwrap();
    let files = [declared("subs.vtt", VTT.len()), declared("more.vtt", 7)];
    let got = check_outputs(&f.out, &files, &vtt(), &["subs.vtt".into()]).unwrap();
    assert_eq!(got[0].name, "subs.vtt");
    assert_eq!(got[0].blake3, None);
    assert!(got[1].blake3.is_some());
    // A placed name still in `out/` is checked as any other.
    fs::write(f.out.join("subs.vtt"), VTT).unwrap();
    let e = check_outputs(
        &f.out,
        &[declared("subs.vtt", 1)],
        &vtt(),
        &["subs.vtt".into()],
    )
    .unwrap_err();
    assert_eq!(refused(e), ("subs.vtt".into(), "size".into()));
}

#[test]
fn staged_file_matches_only_its_checked_bytes() {
    let f = fx();
    let staged = f.out.parent().unwrap().join(".staged.vtt");
    fs::write(&staged, VTT).unwrap();
    let hash = blake3::hash(VTT.as_bytes()).to_hex().to_string();
    let none = Held::default();
    assert!(file_matches(&staged, VTT.len() as u64, &hash, &none).unwrap());
    // Other bytes of the same size, another size, a missing file.
    let other = blake3::hash(b"x").to_hex().to_string();
    assert!(!file_matches(&staged, VTT.len() as u64, &other, &none).unwrap());
    assert!(!file_matches(&staged, VTT.len() as u64 - 1, &hash, &none).unwrap());
    assert!(!file_matches(&f.out.join("gone.vtt"), 1, &hash, &none).unwrap());
    // A second link to it is not the file that was checked.
    fs::hard_link(&staged, f.out.parent().unwrap().join("again.vtt")).unwrap();
    assert!(!file_matches(&staged, VTT.len() as u64, &hash, &none).unwrap());
}

#[test]
fn a_file_matches_only_with_the_identity_and_birth_it_is_held_to() {
    // Its identity and birth read from the handle hashed (#942 review round 5).
    let f = fx();
    let staged = f.out.parent().unwrap().join(".staged.vtt");
    fs::write(&staged, VTT).unwrap();
    let hash = blake3::hash(VTT.as_bytes()).to_hex().to_string();
    let file = fs::File::open(&staged).unwrap();
    let id = fin_shm::identity_of(&file).unwrap();
    let birth = fin_shm::birth_of(&file);
    let n = VTT.len() as u64;
    assert!(
        file_matches(
            &staged,
            n,
            &hash,
            &Held {
                id: Some(id),
                birth
            }
        )
        .unwrap()
    );
    assert!(
        !file_matches(
            &staged,
            n,
            &hash,
            &Held {
                id: Some((id.0, id.1 + 1)),
                birth: None
            }
        )
        .unwrap()
    );
    if let Some(b) = birth {
        assert!(
            !file_matches(
                &staged,
                n,
                &hash,
                &Held {
                    id: Some(id),
                    birth: Some(b + 1)
                }
            )
            .unwrap()
        );
    }
}

#[test]
fn an_open_file_is_its_evidence_only_with_its_exact_size_and_hash() {
    // What a removal holds an opened file to beyond its identity (#942 review round 3).
    let f = fx();
    let path = f.out.join("subs.vtt");
    fs::write(&path, VTT).unwrap();
    let hash = blake3::hash(VTT.as_bytes()).to_hex().to_string();
    let other = blake3::hash(b"x").to_hex().to_string();
    let open = || fs::File::open(&path).unwrap();
    assert!(file_is(&open(), VTT.len() as u64, &hash).unwrap());
    assert!(!file_is(&open(), VTT.len() as u64, &other).unwrap());
    assert!(!file_is(&open(), VTT.len() as u64 - 1, &hash).unwrap());
    assert!(!file_is(&open(), VTT.len() as u64 + 1, &hash).unwrap());
}
