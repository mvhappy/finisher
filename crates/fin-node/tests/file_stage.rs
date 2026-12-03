//! A `plugin.file` job's input (`src/plugin_files/stage.rs`, 8L Task 4, Decision 4): the source
//! measured at submit (opened confined beneath its root, a regular file reached with no link,
//! its extension one of the command's `accepts`, at most 2 GiB, hashed while read), then
//! copied into the job's `in/<name>` before the process starts through a hashing reader, and
//! refused when it is no longer the bytes the run declares. The crate is a napi `cdylib`, so
//! this includes the napi-free module.

// Tests build and inspect temporary trees by path; none is a library reader.
#![allow(clippy::disallowed_methods)]

#[path = "../src/plugin_files/stage.rs"]
mod stage;

use std::fs;
use std::path::{Path, PathBuf};

use fin_plugin_api::protocol::{FileInput, MAX_FILE_INPUT_BYTES};
#[cfg(unix)]
use stage::after_copy_for_test;
use stage::{after_open_for_test, input_name, measure_input, stage_input};

const SRT: &str = "1\n00:00:00,000 --> 00:00:01,000\nhello\n";

struct Fx {
    _tmp: tempfile::TempDir,
    /// The canonical root the source lies beneath.
    root: PathBuf,
    /// A job's `in/`.
    input: PathBuf,
}

fn fx() -> Fx {
    let tmp = tempfile::tempdir().unwrap();
    let base = dunce::canonicalize(tmp.path()).unwrap();
    let root = base.join("project");
    let input = base.join("job").join("in");
    fs::create_dir_all(&root).unwrap();
    fs::create_dir_all(&input).unwrap();
    Fx {
        _tmp: tmp,
        root,
        input,
    }
}

fn subrip() -> Vec<String> {
    vec!["application/x-subrip".into()]
}

fn code(e: &fin_core::CoreError) -> &str {
    &e.code
}

fn detail<'a>(e: &'a fin_core::CoreError, key: &str) -> &'a serde_json::Value {
    &e.details[key]
}

fn entries(dir: &Path) -> Vec<String> {
    let mut names: Vec<String> = fs::read_dir(dir)
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    names.sort();
    names
}

#[test]
fn input_copied_into_in_before_spawn_with_hash() {
    let f = fx();
    let src = f.root.join("My Subs (1).SRT");
    fs::write(&src, SRT).unwrap();
    let input = measure_input(&f.root, &src, &subrip()).unwrap();
    // The name is the source's, made plain, its extension lower-case.
    assert_eq!(input.name, "My-Subs-1-.srt");
    assert_eq!(input.media_type, "application/x-subrip");
    assert_eq!(input.bytes, SRT.len() as u64);
    assert_eq!(
        input.blake3,
        blake3::hash(SRT.as_bytes()).to_hex().to_string()
    );
    // Measuring reads only: nothing is in `in/` until the stage.
    assert!(entries(&f.input).is_empty());
    stage_input(&f.root, &src, &f.input, &input, &subrip()).unwrap();
    assert_eq!(entries(&f.input), vec![input.name.clone()]);
    assert_eq!(fs::read(f.input.join(&input.name)).unwrap(), SRT.as_bytes());
    // A second attempt's prepare stages it again over its own earlier copy.
    stage_input(&f.root, &src, &f.input, &input, &subrip()).unwrap();
    assert_eq!(fs::read(f.input.join(&input.name)).unwrap(), SRT.as_bytes());
}

#[test]
fn input_name_is_always_a_plain_name() {
    let srt = "application/x-subrip";
    assert_eq!(input_name(Path::new("x/subs.srt"), srt), "subs.srt");
    assert_eq!(input_name(Path::new("x/..srt"), srt), "input.srt");
    assert_eq!(input_name(Path::new("x/.hidden.srt"), srt), "hidden.srt");
    assert_eq!(input_name(Path::new("x/CON.srt"), srt), "input.srt");
    assert_eq!(input_name(Path::new("x/Привіт.srt"), srt), "input.srt");
    let long = format!("x/{}.srt", "a".repeat(300));
    let named = input_name(Path::new(&long), srt);
    assert!(named.len() <= 128 && named.ends_with(".srt"), "{named}");
    assert!(fin_plugin_api::protocol::file_name_ok(&named));
}

