//! The compiled-in `BUNDLED_PLUGINS` list (8A plan Task 10, Decision 24): it is made from the
//! files under `resources/plugins/bundled/`, names only plugins the journal's table knows, and
//! `verify` refuses a tree that differs by a byte. The crate is a napi `cdylib` with nothing to
//! link natively, so this includes the napi-free `src/bundled.rs`.

#![allow(dead_code)]
// Reads the app's own resources/plugins/bundled folder and temporary trees by path.
#![allow(clippy::disallowed_methods)]

#[path = "../src/bundled.rs"]
mod bundled;

use std::fs;
use std::path::{Path, PathBuf};

use bundled::{BUNDLED_PLUGINS, compiled, verify};
use fin_core::events::names::bundled_plugin_name;
use fin_plugin_api::{Manifest, SourceClass, StructuralChecks, ValidateCtx, host_api, validate};
use fin_registry::package::{rest_hash, tree_hash};
use fin_registry::plan::DirFiles;

fn resources() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../resources/plugins/bundled")
}

fn folders() -> Vec<PathBuf> {
    let mut v: Vec<PathBuf> = fs::read_dir(resources())
        .unwrap()
        .map(|e| e.unwrap().path())
        .filter(|p| p.is_dir())
        .collect();
    v.sort();
    v
}

fn copy_tree(from: &Path, to: &Path) {
    fs::create_dir_all(to).unwrap();
    for e in fs::read_dir(from).unwrap() {
        let e = e.unwrap();
        let dest = to.join(e.file_name());
        if e.path().is_dir() {
            copy_tree(&e.path(), &dest);
        } else {
            fs::copy(e.path(), dest).unwrap();
        }
    }
}

fn captions(out: &[bundled::Verified]) -> &bundled::Verified {
    out.iter()
        .find(|v| v.id == "@finisher/captions-basic")
        .expect("captions-basic is checked")
}

#[test]
fn list_is_made_from_the_files() {
    let list = compiled();
    assert_eq!(list.len(), folders().len());
    for dir in folders() {
        let name = dir.file_name().unwrap().to_str().unwrap();
        let entry = list
            .iter()
            .find(|e| e.folder() == name)
            .unwrap_or_else(|| panic!("{name} is not in the compiled-in list"));
        assert_eq!(entry.id, format!("@finisher/{name}"));
        let manifest: Manifest =
            serde_json::from_slice(&fs::read(dir.join("finisher-plugin.json")).unwrap()).unwrap();
        // A native package's whole hash exists only when the build assembled its executables
        // (8C Decision 18; `tests/bundled_native.rs`); its platform-free hash always.
        if manifest.executables().is_empty() {
            assert_eq!(entry.tree_hash, Some(tree_hash(&dir).unwrap()));
            assert_eq!(entry.rest_hash, None);
        } else {
            assert_eq!(entry.rest_hash, Some(rest_hash(&dir).unwrap()));
        }
        assert_eq!(manifest.id.to_string(), entry.id);
        assert_eq!(manifest.version.to_string(), entry.version);
    }
    assert_eq!(BUNDLED_PLUGINS.len(), list.len());
}

#[test]
fn every_bundled_plugin_has_a_journal_name() {
    for e in compiled() {
        assert!(
            bundled_plugin_name(&e.id).is_some(),
            "{} is missing from fin-core's BUNDLED_PLUGINS table, so the journal would hash it",
            e.id
        );
    }
}

/// The repository's content packs validate as they are; a native package validates once
/// assembled (`tests/bundled_native.rs`: the repository's tree holds no executable).
#[test]
fn bundled_trees_validate_as_bundled_plugins() {
    for dir in folders() {
        let bytes = fs::read(dir.join("finisher-plugin.json")).unwrap();
        let manifest: Manifest = serde_json::from_slice(&bytes).unwrap();
        if !manifest.executables().is_empty() {
            continue;
        }
        let ctx = ValidateCtx {
            host_api: host_api(),
            features: fin_plugin_api::host_features(),
            platform: None,
            source: SourceClass::Bundled,
            node: None,
            content_checks: &StructuralChecks,
        };
        validate(&bytes, &DirFiles(&dir), &ctx)
            .unwrap_or_else(|e| panic!("{} does not validate: {e:?}", dir.display()));
        // The reserved publisher is for bundled plugins only.
        let registry = ValidateCtx {
            source: SourceClass::Registry,
            ..ctx
        };
        assert!(validate(&bytes, &DirFiles(&dir), &registry).is_err());
    }
}

/// The three styles are the built-in presets (`preset:bold|clean|punch`) without their ids.
#[test]
fn captions_basic_styles_are_the_presets() {
    let dir = resources().join("captions-basic/styles");
    for name in ["bold", "clean", "punch"] {
        let file: serde_json::Value =
            serde_json::from_slice(&fs::read(dir.join(format!("{name}.json"))).unwrap()).unwrap();
        let preset = fin_core::captions::presets::preset(&format!("preset:{name}")).unwrap();
        let mut want = serde_json::to_value(preset).unwrap();
        want.as_object_mut().unwrap().remove("id");
        assert_eq!(file, want, "{name}.json drifted from preset:{name}");
    }
}

#[test]
fn the_shipped_resources_verify() {
    let out = verify(&resources(), &compiled());
    assert!(!out.is_empty());
    // A native package of the repository's tree has no executable: left out (Decision 18).
    assert!(
        out.iter().all(|v| (v.ok || v.omitted) && v.code.is_none()),
        "{out:?}"
    );
}

