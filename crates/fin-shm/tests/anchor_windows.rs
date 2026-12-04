//! The job-directory anchor of a confined Windows worker (#870): inside an AppContainer, which
//! may open no folder above its job directory, `JobDir::resolve` opens the job directory itself
//! and every walk below it starts there, with the same refusals below it. The container is
//! pretended (`hooks::pretend_contained`); the real one is `fin-workers`'
//! `media_sandbox_windows`. `#[cfg(windows)]`: needs a Windows run.
#![cfg(windows)]

use std::fs::File;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::Command;

use fin_core::CoreError;
use fin_shm::hooks::{
    DenyFinalPath, deny_dos_device_query, deny_final_path, deny_normalized_final_path,
    last_walk_start, pretend_contained,
};
use fin_shm::{JobDir, checked_open, create_output};

const CAP: u64 = 1 << 20;

fn tmp() -> (tempfile::TempDir, PathBuf) {
    let t = tempfile::tempdir().unwrap();
    let root = std::fs::canonicalize(t.path()).unwrap();
    (t, root)
}

fn reason(e: &CoreError) -> &str {
    assert_eq!(e.code, "SHM_REFUSED", "{e:?}");
    e.details["reason"].as_str().unwrap()
}

fn write(path: &Path, bytes: &[u8]) {
    File::create_new(path).unwrap().write_all(bytes).unwrap();
}

fn junction(at: &Path, to: &Path) {
    let ok = Command::new("cmd")
        .args(["/C", "mklink", "/J"])
        .arg(at)
        .arg(to)
        .status()
        .is_ok_and(|s| s.success());
    assert!(ok, "mklink /J {} {}", at.display(), to.display());
}

/// `<root>/jobs/j1/{in/f, out/}`; answers the job directory.
fn job(root: &Path) -> PathBuf {
    let j = root.join("jobs").join("j1");
    std::fs::create_dir_all(j.join("in")).unwrap();
    std::fs::create_dir_all(j.join("out")).unwrap();
    write(&j.join("in").join("f"), b"abc");
    j
}

fn lower(p: &Path) -> String {
    p.to_string_lossy().to_lowercase()
}

/// Resolves `dir` as a confined worker would.
fn contained(dir: &Path) -> Result<JobDir, CoreError> {
    pretend_contained(true);
    let r = JobDir::resolve(dir);
    pretend_contained(false);
    r
}

#[test]
fn a_contained_walk_starts_at_the_job_directory() {
    let (_t, root) = tmp();
    let j = job(&root);
    let dir = contained(&j).unwrap();
    // The job directory's own final path: what `canonicalize` of its parent gives.
    assert_eq!(lower(&dir.root), lower(&std::fs::canonicalize(&j).unwrap()));
    let f = checked_open(&dir.input().join("f"), CAP).unwrap();
    assert_eq!(f.metadata().unwrap().len(), 3);
    assert_eq!(last_walk_start(), Some(lower(&dir.root)));
    drop(create_output(&dir.output().join("o")).unwrap());
    assert_eq!(last_walk_start(), Some(lower(&dir.root)));
}

/// On GitHub's Windows runner the container opened its job directory but was refused the
/// handle's normalised final path (#870, `SHM_REFUSED … its final path: Access is denied`).
/// The path it was opened by still says where it is: the anchor resolves, a walk below it
/// reads and writes, and a junction below it is still `link`.
#[test]
fn a_refused_normalised_final_path_still_anchors_and_checks() {
    let (_t, root) = tmp();
    let j = job(&root);
    let elsewhere = root.join("elsewhere");
    std::fs::create_dir(&elsewhere).unwrap();
    write(&elsewhere.join("g"), b"x");
    deny_normalized_final_path(true);
    let dir = contained(&j).unwrap();
    assert_eq!(lower(&dir.root), lower(&std::fs::canonicalize(&j).unwrap()));
    let f = checked_open(&dir.input().join("f"), CAP).unwrap();
    assert_eq!(f.metadata().unwrap().len(), 3);
    drop(create_output(&dir.output().join("o")).unwrap());
    junction(&dir.root.join("link"), &elsewhere);
    let through = dir.root.join("link").join("g");
    assert_eq!(reason(&checked_open(&through, CAP).unwrap_err()), "link");
    deny_normalized_final_path(false);
}

