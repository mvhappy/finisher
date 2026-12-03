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
        .remove_tree(&id, &v("1.0.0"), &other.tree_hash, false)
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
        .remove_tree(&pack_id(), &v("1.0.0"), &a.tree_hash, false)
        .unwrap();
    assert!(!abs(&fx, &a).exists());
    assert_eq!(tree_hash(&abs(&fx, &b)).unwrap(), b.tree_hash);
    // Gone is gone: the same identity again is `PLUGIN_NOT_INSTALLED`, and B stays.
    let e = fx
        .store
        .remove_tree(&pack_id(), &v("1.0.0"), &a.tree_hash, false)
        .unwrap_err();
    assert_eq!(e.code, "PLUGIN_NOT_INSTALLED");
    // A hash that shares only B's 12-character prefix names no tree.
    let near = format!("{}{}", &b.tree_hash[..12], "0".repeat(52));
    assert!(
        fx.store
            .remove_tree(&pack_id(), &v("1.0.0"), &near, false)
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
    // An old-style directory with the same tree is reused as well, not copied beside.
    let legacy = fx
        .plugins()
        .join(format!("store/@acme/pack/1.0.0-{}", &first.tree_hash[..12]));
    fs::rename(abs(&fx, &first), &legacy).unwrap();
    let reused = install(&fx, &m, &default_files());
    assert!(!reused.created);
    assert_eq!(fx.plugins().join(&reused.dir), legacy);
    assert_eq!(listing(&fx.plugins().join("store/@acme/pack")).len(), 1);
    // Another tree of the same version is created; rolling it back by its identity leaves the
    // first.
    let other = install(&fx, &m, &pack_files("other"));
    assert!(other.created);
    fx.store
        .remove_tree(&pack_id(), &v("1.0.0"), &other.tree_hash, false)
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
        .remove_tree(&id, &v("1.0.0"), &old.tree_hash, false)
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