#[test]
fn a_changed_byte_is_a_mismatch() {
    let tmp = tempfile::tempdir().unwrap();
    copy_tree(&resources(), tmp.path());
    assert!(captions(&verify(tmp.path(), &compiled())).ok);
    let style = tmp.path().join("captions-basic/styles/bold.json");
    let mut bytes = fs::read(&style).unwrap();
    bytes.push(b' ');
    fs::write(&style, bytes).unwrap();
    let out = verify(tmp.path(), &compiled());
    let out = captions(&out);
    assert!(!out.ok);
    assert_eq!(out.code, Some("PLUGIN_BUNDLED_MISMATCH"));
    assert_eq!(out.reason, Some("treeHash"));
}

#[test]
fn an_added_missing_or_renamed_file_is_a_mismatch() {
    let tmp = tempfile::tempdir().unwrap();
    copy_tree(&resources(), tmp.path());
    let root = tmp.path().join("captions-basic");
    fs::write(root.join("styles/extra.json"), b"{}").unwrap();
    assert_eq!(
        captions(&verify(tmp.path(), &compiled())).reason,
        Some("treeHash")
    );
    fs::remove_file(root.join("styles/extra.json")).unwrap();
    fs::rename(
        root.join("styles/clean.json"),
        root.join("styles/neat.json"),
    )
    .unwrap();
    assert_eq!(
        captions(&verify(tmp.path(), &compiled())).reason,
        Some("treeHash")
    );
    fs::remove_dir_all(&root).unwrap();
    let out = verify(tmp.path(), &compiled());
    assert_eq!(captions(&out).reason, Some("missing"));
    assert_eq!(captions(&out).code, Some("PLUGIN_BUNDLED_MISMATCH"));
}

#[cfg(unix)]
#[test]
fn a_symlink_in_the_tree_is_unreadable_not_ok() {
    let tmp = tempfile::tempdir().unwrap();
    copy_tree(&resources(), tmp.path());
    std::os::unix::fs::symlink(
        "/etc/passwd",
        tmp.path().join("captions-basic/styles/link.json"),
    )
    .unwrap();
    let out = verify(tmp.path(), &compiled());
    assert!(!captions(&out).ok);
    assert_eq!(captions(&out).reason, Some("unreadable"));
}

/// P0 Task 8: `@finisher/formats` is a bundled content pack contributing the four first-party
/// format templates, valid as a bundled plugin (and refused from a registry: reserved publisher).
#[test]
fn formats_manifest_validates_as_bundled() {
    let dir = resources().join("formats");
    let bytes = fs::read(dir.join("finisher-plugin.json")).expect("the formats pack ships");
    let manifest: Manifest = serde_json::from_slice(&bytes).unwrap();
    assert_eq!(manifest.id.to_string(), "@finisher/formats");
    assert!(manifest.executables().is_empty(), "a content pack");
    let ctx = ValidateCtx {
        host_api: host_api(),
        features: fin_plugin_api::host_features(),
        platform: None,
        source: SourceClass::Bundled,
        node: None,
        content_checks: &StructuralChecks,
    };
    validate(&bytes, &DirFiles(&dir), &ctx).unwrap_or_else(|e| panic!("formats: {e:?}"));
    let v: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
    let files: Vec<&str> = v["contributes"]["formatTemplates"]
        .as_array()
        .unwrap()
        .iter()
        .map(|f| f.as_str().unwrap())
        .collect();
    assert_eq!(
        files,
        [
            "templates/social-9x16-1080p.json",
            "templates/master-16x9-1080p.json",
            "templates/master-16x9-2160p.json",
            "templates/av1-web.json",
        ]
    );
    assert!(compiled().iter().any(|e| e.id == "@finisher/formats"));
}

/// P0 Task 10: `@finisher/agents` is a bundled content pack contributing the seven roles, the
/// saved prompt `make-shorts` and the twenty `fin guide` skills; every one passes 8J's install-time
/// validation (which replaces "a bad bundled role fails the start"), as a bundled plugin.
#[test]
fn agents_manifest_validates_as_bundled() {
    let dir = resources().join("agents");
    let bytes = fs::read(dir.join("finisher-plugin.json")).expect("the agents pack ships");
    let manifest: Manifest = serde_json::from_slice(&bytes).unwrap();
    assert_eq!(manifest.id.to_string(), "@finisher/agents");
    assert!(manifest.executables().is_empty(), "a content pack");
    let ctx = ValidateCtx {
        host_api: host_api(),
        features: fin_plugin_api::host_features(),
        platform: None,
        source: SourceClass::Bundled,
        node: None,
        content_checks: &StructuralChecks,
    };
    validate(&bytes, &DirFiles(&dir), &ctx).unwrap_or_else(|e| panic!("agents: {e:?}"));
    let v: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
    let listed = |key: &str| -> Vec<String> {
        v["contributes"][key]
            .as_array()
            .unwrap()
            .iter()
            .map(|f| f.as_str().unwrap().to_owned())
            .collect()
    };
    let roles = listed("roles");
    assert_eq!(
        roles,
        [
            "caption-stylist",
            "clip-finder",
            "colourist",
            "critic",
            "editor",
            "fixer",
            "mixer"
        ]
        .map(|r| format!("roles/{r}.json"))
    );
    assert_eq!(listed("prompts"), ["prompts/make-shorts.json"]);
    assert_eq!(listed("skills").len(), 20);
    // Every file in the pack's folders is listed: nothing ships unvalidated.
    for key in ["roles", "prompts", "skills"] {
        let on_disk = fs::read_dir(dir.join(key)).unwrap().count();
        assert_eq!(on_disk, listed(key).len(), "{key}");
    }
    assert!(compiled().iter().any(|e| e.id == "@finisher/agents"));
}
