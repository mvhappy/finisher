//! The analysis cache when its files cannot be read (#510): only a file that is gone (`NotFound`,
//! a folder on its path that is no folder, or not a regular file) is missing, and its row goes;
//! any other failure (a kind folder that lost search permission) is `CACHE_IO` from commit, get,
//! find and the open, and nothing changes: the row, its projects and pins stay.

#![allow(dead_code)]
#![allow(clippy::disallowed_methods)]

#[path = "../src/analysis/adopt.rs"]
mod adopt;
mod analysis_support;
#[path = "../src/analysis/commit.rs"]
mod commit;
#[path = "../src/analysis/index.rs"]
mod index;
#[path = "../src/analysis/store.rs"]
mod store;

use std::fs;

use analysis_support::*;
use fin_core::analysis::{ArtifactKind, BuiltinArtifactKind};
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
