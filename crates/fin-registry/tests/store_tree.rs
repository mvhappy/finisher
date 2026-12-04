//! The package store by exact tree identity (8H Task 8, judge ruling 2): a tree is
//! `(plugin, version, raw full tree hash)`, and a native code package is also found by its
//! platform-free `rest_hash`. Removal and placement touch only the tree they name; a lookup
//! returns only a tree whose full hash it verified.

use crate::support;

use std::fs;
use std::path::{Path, PathBuf};

use fin_plugin_api::PluginId;
use fin_registry::package::{rest_hash, tree_hash};
use fin_registry::plan::{Accept, InstalledPlugin};
use fin_registry::store::TreeHashKind;
use serde_json::{Value, json};
use support::listing;
use support::plans::*;

const OK: Accept = Accept {
    copyleft: false,
    third_party_code: true,
};

fn v(s: &str) -> semver::Version {
    semver::Version::parse(s).unwrap()
}

/// A content pack `1.0.0` whose style file is `style`: one version, one tree per style.
fn pack_files(style: &str) -> Vec<(&'static str, Vec<u8>)> {
    let mut files = default_files();
    files[0].1 = format!(r#"{{"text": {{"note": "{style}"}}}}"#).into_bytes();
    files
}

fn install(fx: &Fx, manifest: &Value, files: &[(&str, Vec<u8>)]) -> InstalledPlugin {
    let plan = fx.plan_target(fx.target(manifest, files)).unwrap();
    fx.store
        .commit(&plan.plan_id, &plan.digest, &OK, NOW)
        .unwrap()
}

fn abs(fx: &Fx, got: &InstalledPlugin) -> PathBuf {
    fx.plugins().join(&got.dir)
}

/// Files of an installed tree writable again, so a test can damage or copy it.
fn writable(dir: &Path) {
    for f in files_under(dir) {
        let p = dir.join(f);
        let mut perms = fs::metadata(&p).unwrap().permissions();
        #[allow(clippy::permissions_set_readonly_false)]
        perms.set_readonly(false);
        fs::set_permissions(&p, perms).unwrap();
    }
}

fn copy_tree(from: &Path, to: &Path) {
    for f in files_under(from) {
        let dest = to.join(&f);
        fs::create_dir_all(dest.parent().unwrap()).unwrap();
        fs::copy(from.join(&f), dest).unwrap();
    }
}

fn pack_id() -> PluginId {
    PluginId::parse("@acme/pack").unwrap()
}

#[test]
fn lookup_matches_native_package_by_rest_hash() {
    let fx = Fx::new();
    let m = code("@acme/tool", "1.0.0", json!([]));
    let got = install(&fx, &m, &default_files());
    let dir = abs(&fx, &got);
    let rest = rest_hash(&dir).unwrap();
    let id = PluginId::parse("@acme/tool").unwrap();
    // Another platform's assembly of the same release: other executables, the same rest.
    let mut files = default_files();
    files[2].1 = b"#!/bin/sh\nexit 1\n".to_vec();
    let other = install(&fx, &m, &files);
    assert_ne!(other.tree_hash, got.tree_hash);
    assert_eq!(rest_hash(&abs(&fx, &other)).unwrap(), rest);

    let found = fx
        .store
        .lookup(&id, &v("1.0.0"), &rest, TreeHashKind::Rest)
        .expect("a tree with the pinned rest hash");
    assert!([&got.tree_hash, &other.tree_hash].contains(&&found.tree_hash));
    assert_eq!(tree_hash(&found.dir).unwrap(), found.tree_hash);
    assert_eq!(rest_hash(&found.dir).unwrap(), rest);
    // The raw hash is not a rest hash, nor the other way round.
    assert!(
        fx.store
            .lookup(&id, &v("1.0.0"), &got.tree_hash, TreeHashKind::Rest)
            .is_none()
    );
    assert!(
        fx.store
            .lookup(&id, &v("1.0.0"), &rest, TreeHashKind::Raw)
            .is_none()
    );
    // A tree whose executable changed after install keeps its rest hash but not its full
    // hash: it is never returned.
    fx.store
        .remove_tree(&id, &v("1.0.0"), &other.tree_hash, &other.dir, false)
        .unwrap();
    writable(&dir);
    fs::write(dir.join("bin/tool"), b"#!/bin/sh\nexit 2\n").unwrap();
    assert_eq!(rest_hash(&dir).unwrap(), rest);
    assert!(
        fx.store
            .lookup(&id, &v("1.0.0"), &rest, TreeHashKind::Rest)
            .is_none()
    );
}

#[test]
fn remove_tree_leaves_other_tree_of_same_version() {
    let fx = Fx::new();
    let m = content("@acme/pack", "1.0.0");
    let a = install(&fx, &m, &pack_files("a"));
    let b = install(&fx, &m, &pack_files("b"));
    assert_ne!(a.dir, b.dir);
    // The store lists each tree with its full hash.
    let mut listed: Vec<(String, Option<String>)> = fx
        .store
        .installed_dirs()
        .into_iter()
        .map(|t| (t.dir, t.tree_hash))
        .collect();
    listed.sort();
    let mut want = vec![
        (a.dir.clone(), Some(a.tree_hash.clone())),
        (b.dir.clone(), Some(b.tree_hash.clone())),
    ];
    want.sort();
    assert_eq!(listed, want);

    fx.store
        .remove_tree(&pack_id(), &v("1.0.0"), &a.tree_hash, &a.dir, false)
        .unwrap();
    assert!(!abs(&fx, &a).exists());
    assert_eq!(tree_hash(&abs(&fx, &b)).unwrap(), b.tree_hash);
    // Gone is gone: the same identity again is `PLUGIN_NOT_INSTALLED`, and B stays.
    let e = fx
        .store
        .remove_tree(&pack_id(), &v("1.0.0"), &a.tree_hash, &a.dir, false)
        .unwrap_err();
    assert_eq!(e.code, "PLUGIN_NOT_INSTALLED");
    // A hash that shares only B's 12-character prefix names no tree.
    let near = format!("{}{}", &b.tree_hash[..12], "0".repeat(52));
    assert!(
        fx.store
            .remove_tree(&pack_id(), &v("1.0.0"), &near, &b.dir, false)
            .is_err()
    );
    assert!(abs(&fx, &b).exists());
}

/// A directory named as before 8H (`<version>-<hash12>`) that holds another tree than its
/// name says: an install whose hash has that prefix goes beside it, never over it.
#[test]
fn place_never_replaces_different_tree() {
    let fx = Fx::new();
    let m = content("@acme/pack", "1.0.0");
    let x = install(&fx, &m, &pack_files("x"));
    let target = fx.target(&m, &pack_files("z"));
    let plan = fx.plan_target(target).unwrap();
    let z_hash = plan.tree_hash.clone();
    let legacy = fx
        .plugins()
        .join(format!("store/@acme/pack/1.0.0-{}", &z_hash[..12]));
    copy_tree(&abs(&fx, &x), &legacy);
    let z = fx
        .store
        .commit(&plan.plan_id, &plan.digest, &OK, NOW)
        .unwrap();
    assert_eq!(
        tree_hash(&legacy).unwrap(),
        x.tree_hash,
        "the tree there stays"
    );
    assert_ne!(abs(&fx, &z), legacy);
    assert_eq!(tree_hash(&abs(&fx, &z)).unwrap(), z_hash);
    assert_eq!(
        z.dir,
        format!("store/@acme/pack/1.0.0-{z_hash}"),
        "a new tree is named by its full hash"
    );
}

#[test]
fn lookup_verifies_full_hash() {
    let fx = Fx::new();
    let got = install(&fx, &content("@acme/pack", "1.0.0"), &default_files());
    let dir = abs(&fx, &got);
    let found = fx
        .store
        .lookup(&pack_id(), &v("1.0.0"), &got.tree_hash, TreeHashKind::Raw)
        .unwrap();
    assert_eq!(
        (found.dir.as_path(), found.tree_hash.as_str()),
        (dir.as_path(), got.tree_hash.as_str())
    );
    // Only the prefix the old directory names carried: not this tree.
    let near = format!("{}{}", &got.tree_hash[..12], "0".repeat(52));
    assert!(
        fx.store
            .lookup(&pack_id(), &v("1.0.0"), &near, TreeHashKind::Raw)
            .is_none()
    );
    // Another version's name never answers.
    assert!(
        fx.store
            .lookup(&pack_id(), &v("1.0.1"), &got.tree_hash, TreeHashKind::Raw)
            .is_none()
    );
    // A file changed in place: the name still says the hash, the files do not.
    writable(&dir);
    fs::write(dir.join("styles/bold.json"), b"{\"text\": 9}").unwrap();
    assert!(
        fx.store
            .lookup(&pack_id(), &v("1.0.0"), &got.tree_hash, TreeHashKind::Raw)
            .is_none()
    );
    // An old-style directory is found only when its files hash to the full hash asked for.
    let fx = Fx::new();
    let got = install(&fx, &content("@acme/pack", "1.0.0"), &default_files());
    let legacy = fx
        .plugins()
        .join(format!("store/@acme/pack/1.0.0-{}", &got.tree_hash[..12]));
    fs::rename(abs(&fx, &got), &legacy).unwrap();
    let found = fx
        .store
        .lookup(&pack_id(), &v("1.0.0"), &got.tree_hash, TreeHashKind::Raw)
        .unwrap();
    assert_eq!(found.dir, legacy);
}

#[test]
fn rollback_removes_only_tree_it_created() {
    let fx = Fx::new();
    let m = content("@acme/pack", "1.0.0");
    let first = install(&fx, &m, &default_files());
    assert!(first.created, "a fresh tree is the commit's own");
    // The same tree again (a refill, a reinstall, a tree kept for a pin): the commit reuses
    // the verified directory and says it did not create it, so its rollback leaves it.
    let again = install(&fx, &m, &default_files());
    assert_eq!(again.dir, first.dir);
    assert!(!again.created);
    // An old-style directory with the same tree is left for its row; the commit publishes the
    // tree under its full-hash name, its own.
    let legacy = fx
        .plugins()
        .join(format!("store/@acme/pack/1.0.0-{}", &first.tree_hash[..12]));
    fs::rename(abs(&fx, &first), &legacy).unwrap();
    let published = install(&fx, &m, &default_files());
    assert!(published.created);
    assert_eq!(published.dir, first.dir);
    assert_eq!(tree_hash(&legacy).unwrap(), first.tree_hash);
    // Another tree of the same version is created; rolling it back by its identity leaves the
    // first.
    let other = install(&fx, &m, &pack_files("other"));
    assert!(other.created);
    fx.store
        .remove_tree(&pack_id(), &v("1.0.0"), &other.tree_hash, &other.dir, false)
        .unwrap();
    assert_eq!(tree_hash(&legacy).unwrap(), first.tree_hash);
    assert!(!abs(&fx, &other).exists());
}

/// A bundled plugin rebuilt with the same version (the app was rebuilt): the new tree is placed
/// beside the old one, and removing the old one by its identity leaves the new.
#[test]
fn bundled_rebuild_keeps_old_tree() {
    let fx = Fx::new();
    let m = content("@finisher/pack", "1.0.0");
    let id = PluginId::parse("@finisher/pack").unwrap();
    let req = fin_registry::plan::PlanRequest {
        id: "@finisher/pack".into(),
        ..Default::default()
    };
    let place = |files: &[(&str, Vec<u8>)]| {
        let plan = fx.plan(fx.bundled(&m, files), &req).unwrap();
        fx.store
            .commit(&plan.plan_id, &plan.digest, &OK, NOW)
            .unwrap()
    };
    let old = place(&pack_files("old"));
    let new = place(&pack_files("new"));
    assert_ne!(old.dir, new.dir);
    assert_eq!(tree_hash(&abs(&fx, &old)).unwrap(), old.tree_hash);
    fx.store
        .remove_tree(&id, &v("1.0.0"), &old.tree_hash, &old.dir, false)
        .unwrap();
    assert!(!abs(&fx, &old).exists());
    assert_eq!(tree_hash(&abs(&fx, &new)).unwrap(), new.tree_hash);
}

/// (Regression, ruling 2.) Executables come only from a native runtime: a content pack that
/// names a runtime is refused, so a content pack's raw tree hash is the same on every OS.
#[test]
fn content_pack_with_runtime_refused() {
    let fx = Fx::new();
    let mut m = content("@acme/pack", "1.0.0");
    m["runtime"] = json!({ "type": "native", "exec": { "linux-x64": "bin/tool" } });
    let e = fx.plan_target(fx.target(&m, &default_files())).unwrap_err();
    assert_eq!(e.code, "PLUGIN_MANIFEST_INVALID");
    assert!(
        json!(e.details).to_string().contains("contentRuntime"),
        "{:?}",
        e.details
    );
}

/// Review blocker 1: removal targets the one folder it is given, checked against the identity
/// asked for; a row's folder holding the same bytes elsewhere stays.
#[test]
fn remove_tree_removes_only_the_selected_folder() {
    let fx = Fx::new();
    let m = content("@acme/pack", "1.0.0");
    let a = install(&fx, &m, &pack_files("a"));
    // A folder named before 8H for another tree B that now holds A's bytes (a row names it).
    let legacy_name = format!("1.0.0-{}", "b".repeat(12));
    let legacy = fx.plugins().join("store/@acme/pack").join(&legacy_name);
    copy_tree(&abs(&fx, &a), &legacy);
    assert_eq!(tree_hash(&legacy).unwrap(), a.tree_hash);
    // A wrong identity for the folder given removes nothing.
    let e = fx
        .store
        .remove_tree(&pack_id(), &v("1.0.0"), &"b".repeat(64), &a.dir, false)
        .unwrap_err();
    assert_eq!(e.code, "PLUGIN_NOT_INSTALLED");
    assert!(abs(&fx, &a).exists());
    // A folder of another version, or outside the plugin, is never selected.
    assert!(
        fx.store
            .remove_tree(&pack_id(), &v("1.0.1"), &a.tree_hash, &a.dir, false)
            .is_err()
    );
    assert!(
        fx.store
            .remove_tree(
                &pack_id(),
                &v("1.0.0"),
                &a.tree_hash,
                "store/@acme/other/x",
                false
            )
            .is_err()
    );
    fx.store
        .remove_tree(&pack_id(), &v("1.0.0"), &a.tree_hash, &a.dir, false)
        .unwrap();
    assert!(!abs(&fx, &a).exists());
    assert_eq!(
        tree_hash(&legacy).unwrap(),
        a.tree_hash,
        "the row's folder stays"
    );
}

/// Review blocker 3: an old-style folder's 12-character name is no proof of its raw hash, so
/// it never answers a rest lookup, even when its files hash to a name-consistent value.
#[test]
fn legacy_folder_never_answers_rest_lookup() {
    let fx = Fx::new();
    let id = PluginId::parse("@acme/tool").unwrap();
    let got = install(
        &fx,
        &code("@acme/tool", "1.0.0", json!([])),
        &default_files(),
    );
    let dir = abs(&fx, &got);
    let rest = rest_hash(&dir).unwrap();
    // The executable changes, and the folder is renamed after the changed bytes' prefix.
    writable(&dir);
    fs::write(dir.join("bin/tool"), b"#!/bin/sh\nexit 7\n").unwrap();
    let changed = tree_hash(&dir).unwrap();
    let legacy = fx
        .plugins()
        .join(format!("store/@acme/tool/1.0.0-{}", &changed[..12]));
    fs::rename(&dir, &legacy).unwrap();
    assert!(
        fx.store
            .lookup(&id, &v("1.0.0"), &rest, TreeHashKind::Rest)
            .is_none()
    );
    // A raw lookup of the full hash still finds it: that hash is asked for, not inferred.
    assert_eq!(
        fx.store
            .lookup(&id, &v("1.0.0"), &changed, TreeHashKind::Raw)
            .map(|f| f.dir),
        Some(legacy)
    );
}

/// Review should-fix 7: only a native-runtime code package answers a rest lookup.
#[test]
fn content_pack_never_answers_rest_lookup() {
    let fx = Fx::new();
    let got = install(&fx, &content("@acme/pack", "1.0.0"), &default_files());
    let rest = rest_hash(&abs(&fx, &got)).unwrap();
    assert!(
        fx.store
            .lookup(&pack_id(), &v("1.0.0"), &rest, TreeHashKind::Rest)
            .is_none()
    );
}

/// Review should-fix 6: a version as long as validation allows still gives path components
/// of at most 255 bytes, and is listed, found and removed by its identity.
#[test]
fn longest_version_fits_a_path_component() {
    let fx = Fx::new();
    let version = format!("1.0.0-{}", "a".repeat(240));
    let m = content("@acme/pack", &version);
    let got = install(&fx, &m, &default_files());
    for part in got.dir.split('/') {
        assert!(part.len() <= 255, "{} bytes", part.len());
    }
    let listed: Vec<_> = fx
        .store
        .installed_dirs()
        .into_iter()
        .map(|t| (t.version, t.tree_hash, t.dir))
        .collect();
    assert_eq!(
        listed,
        [(
            version.clone(),
            Some(got.tree_hash.clone()),
            got.dir.clone()
        )]
    );
    let found = fx
        .store
        .lookup(&pack_id(), &v(&version), &got.tree_hash, TreeHashKind::Raw)
        .unwrap();
    assert_eq!(found.dir, abs(&fx, &got));
    // Another version's name never answers for it.
    assert!(
        fx.store
            .lookup(&pack_id(), &v("1.0.0"), &got.tree_hash, TreeHashKind::Raw)
            .is_none()
    );
    fx.store
        .remove_tree(&pack_id(), &v(&version), &got.tree_hash, &got.dir, false)
        .unwrap();
    assert!(!abs(&fx, &got).exists());
}

/// Review should-fix 5: two handles on one store place one tree once: exactly one commit
/// creates it, and none replaces the copy another placed.
#[test]
fn two_handles_place_one_tree_once() {
    let fx = Fx::new();
    let m = content("@acme/pack", "1.0.0");
    let t = fx.target(&m, &default_files());
    for _ in 0..4 {
        let plans: Vec<_> = (0..6).map(|_| fx.plan_target(t.clone()).unwrap()).collect();
        let barrier = std::sync::Barrier::new(plans.len());
        let created: Vec<bool> = std::thread::scope(|s| {
            let handles: Vec<_> = plans
                .iter()
                .map(|plan| {
                    let barrier = &barrier;
                    let base = fx.plugins().to_path_buf();
                    s.spawn(move || {
                        let store = fin_registry::Store::open(&base).unwrap();
                        barrier.wait();
                        store
                            .commit(&plan.plan_id, &plan.digest, &OK, NOW)
                            .unwrap()
                            .created
                    })
                })
                .collect();
            handles.into_iter().map(|h| h.join().unwrap()).collect()
        });
        let dirs = listing(&fx.plugins().join("store/@acme/pack"));
        assert_eq!(dirs.len(), 1, "{dirs:?}");
        let made = created.iter().filter(|c| **c).count();
        assert_eq!(made, 1, "{created:?}");
        // The round's tree goes, so the next round races to create it again.
        let only = fx.plugins().join("store/@acme/pack").join(&dirs[0]);
        assert_eq!(tree_hash(&only).unwrap(), plans[0].tree_hash);
        let rel = format!("store/@acme/pack/{}", dirs[0]);
        fx.store
            .remove_tree(&pack_id(), &v("1.0.0"), &plans[0].tree_hash, &rel, false)
            .unwrap();
    }
}

/// Re-review blocker 2: the same bytes as a native package installed before 8H (an old-style
/// folder, which never answers a rest lookup) are published under their full-hash name, so a
/// rest lookup finds them; the old folder stays for its row.
#[test]
fn legacy_native_package_published_under_full_hash() {
    let fx = Fx::new();
    let id = PluginId::parse("@acme/tool").unwrap();
    let m = code("@acme/tool", "1.0.0", json!([]));
    let first = install(&fx, &m, &default_files());
    let rest = rest_hash(&abs(&fx, &first)).unwrap();
    let legacy = fx
        .plugins()
        .join(format!("store/@acme/tool/1.0.0-{}", &first.tree_hash[..12]));
    fs::rename(abs(&fx, &first), &legacy).unwrap();
    assert!(
        fx.store
            .lookup(&id, &v("1.0.0"), &rest, TreeHashKind::Rest)
            .is_none()
    );
    let again = install(&fx, &m, &default_files());
    assert!(again.created, "this commit made the full-hash folder");
    assert_eq!(again.dir, first.dir);
    let found = fx
        .store
        .lookup(&id, &v("1.0.0"), &rest, TreeHashKind::Rest)
        .expect("found by rest hash");
    assert_eq!(found.dir, abs(&fx, &again));
    assert_eq!(
        tree_hash(&legacy).unwrap(),
        first.tree_hash,
        "the old folder stays"
    );
    // Once published, the same bytes again reuse it.
    assert!(!install(&fx, &m, &default_files()).created);
}

/// Re-review optional A: a full-hash folder names its tree by itself, so one whose version
/// cannot be read (a long version's tag, its manifest unreadable) is still removed by name.
#[test]
fn orphan_long_version_folder_removed_by_name() {
    let fx = Fx::new();
    let version = format!("1.0.0-{}", "a".repeat(240));
    let got = install(&fx, &content("@acme/pack", &version), &default_files());
    let dir = abs(&fx, &got);
    writable(&dir);
    fs::write(dir.join("finisher-plugin.json"), b"not json").unwrap();
    let listed = fx.store.installed_dirs();
    assert_eq!(listed.len(), 1);
    assert_eq!(listed[0].version, "", "no version to read");
    // Another hash, or an old-style folder, is never removed by name.
    assert!(
        fx.store
            .remove_folder(&pack_id(), &"0".repeat(64), &got.dir, false)
            .is_err()
    );
    fx.store
        .remove_folder(&pack_id(), &got.tree_hash, &got.dir, false)
        .unwrap();
    assert!(!dir.exists());
    let legacy = install(&fx, &content("@acme/pack", "1.0.0"), &default_files());
    let old = fx.plugins().join(format!(
        "store/@acme/pack/1.0.0-{}",
        &legacy.tree_hash[..12]
    ));
    fs::rename(abs(&fx, &legacy), &old).unwrap();
    let rel = format!("store/@acme/pack/1.0.0-{}", &legacy.tree_hash[..12]);
    assert!(
        fx.store
            .remove_folder(&pack_id(), &legacy.tree_hash, &rel, false)
            .is_err()
    );
    assert!(old.exists());
}

/// Bundle review blocker 1: start-up reconciliation reads a tagged folder's manifest as
/// validation does. A manifest that is a link is never followed (the folder lists with no
/// version), and one that is a FIFO is never opened, so the scan cannot hang on it.
#[cfg(unix)]
#[test]
fn installed_dirs_reads_no_linked_or_fifo_manifest() {
    use std::ffi::CString;
    use std::os::unix::ffi::OsStrExt;
    use std::sync::mpsc;
    use std::time::Duration;
    let fx = Fx::new();
    let version = format!("1.0.0-{}", "a".repeat(240));
    let got = install(&fx, &content("@acme/pack", &version), &default_files());
    let dir = abs(&fx, &got);
    let manifest = dir.join("finisher-plugin.json");
    let scan = |what: &str| {
        let (store, base) = (fx.store.clone(), fx.plugins().to_path_buf());
        let (tx, rx) = mpsc::channel();
        std::thread::spawn(move || {
            let dirs = store.installed_dirs();
            let manifests = fin_registry::store::Store::installed_manifests_in(&base);
            let _ = tx.send((dirs, manifests));
        });
        rx.recv_timeout(Duration::from_secs(20))
            .unwrap_or_else(|_| panic!("the store scan hung on a {what} manifest"))
    };
    let (dirs, manifests) = scan("regular");
    assert_eq!(dirs[0].version, version);
    assert_eq!(manifests.len(), 1);

    // A link to the same, valid manifest outside the tree: never followed.
    let outside = fx.plugins().join("manifest-outside.json");
    fs::copy(&manifest, &outside).unwrap();
    fs::remove_file(&manifest).unwrap();
    std::os::unix::fs::symlink(&outside, &manifest).unwrap();
    let (dirs, manifests) = scan("linked");
    assert_eq!(dirs.len(), 1);
    assert_eq!(dirs[0].version, "", "a linked manifest is not read");
    assert_eq!(dirs[0].dir, got.dir);
    assert!(manifests.is_empty());

    // A FIFO in its place: never opened (opening one for reading blocks until a writer comes).
    fs::remove_file(&manifest).unwrap();
    let c = CString::new(manifest.as_os_str().as_bytes()).unwrap();
    // SAFETY: `c` is a NUL-terminated path that outlives the call.
    assert_eq!(unsafe { libc::mkfifo(c.as_ptr(), 0o644) }, 0);
    let (dirs, manifests) = scan("FIFO");
    assert_eq!(dirs.len(), 1);
    assert_eq!(dirs[0].version, "", "a FIFO manifest is not read");
    assert!(manifests.is_empty());
}

/// Re-review 2, blocker 1: a purge that cannot see the data (its publisher folder unsearchable)
/// fails with `IO_ERROR` and leaves the data for a retry, never reports it gone.
#[cfg(unix)]
#[test]
fn purge_fails_on_unreadable_data() {
    use std::os::unix::fs::PermissionsExt;
    let fx = Fx::new();
    let got = install(&fx, &content("@acme/pack", "1.0.0"), &default_files());
    let publisher = fx.plugins().join("pdata/@acme");
    let data = publisher.join("pack/_/owner");
    fs::create_dir_all(&data).unwrap();
    fs::write(data.join("state.json"), b"{}").unwrap();
    let mode = |m: u32| fs::set_permissions(&publisher, fs::Permissions::from_mode(m)).unwrap();
    mode(0o000);
    if fs::read_dir(&publisher).is_ok() {
        mode(0o755);
        return; // root reads it anyway: nothing to refuse
    }
    let err = fx
        .store
        .remove_tree(&pack_id(), &v("1.0.0"), &got.tree_hash, &got.dir, true)
        .unwrap_err();
    mode(0o755);
    assert_eq!(err.code, "IO_ERROR", "{err:?}");
    assert!(
        data.join("state.json").exists(),
        "the data stays for a retry"
    );
    // The retry (no folder left) purges it.
    fx.store.remove_folder(&pack_id(), "", "", true).unwrap();
    assert!(!data.exists());
}

/// Re-review 2, blocker 2: removal by name takes only a folder enumerated under the plugin's
/// root whose name is a version (or a long version's tag) and the hash: `..`, an absolute
/// path, a name that is no version, a symbolic link or a name no child has is
/// refused, and what it names stays.
#[test]
fn remove_by_name_takes_only_a_real_child_folder() {
    let fx = Fx::new();
    let got = install(&fx, &content("@acme/pack", "1.0.0"), &default_files());
    let h = got.tree_hash.clone();
    let root = fx.plugins().join("store/@acme/pack");
    let outside = fx.plugins().join("outside");
    fs::create_dir_all(&outside).unwrap();
    fs::write(outside.join("keep.txt"), b"keep").unwrap();
    // Children whose names carry the hash but no version (a drive prefix only in the Windows
    // test below: joined there, it would leave the store).
    let children = [format!("..-{h}"), format!("bogus-{h}"), format!("v~zz-{h}")];
    for c in &children {
        fs::create_dir_all(root.join(c)).unwrap();
    }
    #[cfg(unix)]
    std::os::unix::fs::symlink(&outside, root.join(format!("2.0.0-{h}"))).unwrap();
    let mut names: Vec<String> = children.to_vec();
    names.extend([
        format!("2.0.0-{h}"),
        format!("3.0.0-{h}"),
        format!("../outside-{h}"),
        format!("{}-{h}", outside.display()),
    ]);
    for name in &names {
        let rel = format!("store/@acme/pack/{name}");
        let err = fx
            .store
            .remove_folder(&pack_id(), &h, &rel, false)
            .unwrap_err();
        assert_eq!(err.code, "PLUGIN_NOT_INSTALLED", "{name}");
    }
    for c in &children {
        assert!(root.join(c).is_dir(), "{c} stays");
    }
    assert!(outside.join("keep.txt").exists());
    // The real one goes.
    fx.store
        .remove_folder(&pack_id(), &h, &got.dir, false)
        .unwrap();
    assert!(!abs(&fx, &got).exists());
}

/// A drive-relative name (`C:-<hash>`) would replace the base when joined on Windows: refused,
/// without any such path made.
#[cfg(windows)]
#[test]
fn remove_by_name_refuses_a_drive_prefix() {
    let fx = Fx::new();
    let got = install(&fx, &content("@acme/pack", "1.0.0"), &default_files());
    let rel = format!("store/@acme/pack/C:-{}", got.tree_hash);
    let err = fx
        .store
        .remove_folder(&pack_id(), &got.tree_hash, &rel, false)
        .unwrap_err();
    assert_eq!(err.code, "PLUGIN_NOT_INSTALLED");
    assert!(abs(&fx, &got).exists());
}

/// Re-review 3, blocker 1: removal never follows a symbolic link out of the store. A plugin
/// root, or its publisher folder, that is a link is refused with `IO_ERROR`, and the tree it
/// points at stays.
#[cfg(unix)]
#[test]
fn removal_refuses_a_linked_plugin_root() {
    let fx = Fx::new();
    let got = install(&fx, &content("@acme/pack", "1.0.0"), &default_files());
    let publisher = fx.plugins().join("store/@acme");
    let elsewhere = fx.plugins().join("elsewhere");
    fs::create_dir_all(&elsewhere).unwrap();
    // The name folder is a link.
    fs::rename(publisher.join("pack"), elsewhere.join("pack")).unwrap();
    std::os::unix::fs::symlink(elsewhere.join("pack"), publisher.join("pack")).unwrap();
    let kept = elsewhere
        .join("pack")
        .join(got.dir.rsplit('/').next().unwrap());
    let refused = |fx: &Fx| {
        let e = fx
            .store
            .remove_tree(&pack_id(), &v("1.0.0"), &got.tree_hash, &got.dir, true)
            .unwrap_err();
        assert_eq!(e.code, "IO_ERROR", "{e:?}");
        let e = fx
            .store
            .remove_folder(&pack_id(), &got.tree_hash, &got.dir, false)
            .unwrap_err();
        assert_eq!(e.code, "IO_ERROR", "{e:?}");
        assert!(
            kept.join("finisher-plugin.json").exists(),
            "the target stays"
        );
    };
    refused(&fx);
    // The publisher folder is a link.
    fs::remove_file(publisher.join("pack")).unwrap();
    fs::remove_dir(&publisher).unwrap();
    fs::rename(&elsewhere, fx.plugins().join("elsewhere2")).unwrap();
    let moved = fx.plugins().join("elsewhere2");
    std::os::unix::fs::symlink(&moved, &publisher).unwrap();
    let kept2 = moved.join("pack").join(got.dir.rsplit('/').next().unwrap());
    let e = fx
        .store
        .remove_tree(&pack_id(), &v("1.0.0"), &got.tree_hash, &got.dir, false)
        .unwrap_err();
    assert_eq!(e.code, "IO_ERROR", "{e:?}");
    assert!(
        kept2.join("finisher-plugin.json").exists(),
        "the target stays"
    );
}
