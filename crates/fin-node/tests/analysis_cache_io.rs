//! The analysis cache when its files cannot be read (#510): only a file that is gone (`NotFound`,
//! a folder on its path that is no folder, or not a regular file) is missing, and its row goes;
//! any other failure (a kind folder that lost search permission) is `CACHE_IO` from commit, get,
//! find and the open, and nothing changes: the row, its projects and pins stay. A pair without
//! a row that cannot be read is kept with a warning, never deleted (#538).

#![allow(dead_code)]
#![allow(clippy::disallowed_methods)]

#[path = "../src/analysis/adopt.rs"]
mod adopt;
mod analysis_support;
#[path = "../src/analysis/commit.rs"]
mod commit;
#[path = "../src/analysis/index.rs"]
mod index;
#[path = "../src/analysis/retain.rs"]
mod retain;
#[path = "../src/analysis/store.rs"]
mod store;

use std::fs;

use analysis_support::*;
#[cfg(unix)]
use fin_core::analysis::ArtifactKind;
use fin_core::analysis::BuiltinArtifactKind;
#[cfg(unix)]
use store::Cache;

/// Puts back a folder's mode when the test ends, failed or not.
#[cfg(unix)]
struct Mode(std::path::PathBuf);

#[cfg(unix)]
impl Mode {
    fn set(dir: &std::path::Path, mode: u32) -> Mode {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(dir, fs::Permissions::from_mode(mode)).unwrap();
        Mode(dir.to_path_buf())
    }
}

#[cfg(unix)]
impl Drop for Mode {
    fn drop(&mut self) {
        use std::os::unix::fs::PermissionsExt;
        let _ = fs::set_permissions(&self.0, fs::Permissions::from_mode(0o755));
    }
}

#[cfg(unix)]
#[test]
fn an_unreadable_entry_is_cache_io_and_keeps_its_row() {
    let fx = Fx::new();
    let (mut cache, _) = fx.open(None);
    let r = recipe("fp:1", 1);
    let mut a = fx.job("j1", &r, &transcript_bytes(3));
    a.projects = vec!["p1".into()];
    cache.commit(&a).unwrap();
    let artifact = r.artifact_ref(BuiltinArtifactKind::Transcript);
    let id = artifact.to_string();
    assert!(cache.pin(&id, "job:run1").unwrap());
    let locked = Mode::set(&fx.root().join("transcript"), 0o000);
    if fs::symlink_metadata(cache.file_of(&artifact)).is_ok() {
        eprintln!("skipped: this user reads past a folder's mode (root)");
        return;
    }
    let kind = ArtifactKind::from(BuiltinArtifactKind::Transcript);
    for e in [
        cache.commit(&a).unwrap_err(),
        cache.get(&id, Some("p1")).unwrap_err(),
        cache.find("fp:1", kind, None, None).unwrap_err(),
    ] {
        assert_eq!(e.code, "CACHE_IO", "{e:?}");
    }
    // Nothing changed: the row, its project and its pin.
    assert_eq!(cache.pins_of(&id).unwrap(), ["job:run1"]);
    drop(cache);
    let e = Cache::open(&fx.data, None, Some(fx.clock())).err().unwrap();
    assert_eq!(e.code, "CACHE_IO", "{e:?}");
    drop(locked);
    let (mut cache, _) = fx.open(None);
    assert_eq!(
        cache.get(&id, Some("p1")).unwrap().unwrap().fingerprint,
        "fp:1"
    );
}

#[test]
fn a_kind_folder_that_is_a_file_is_gone_and_the_open_repairs_it() {
    // `ENOTDIR` under a name that is no folder is missing, not `CACHE_IO` (review of #510).
    let fx = Fx::new();
    let (mut cache, _) = fx.open(None);
    let r = recipe("fp:1", 1);
    cache
        .commit(&fx.job("j1", &r, &transcript_bytes(3)))
        .unwrap();
    drop(cache);
    let dir = fx.root().join("transcript");
    fs::remove_dir_all(&dir).unwrap();
    fs::write(&dir, b"not a folder").unwrap();
    let (mut cache, adopted) = fx.open(None);
    assert_eq!((adopted.dropped, adopted.deleted), (1, 1));
    let id = r.artifact_ref(BuiltinArtifactKind::Transcript).to_string();
    assert!(cache.get(&id, None).unwrap().is_none());
}