#[cfg(unix)]
#[test]
fn link_or_non_regular_source_refused() {
    use std::os::unix::ffi::OsStrExt;
    let f = fx();
    let real = f.root.join("real.srt");
    fs::write(&real, SRT).unwrap();
    let link = f.root.join("link.srt");
    std::os::unix::fs::symlink(&real, &link).unwrap();
    let e = measure_input(&f.root, &link, &subrip()).unwrap_err();
    assert_eq!(code(&e), "PATH_NOT_ALLOWED", "{e:?}");
    // A link to a folder on the way.
    let sub = f.root.join("sub");
    fs::create_dir(&sub).unwrap();
    fs::write(sub.join("in.srt"), SRT).unwrap();
    std::os::unix::fs::symlink(&sub, f.root.join("via")).unwrap();
    let e = measure_input(&f.root, &f.root.join("via").join("in.srt"), &subrip()).unwrap_err();
    assert_eq!(code(&e), "PATH_NOT_ALLOWED", "{e:?}");
    // A folder named like a subtitle file, and a FIFO (refused without blocking on it).
    let dir = f.root.join("folder.srt");
    fs::create_dir(&dir).unwrap();
    assert_eq!(
        code(&measure_input(&f.root, &dir, &subrip()).unwrap_err()),
        "ASSET_UNREADABLE"
    );
    let fifo = f.root.join("pipe.srt");
    let c = std::ffi::CString::new(fifo.as_os_str().as_bytes()).unwrap();
    // SAFETY: a NUL-terminated path.
    assert_eq!(unsafe { libc::mkfifo(c.as_ptr(), 0o600) }, 0);
    assert_eq!(
        code(&measure_input(&f.root, &fifo, &subrip()).unwrap_err()),
        "ASSET_UNREADABLE"
    );
    // The stage refuses them too, leaving nothing in `in/`.
    let input = measure_input(&f.root, &real, &subrip()).unwrap();
    let e = stage_input(&f.root, &link, &f.input, &input, &subrip()).unwrap_err();
    assert_eq!(code(&e), "PATH_NOT_ALLOWED");
    assert!(entries(&f.input).is_empty());
}

#[test]
fn source_outside_root_refused() {
    let f = fx();
    let outside = f.root.parent().unwrap().join("elsewhere.srt");
    fs::write(&outside, SRT).unwrap();
    let e = measure_input(&f.root, &outside, &subrip()).unwrap_err();
    assert_eq!(code(&e), "PATH_NOT_ALLOWED", "{e:?}");
    let up = f.root.join("..").join("elsewhere.srt");
    assert_eq!(
        code(&measure_input(&f.root, &up, &subrip()).unwrap_err()),
        "PATH_NOT_ALLOWED"
    );
}

#[test]
fn extension_not_in_accepts_refused() {
    let f = fx();
    for name in ["subs.vtt", "subs.txt", "subs", "subs.srt.exe"] {
        let src = f.root.join(name);
        fs::write(&src, SRT).unwrap();
        let e = measure_input(&f.root, &src, &subrip()).unwrap_err();
        assert_eq!(code(&e), "FILE_TYPE_REFUSED", "{name}");
        assert_eq!(
            detail(&e, "accepts"),
            &serde_json::json!(["application/x-subrip"])
        );
        // Never the server's path.
        assert!(
            !e.message.contains(&*f.root.to_string_lossy()),
            "{}",
            e.message
        );
    }
    // Accepted when it is one of several.
    let src = f.root.join("subs.vtt");
    let both = vec!["application/x-subrip".to_string(), "text/vtt".to_string()];
    assert_eq!(
        measure_input(&f.root, &src, &both).unwrap().media_type,
        "text/vtt"
    );
    // The stage checks it again (the run's type is the host's word, not the file's).
    let input = FileInput {
        media_type: "text/vtt".into(),
        ..measure_input(&f.root, &src, &both).unwrap()
    };
    let e = stage_input(&f.root, &src, &f.input, &input, &subrip()).unwrap_err();
    assert_eq!(code(&e), "FILE_TYPE_REFUSED");
}