/// Next the runner's container was refused the name as opened too, both with the DOS volume
/// name (#870, `normalised: Access is denied; as opened: Access is denied`): the mount
/// manager's part. The NT device path, mapped to its drive letter, still says where the job
/// directory is, and every check below and above the anchor holds.
#[test]
fn a_refused_dos_volume_name_still_anchors_and_checks() {
    for which in [DenyFinalPath::DosVolume, DenyFinalPath::AllButOpenedNt] {
        // The drive letters' lookup answered (a PC's desktop), or refused too (an AppContainer,
        // measured on Windows 11): then the anchor teaches its letter's device.
        for lookup_refused in [false, true] {
            refused_and_checked(which, lookup_refused);
        }
    }
}

/// The anchor and the checks below and above it with the queries `which` refused.
fn refused_and_checked(which: DenyFinalPath, lookup_refused: bool) {
    let (_t, root) = tmp();
    let j = job(&root);
    let elsewhere = root.join("elsewhere");
    std::fs::create_dir(&elsewhere).unwrap();
    write(&elsewhere.join("g"), b"x");
    deny_final_path(which);
    deny_dos_device_query(lookup_refused);
    let dir = contained(&j).unwrap();
    assert_eq!(
        lower(&dir.root),
        lower(&std::fs::canonicalize(&j).unwrap()),
        "{which:?}"
    );
    let f = checked_open(&dir.input().join("f"), CAP).unwrap();
    assert_eq!(f.metadata().unwrap().len(), 3);
    drop(f);
    drop(create_output(&dir.output().join("o")).unwrap());
    junction(&dir.root.join("link"), &elsewhere);
    let through = dir.root.join("link").join("g");
    assert_eq!(
        reason(&checked_open(&through, CAP).unwrap_err()),
        "link",
        "{which:?}"
    );
    // A link put above the anchor after it was recorded: the NT path shows it too.
    let moved = root.join("jobs-moved");
    std::fs::rename(root.join("jobs"), &moved).unwrap();
    junction(&root.join("jobs"), &moved);
    assert_eq!(
        reason(&checked_open(&dir.input().join("f"), CAP).unwrap_err()),
        "link",
        "{which:?} {lookup_refused}"
    );
    deny_dos_device_query(false);
    deny_final_path(DenyFinalPath::Nothing);
}

/// When every query is refused, the report names each one and what it answered, so one CI run
/// tells the mount manager, a filter on the name query and a refused drive-letter lookup apart.
#[test]
fn every_refused_final_path_query_is_named() {
    let (_t, root) = tmp();
    let j = job(&root);
    deny_final_path(DenyFinalPath::All);
    let e = contained(&j).unwrap_err();
    deny_final_path(DenyFinalPath::Nothing);
    assert_eq!(reason(&e), "io", "{e:?}");
    assert_eq!(e.details["cause"], "5", "{e:?}");
    for step in [
        "its final path: ",
        "normalised/DOS: ",
        "opened/DOS: ",
        "normalised/NT: ",
        "opened/NT: ",
        "opened/NONE: ",
        "drives: ",
    ] {
        assert!(e.message.contains(step), "{step} in {}", e.message);
    }
}

/// A read by its full path outside any anchor (a cache entry), with the DOS volume name and the
/// drive letters' lookup refused as in an AppContainer: `loose` is in a folder the anchor is
/// not in.
fn loose_read(root: &Path) -> Result<std::fs::File, CoreError> {
    let loose = root.join("loose");
    if !loose.exists() {
        std::fs::create_dir(&loose).unwrap();
        write(&loose.join("f"), b"abc");
    }
    pretend_contained(true);
    let r = checked_open(&loose.join("f"), CAP);
    pretend_contained(false);
    r
}