#[cfg(unix)]
#[test]
fn a_kind_folder_that_is_a_link_loop_is_gone() {
    // `ELOOP` is gone too: the open drops the row and removes the link.
    let fx = Fx::new();
    let (mut cache, _) = fx.open(None);
    cache
        .commit(&fx.job("j1", &recipe("fp:1", 1), &transcript_bytes(3)))
        .unwrap();
    drop(cache);
    let dir = fx.root().join("transcript");
    fs::remove_dir_all(&dir).unwrap();
    std::os::unix::fs::symlink(&dir, &dir).unwrap();
    let (_cache, adopted) = fx.open(None);
    assert_eq!((adopted.dropped, adopted.deleted), (1, 1));
    assert!(fs::symlink_metadata(&dir).is_err());
}

/// Removes the index, as a damaged one replaced at open does: every pair is then row-less.
fn lose_index(fx: &Fx) {
    for suffix in ["", "-wal", "-shm"] {
        let _ = fs::remove_file(fx.root().join(format!("index.db{suffix}")));
    }
}

#[cfg(unix)]
fn running_as_root() -> bool {
    // SAFETY: no arguments, no side effects.
    unsafe { libc::geteuid() == 0 }
}

#[cfg(unix)]
#[test]
fn a_row_less_artifact_it_cannot_read_is_kept_with_a_warning() {
    // #538: only a file that is gone or fails a content check is deleted; an unreadable one
    // (mode 000, wrongly owned, `EMFILE`, `EIO`) is kept and adopted once it can be read.
    if running_as_root() {
        eprintln!("skipped: this user reads past a file's mode (root)");
        return;
    }
    let fx = Fx::new();
    let (mut cache, _) = fx.open(None);
    let r = recipe("fp:1", 1);
    cache
        .commit(&fx.job("j1", &r, &transcript_bytes(3)))
        .unwrap();
    drop(cache);
    lose_index(&fx);
    let artifact = r.artifact_ref(BuiltinArtifactKind::Transcript);
    let id = artifact.to_string();
    let dir = fx.root().join("transcript");
    let file = dir.join(format!("{}.json", artifact.hex16));
    let meta = dir.join(format!("{}.meta.json", artifact.hex16));
    let locked = Mode::set(&file, 0o000);
    let (mut cache, adopted) = fx.open(None);
    assert_eq!((adopted.adopted, adopted.deleted), (0, 0), "{adopted:?}");
    assert_eq!(adopted.warnings.len(), 1, "{adopted:?}");
    assert!(adopted.warnings[0].contains(&id), "{adopted:?}");
    assert!(
        !adopted.warnings[0].contains(fx.root().to_str().unwrap()),
        "{adopted:?}"
    );
    assert!(fs::symlink_metadata(&file).is_ok() && meta.exists());
    assert!(cache.get(&id, None).unwrap().is_none());
    drop(cache);
    drop(locked);
    lose_index(&fx);
    let (mut cache, adopted) = fx.open(None);
    assert_eq!((adopted.adopted, adopted.deleted), (1, 0), "{adopted:?}");
    assert!(adopted.warnings.is_empty(), "{adopted:?}");
    assert_eq!(cache.get(&id, None).unwrap().unwrap().fingerprint, "fp:1");
}