#[test]
fn input_over_cap_refused() {
    let f = fx();
    let src = f.root.join("big.srt");
    // Sparse: its size is over the cap, its blocks are not.
    fs::File::create(&src)
        .unwrap()
        .set_len(MAX_FILE_INPUT_BYTES + 1)
        .unwrap();
    let e = measure_input(&f.root, &src, &subrip()).unwrap_err();
    assert_eq!(code(&e), "FILE_INPUT_TOO_LARGE");
    assert_eq!(detail(&e, "max"), &serde_json::json!(MAX_FILE_INPUT_BYTES));
}

#[test]
fn changed_source_refused_at_stage() {
    let f = fx();
    let src = f.root.join("subs.srt");
    fs::write(&src, SRT).unwrap();
    let input = measure_input(&f.root, &src, &subrip()).unwrap();
    // Same size, other bytes: the hash read while copying is not the run's.
    fs::write(&src, SRT.replace("hello", "jello")).unwrap();
    let e = stage_input(&f.root, &src, &f.input, &input, &subrip()).unwrap_err();
    assert_eq!(code(&e), "JOB_INPUT_INVALID", "{e:?}");
    assert_eq!(detail(&e, "reason"), "changed");
    assert_eq!(
        detail(&e, "file"),
        &serde_json::json!(format!("in/{}", input.name))
    );
    assert!(entries(&f.input).is_empty());
    // Shorter now.
    fs::write(&src, "1\n").unwrap();
    let e = stage_input(&f.root, &src, &f.input, &input, &subrip()).unwrap_err();
    assert_eq!(detail(&e, "reason"), "changed");
    assert!(entries(&f.input).is_empty());
    // Longer: only the declared bytes would be read, but the file is not the one measured.
    fs::write(&src, format!("{SRT}more")).unwrap();
    let e = stage_input(&f.root, &src, &f.input, &input, &subrip()).unwrap_err();
    assert_eq!(detail(&e, "reason"), "changed");
    assert!(entries(&f.input).is_empty());
}

#[test]
fn input_name_that_is_not_plain_refused_and_nothing_deleted() {
    let f = fx();
    let src = f.root.join("subs.srt");
    fs::write(&src, SRT).unwrap();
    let keep = f.input.parent().unwrap().join("keep.srt");
    fs::write(&keep, "keep").unwrap();
    let input = FileInput {
        name: "../keep.srt".into(),
        ..measure_input(&f.root, &src, &subrip()).unwrap()
    };
    let e = stage_input(&f.root, &src, &f.input, &input, &subrip()).unwrap_err();
    assert_eq!(code(&e), "JOB_PARAMS_INVALID", "{e:?}");
    assert_eq!(detail(&e, "field"), "input.name");
    assert_eq!(fs::read_to_string(&keep).unwrap(), "keep");
    assert!(entries(&f.input).is_empty());
}

#[cfg(unix)]
#[test]
fn linked_in_dir_refused_and_its_target_untouched() {
    let f = fx();
    let src = f.root.join("subs.srt");
    fs::write(&src, SRT).unwrap();
    let input = measure_input(&f.root, &src, &subrip()).unwrap();
    // A job whose `in/` is a link to another folder holding a file of the input's name.
    let elsewhere = f.root.parent().unwrap().join("elsewhere");
    fs::create_dir(&elsewhere).unwrap();
    fs::write(elsewhere.join(&input.name), "theirs").unwrap();
    let job = f.root.parent().unwrap().join("job2");
    fs::create_dir(&job).unwrap();
    std::os::unix::fs::symlink(&elsewhere, job.join("in")).unwrap();
    let e = stage_input(&f.root, &src, &job.join("in"), &input, &subrip()).unwrap_err();
    assert_eq!(code(&e), "PATH_NOT_ALLOWED", "{e:?}");
    assert_eq!(
        fs::read_to_string(elsewhere.join(&input.name)).unwrap(),
        "theirs"
    );
    assert_eq!(entries(&elsewhere), vec![input.name.clone()]);
}