/// Inside an AppContainer the drive letters' lookup is refused too: with no letter learned the
/// NT path cannot be named, and the report says so; once the job directory taught it, the same
/// read opens. What one thread learns (while a test refuses the lookup) no other sees.
#[test]
fn the_job_directory_teaches_its_drive_letter_when_the_lookup_is_refused() {
    let (_t, root) = tmp();
    let j = job(&root);
    deny_final_path(DenyFinalPath::DosVolume);
    deny_dos_device_query(true);
    let e = loose_read(&root).unwrap_err();
    assert_eq!(reason(&e), "io", "{e:?}");
    assert_eq!(e.details["cause"], "5", "{e:?}");
    for part in [
        "normalised/NT: ok \\Device\\",
        "QueryDosDevice: ",
        "no drive letter was learned",
    ] {
        assert!(e.message.contains(part), "{part} in {}", e.message);
    }
    contained(&j).unwrap();
    assert_eq!(loose_read(&root).unwrap().metadata().unwrap().len(), 3);
    let other = root.clone();
    let elsewhere = std::thread::spawn(move || {
        deny_final_path(DenyFinalPath::DosVolume);
        deny_dos_device_query(true);
        loose_read(&other).map(drop)
    });
    assert!(elsewhere.join().unwrap().is_err(), "another thread saw it");
    deny_dos_device_query(false);
    deny_final_path(DenyFinalPath::Nothing);
}

/// The job directory reached through a link above it, with the drive letters' lookup refused:
/// its NT path is not the path it was opened by, so it teaches nothing and is refused.
#[test]
fn a_link_above_the_job_directory_teaches_nothing() {
    let (_t, root) = tmp();
    let j = job(&root);
    let moved = root.join("jobs-moved");
    std::fs::rename(root.join("jobs"), &moved).unwrap();
    junction(&root.join("jobs"), &moved);
    deny_final_path(DenyFinalPath::DosVolume);
    deny_dos_device_query(true);
    let e = contained(&j).unwrap_err();
    let after = loose_read(&root).unwrap_err();
    deny_dos_device_query(false);
    deny_final_path(DenyFinalPath::Nothing);
    assert_eq!(reason(&e), "link", "{e:?}");
    assert!(
        e.message.contains("is not the path it was opened by"),
        "{}",
        e.message
    );
    assert!(
        after.message.contains("no drive letter was learned"),
        "{}",
        after.message
    );
}

#[test]
fn an_unconfined_walk_still_starts_at_the_volume_root() {
    let (_t, root) = tmp();
    let j = job(&root);
    let dir = JobDir::resolve(&j).unwrap();
    checked_open(&dir.input().join("f"), CAP).unwrap();
    let start = last_walk_start().unwrap();
    assert!(start.ends_with(":\\"), "{start}");
}

#[test]
fn a_junction_as_the_job_directory_is_refused_before_anything_is_anchored() {
    let (_t, root) = tmp();
    let real = job(&root);
    let j = root.join("jobs").join("j2");
    junction(&j, &real);
    assert_eq!(reason(&contained(&j).unwrap_err()), "link");
}

#[test]
fn a_relative_or_dotted_job_directory_is_refused() {
    let (_t, root) = tmp();
    job(&root);
    assert_eq!(
        reason(&contained(Path::new(r"jobs\j1")).unwrap_err()),
        "notAbsolute"
    );
    let mut dotted = root.as_os_str().to_owned();
    dotted.push(r"\jobs\x\..\j1");
    assert_eq!(
        reason(&contained(Path::new(&dotted)).unwrap_err()),
        "notAbsolute"
    );
}