#[test]
fn a_row_less_pair_that_is_gone_or_fails_its_checks_is_deleted() {
    // A corrupt meta, a missing artifact and a BLAKE3 mismatch (same size) are deleted (#538).
    let fx = Fx::new();
    let (mut cache, _) = fx.open(None);
    let bytes = transcript_bytes(3);
    let refs: Vec<_> = (1..=4)
        .map(|n| {
            let r = recipe("fp:1", n);
            cache.commit(&fx.job(&format!("j{n}"), &r, &bytes)).unwrap();
            r.artifact_ref(BuiltinArtifactKind::Transcript)
        })
        .collect();
    drop(cache);
    lose_index(&fx);
    let dir = fx.root().join("transcript");
    let file = |i: usize| dir.join(format!("{}.json", refs[i].hex16));
    let meta = |i: usize| dir.join(format!("{}.meta.json", refs[i].hex16));
    fs::write(meta(0), b"{\"artifact\":").unwrap();
    fs::remove_file(file(1)).unwrap();
    let mut flipped = bytes.clone();
    let last = flipped.len() - 2;
    flipped[last] = if flipped[last] == b' ' { b'\n' } else { b' ' };
    fs::write(file(2), &flipped).unwrap();
    let (mut cache, adopted) = fx.open(None);
    assert_eq!((adopted.adopted, adopted.deleted), (1, 3), "{adopted:?}");
    assert!(adopted.warnings.is_empty(), "{adopted:?}");
    for (i, r) in refs.iter().enumerate().take(3) {
        assert!(!file(i).exists() && !meta(i).exists(), "pair {i}");
        assert!(cache.get(&r.to_string(), None).unwrap().is_none());
    }
    assert!(cache.get(&refs[3].to_string(), None).unwrap().is_some());
}

#[cfg(unix)]
#[test]
fn a_kind_folder_linked_to_an_unreadable_folder_is_gone() {
    // #538 (comment of 2026-11-23): the kind name is checked without following it, so a link
    // to a folder this user cannot search is gone, not `CACHE_IO`; its target is not touched.
    if running_as_root() {
        eprintln!("skipped: this user reads past a folder's mode (root)");
        return;
    }
    let fx = Fx::new();
    let (mut cache, _) = fx.open(None);
    let r = recipe("fp:1", 1);
    cache
        .commit(&fx.job("j1", &r, &transcript_bytes(3)))
        .unwrap();
    drop(cache);
    let dir = fx.root().join("transcript");
    let target = fx.jobs.join("elsewhere");
    fs::rename(&dir, &target).unwrap();
    std::os::unix::fs::symlink(&target, &dir).unwrap();
    let locked = Mode::set(&target, 0o000);
    let (mut cache, adopted) = fx.open(None);
    assert_eq!((adopted.dropped, adopted.deleted), (1, 1), "{adopted:?}");
    assert!(fs::symlink_metadata(&dir).is_err());
    let id = r.artifact_ref(BuiltinArtifactKind::Transcript);
    assert!(cache.get(&id.to_string(), None).unwrap().is_none());
    drop(locked);
    assert!(target.join(format!("{}.json", id.hex16)).exists());
    assert!(target.join(format!("{}.meta.json", id.hex16)).exists());
}

#[cfg(windows)]
#[test]
fn a_kind_folder_junction_is_removed_not_followed() {
    // #616: `remove_file` refuses a directory link or junction, so the adoption removes one with
    // `remove_dir`, which unlinks it and leaves its target's files alone.
    let fx = Fx::new();
    let (mut cache, _) = fx.open(None);
    let r = recipe("fp:1", 1);
    cache
        .commit(&fx.job("j1", &r, &transcript_bytes(3)))
        .unwrap();
    drop(cache);
    let dir = fx.root().join("transcript");
    let target = fx.jobs.join("elsewhere");
    fs::rename(&dir, &target).unwrap();
    let made = std::process::Command::new("cmd")
        .args(["/C", "mklink", "/J"])
        .arg(&dir)
        .arg(&target)
        .output()
        .unwrap();
    assert!(made.status.success(), "{made:?}");
    let (_cache, adopted) = fx.open(None);
    assert_eq!((adopted.dropped, adopted.deleted), (1, 1), "{adopted:?}");
    assert!(fs::symlink_metadata(&dir).is_err(), "the junction is gone");
    let id = r.artifact_ref(BuiltinArtifactKind::Transcript);
    assert!(
        target.join(format!("{}.json", id.hex16)).exists(),
        "its target is untouched"
    );
}