#[test]
fn source_appended_after_open_refused() {
    let f = fx();
    let src = f.root.join("subs.srt");
    fs::write(&src, SRT).unwrap();
    let input = measure_input(&f.root, &src, &subrip()).unwrap();
    // Grows between the open (its size the run's) and the copy: the prefix and its hash match.
    let grow = src.clone();
    after_open_for_test(&src, move || {
        use std::io::Write;
        let mut a = fs::OpenOptions::new().append(true).open(&grow).unwrap();
        a.write_all(b"more").unwrap();
    });
    let e = stage_input(&f.root, &src, &f.input, &input, &subrip()).unwrap_err();
    assert_eq!(code(&e), "JOB_INPUT_INVALID", "{e:?}");
    assert_eq!(detail(&e, "reason"), "changed");
    assert!(entries(&f.input).is_empty());
}

#[cfg(unix)]
#[test]
fn in_dir_swapped_for_a_link_after_the_copy_keeps_the_target() {
    let f = fx();
    let src = f.root.join("subs.srt");
    fs::write(&src, SRT).unwrap();
    // A run whose hash is not the source's: the copy is removed again after it is written.
    let input = FileInput {
        blake3: "0".repeat(64),
        ..measure_input(&f.root, &src, &subrip()).unwrap()
    };
    let elsewhere = f.root.parent().unwrap().join("elsewhere");
    fs::create_dir(&elsewhere).unwrap();
    fs::write(elsewhere.join(&input.name), "theirs").unwrap();
    // Between the copy and its removal, `in/` becomes a link to another folder holding a file
    // of the same name.
    let (dir, target) = (f.input.clone(), elsewhere.clone());
    after_copy_for_test(&f.input, move || {
        fs::rename(&dir, dir.with_file_name("in.moved")).unwrap();
        std::os::unix::fs::symlink(&target, &dir).unwrap();
    });
    assert!(stage_input(&f.root, &src, &f.input, &input, &subrip()).is_err());
    assert_eq!(
        fs::read_to_string(elsewhere.join(&input.name)).unwrap(),
        "theirs"
    );
}

#[cfg(unix)]
#[test]
fn job_dir_swapped_for_a_link_before_the_removal_keeps_the_target() {
    let f = fx();
    let src = f.root.join("subs.srt");
    fs::write(&src, SRT).unwrap();
    // A run whose hash is not the source's: the copy is removed again after it is written.
    let input = FileInput {
        blake3: "0".repeat(64),
        ..measure_input(&f.root, &src, &subrip()).unwrap()
    };
    // Another job directory whose `in/` holds a file of the same name.
    let other = f.root.parent().unwrap().join("other");
    fs::create_dir_all(other.join("in")).unwrap();
    fs::write(other.join("in").join(&input.name), "theirs").unwrap();
    // Between the copy and its removal, the job directory becomes a link to the other one.
    let (job, target) = (f.input.parent().unwrap().to_path_buf(), other.clone());
    after_copy_for_test(&f.input, move || {
        fs::rename(&job, job.with_file_name("job.moved")).unwrap();
        std::os::unix::fs::symlink(&target, &job).unwrap();
    });
    assert!(stage_input(&f.root, &src, &f.input, &input, &subrip()).is_err());
    assert_eq!(
        fs::read_to_string(other.join("in").join(&input.name)).unwrap(),
        "theirs"
    );
}