#[test]
fn below_the_anchor_a_junction_and_a_hard_link_are_refused() {
    let (_t, root) = tmp();
    let j = job(&root);
    let dir = contained(&j).unwrap();
    // A junction at a segment below the anchor.
    let elsewhere = root.join("elsewhere");
    std::fs::create_dir(&elsewhere).unwrap();
    write(&elsewhere.join("g"), b"x");
    junction(&dir.root.join("link"), &elsewhere);
    let through = dir.root.join("link").join("g");
    assert_eq!(reason(&checked_open(&through, CAP).unwrap_err()), "link");
    assert_eq!(
        reason(&create_output(&dir.root.join("link").join("new")).unwrap_err()),
        "link"
    );
    assert!(!elsewhere.join("new").exists());
    // A hard link to the input.
    std::fs::hard_link(dir.input().join("f"), dir.output().join("f2")).unwrap();
    assert_eq!(
        reason(&checked_open(&dir.input().join("f"), CAP).unwrap_err()),
        "hardLinked"
    );
}

#[test]
fn another_folder_put_in_the_anchors_place_is_refused() {
    let (_t, root) = tmp();
    let j = job(&root);
    let dir = contained(&j).unwrap();
    // The same path, a new folder with the same contents: not the job's directory.
    std::fs::rename(&j, root.join("jobs").join("old")).unwrap();
    job(&root);
    assert_eq!(
        reason(&checked_open(&dir.input().join("f"), CAP).unwrap_err()),
        "changed"
    );
}

#[test]
fn a_junction_put_in_the_anchors_place_is_refused() {
    let (_t, root) = tmp();
    let j = job(&root);
    let dir = contained(&j).unwrap();
    let moved = root.join("jobs").join("moved");
    std::fs::rename(&j, &moved).unwrap();
    junction(&j, &moved);
    assert_eq!(
        reason(&checked_open(&dir.input().join("f"), CAP).unwrap_err()),
        "link"
    );
}

#[test]
fn a_junction_put_above_the_anchor_is_refused() {
    // The anchor reached through a link above it is the same folder (its id matches), at
    // another final path: refused, never followed.
    let (_t, root) = tmp();
    let j = job(&root);
    let dir = contained(&j).unwrap();
    let moved = root.join("jobs-moved");
    std::fs::rename(root.join("jobs"), &moved).unwrap();
    junction(&root.join("jobs"), &moved);
    assert_eq!(
        reason(&checked_open(&dir.input().join("f"), CAP).unwrap_err()),
        "link"
    );
}

/// Everyone denied `SYNCHRONIZE` and attribute reads on a folder (every `CreateFileW` asks
/// `SYNCHRONIZE`) until dropped.
struct Denied(PathBuf);

impl Denied {
    fn on(dir: &Path) -> Option<Denied> {
        let ok = Command::new("icacls")
            .arg(dir)
            .args(["/deny", "*S-1-1-0:(S,RA)"])
            .output()
            .is_ok_and(|o| o.status.success());
        ok.then(|| Denied(dir.to_path_buf()))
    }
}

impl Drop for Denied {
    fn drop(&mut self) {
        let _ = Command::new("icacls")
            .arg(&self.0)
            .args(["/remove:d", "*S-1-1-0"])
            .output();
    }
}

#[test]
fn a_refused_folder_below_the_anchor_is_not_opened_around() {
    // The full-path read is for a path with no anchor: below one, a refusal stands.
    let (_t, root) = tmp();
    let j = job(&root);
    let dir = contained(&j).unwrap();
    let Some(_denied) = Denied::on(&dir.input()) else {
        eprintln!("SKIP a denied folder: icacls failed");
        return;
    };
    pretend_contained(true);
    let got = checked_open(&dir.input().join("f"), CAP);
    pretend_contained(false);
    // The walk's own refusal of `in/` (`ERROR_ACCESS_DENIED`), not a full-path open's.
    let e = got.expect_err("the read went around the refused folder");
    assert_eq!(reason(&e), "io", "{e:?}");
    assert_eq!(e.details["cause"], "5", "{e:?}");
}
