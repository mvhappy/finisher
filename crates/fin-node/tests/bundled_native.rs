//! The bundled native package (8C Task 21, Decision 18): `@finisher/speech`'s executable joins
//! the hashed tree at build. The generator (`src/bundled_gen.rs`, which `build.rs` runs) and the
//! check (`src/bundled.rs`) are included by path and driven over a folder assembled here as
//! `scripts/bundle-native-plugins.mjs` assembles it: the repository's tree, the manifest
//! narrowed to this platform and a stand-in executable at `bin/<platform>/fin-analyze`.

#![allow(dead_code)]
// Reads the app's own resources/plugins/bundled folder and temporary trees by path.
#![allow(clippy::disallowed_methods)]

#[path = "../src/bundled.rs"]
mod bundled;
#[path = "../src/bundled_gen.rs"]
mod bundled_gen;

use std::fs;
use std::path::{Path, PathBuf};

use bundled::{Entry, executables, expected_tree_hash, this_platform, verify};
use bundled_gen::{GenEntry, generate, refuse_release, source};
use fin_plugin_api::{Platform, SourceClass, StructuralChecks, ValidateCtx, host_api, validate};
use fin_registry::package::{rest_hash, tree_hash};
use fin_registry::plan::DirFiles;
use serde_json::{Value, json};

const SPEECH: &str = "@finisher/speech";

fn repo() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../resources/plugins/bundled")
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

fn exec_rel() -> String {
    let p = this_platform();
    format!(
        "bin/{p}/fin-analyze{}",
        if p.starts_with("win32") { ".exe" } else { "" }
    )
}

/// The bundled root assembled for this platform under `out` (as the bundle script does).
fn assemble(out: &Path) -> PathBuf {
    let root = out.join("assembled");
    copy_tree(&repo(), &root);
    let dir = root.join("speech");
    let file = dir.join("finisher-plugin.json");
    let mut m: Value = serde_json::from_slice(&fs::read(&file).unwrap()).unwrap();
    let rel = m["runtime"]["exec"][this_platform()]
        .as_str()
        .unwrap()
        .to_string();
    assert_eq!(rel, exec_rel());
    m["platforms"] = json!([this_platform()]);
    m["runtime"] = json!({ "type": "native", "exec": { this_platform(): rel } });
    fs::write(
        &file,
        format!("{}\n", serde_json::to_string_pretty(&m).unwrap()),
    )
    .unwrap();
    let exec = dir.join(&rel);
    fs::create_dir_all(exec.parent().unwrap()).unwrap();
    fs::write(&exec, b"#!/bin/sh\nexit 0\n").unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(&exec, fs::Permissions::from_mode(0o755)).unwrap();
    }
    root
}

fn entries(g: &[GenEntry]) -> Vec<Entry> {
    g.iter()
        .map(|e| Entry {
            id: e.id.clone(),
            version: e.version.clone(),
            tree_hash: e.tree_hash.clone(),
            rest_hash: e.rest_hash.clone(),
        })
        .collect()
}

fn speech(g: &[GenEntry]) -> &GenEntry {
    g.iter()
        .find(|e| e.id == SPEECH)
        .expect("speech is bundled")
}

fn speech_of(v: &[bundled::Verified]) -> &bundled::Verified {
    v.iter()
        .find(|e| e.id == SPEECH)
        .expect("speech is checked")
}

fn bundled_ctx() -> ValidateCtx<'static> {
    let platform = Platform::ALL
        .into_iter()
        .find(|p| p.as_str() == this_platform());
    ValidateCtx {
        host_api: host_api(),
        features: fin_plugin_api::host_features(),
        platform,
        source: SourceClass::Bundled,
        node: None,
        content_checks: &StructuralChecks,
    }
}

#[test]
fn speech_manifest_validates_as_bundled() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = assemble(tmp.path()).join("speech");
    let bytes = fs::read(dir.join("finisher-plugin.json")).unwrap();
    let m = validate(&bytes, &DirFiles(&dir), &bundled_ctx())
        .unwrap_or_else(|e| panic!("the assembled speech package does not validate: {e:?}"));
    // The model gate passes: every model's licence is on pl §18.2's list (Decision 9).
    assert_eq!(m.models.len(), 4);
    for model in &m.models {
        assert!(
            fin_plugin_api::validate::models::licence_ok(&model.license),
            "{}",
            model.id
        );
    }
    // Decision 24: no language is offered until it passes the gate.
    let a = &m.contributes.analyzers[0];
    assert_eq!(
        (a.id.as_str(), a.applies_to.languages.as_deref()),
        ("speech", Some(&[][..]))
    );
    // The repository's tree names the four platforms and holds no executable.
    let raw: Value =
        serde_json::from_slice(&fs::read(repo().join("speech/finisher-plugin.json")).unwrap())
            .unwrap();
    assert_eq!(raw["platforms"].as_array().unwrap().len(), 4);
    assert!(!repo().join("speech/bin").exists());
}

#[test]
fn bundled_hash_covers_executable_when_assembled() {
    let tmp = tempfile::tempdir().unwrap();
    let root = assemble(tmp.path());
    let g = generate(&repo(), Some(&root)).unwrap();
    assert_eq!(g.executables, "verified");
    let s = speech(&g.entries);
    assert_eq!(
        s.tree_hash.as_deref(),
        Some(tree_hash(&root.join("speech")).unwrap().as_str())
    );
    // The platform-free hash is the repository tree's: only bin/ and the platform keys differ.
    assert_eq!(
        s.rest_hash.as_deref(),
        Some(rest_hash(&repo().join("speech")).unwrap().as_str())
    );
    // Another executable is another whole hash, the same platform-free one.
    fs::write(root.join("speech").join(exec_rel()), b"#!/bin/sh\nexit 1\n").unwrap();
    assert_ne!(Some(tree_hash(&root.join("speech")).unwrap()), s.tree_hash);
    assert_eq!(Some(rest_hash(&root.join("speech")).unwrap()), s.rest_hash);
    // A content pack keeps its single hash.
    let c = g
        .entries
        .iter()
        .find(|e| e.id == "@finisher/captions-basic")
        .unwrap();
    assert_eq!((c.tree_hash.is_some(), c.rest_hash.is_none()), (true, true));
    assert!(source(&g).contains("\"finisher-bundled-executables=verified\""));
    // A stale assembly (a card or a content pack edited since) is refused at build.
    fs::write(root.join("speech/cards/silero-vad.md"), b"stale").unwrap();
    assert!(
        generate(&repo(), Some(&root))
            .unwrap_err()
            .contains("not the repository's speech")
    );
    fs::copy(
        repo().join("speech/cards/silero-vad.md"),
        root.join("speech/cards/silero-vad.md"),
    )
    .unwrap();
    fs::write(root.join("captions-basic/styles/extra.json"), b"{}").unwrap();
    assert!(
        generate(&repo(), Some(&root))
            .unwrap_err()
            .contains("not the repository's captions-basic")
    );
    fs::remove_file(root.join("captions-basic/styles/extra.json")).unwrap();
    // An assembled folder that lacks the executable is refused at build.
    fs::remove_file(root.join("speech").join(exec_rel())).unwrap();
    assert!(
        generate(&repo(), Some(&root))
            .unwrap_err()
            .contains("lacks its executable")
    );
}

#[test]
fn release_build_refuses_without_native_dir() {
    let e = refuse_release(true, None).unwrap_err();
    assert!(e.contains("FIN_BUNDLED_NATIVE_DIR"), "{e}");
    assert!(refuse_release(true, Some(Path::new("/x"))).is_ok());
    assert!(refuse_release(false, None).is_ok());
}

#[test]
fn dev_build_reports_executables_unverified() {
    let g = generate(&repo(), None).unwrap();
    assert_eq!(g.executables, "unverified");
    let s = speech(&g.entries);
    assert_eq!((s.tree_hash.is_none(), s.rest_hash.is_some()), (true, true));
    assert!(source(&g).contains("\"finisher-bundled-executables=unverified\""));
    // This test binary was built without the assembled folder (unless the run set it).
    if std::env::var_os("FIN_BUNDLED_NATIVE_DIR").is_none() {
        assert_eq!(executables(), "unverified");
    }
    // The repository's own tree has no executable here: left out, not a mismatch.
    let list = entries(&g.entries);
    let v = verify(&repo(), &list);
    let sv = speech_of(&v);
    assert_eq!((sv.ok, sv.omitted, sv.code), (false, true, None));
    assert!(v.iter().filter(|e| e.id != SPEECH).all(|e| e.ok));
    // An assembled folder is accepted with its executables, its whole hash taken now, and the
    // plan stages that hash.
    let tmp = tempfile::tempdir().unwrap();
    let root = assemble(tmp.path());
    let v = verify(&root, &list);
    let sv = speech_of(&v);
    let whole = tree_hash(&root.join("speech")).unwrap();
    assert_eq!(
        (sv.ok, sv.omitted, sv.tree_hash.as_str()),
        (true, false, whole.as_str())
    );
    let entry = list.iter().find(|e| e.id == SPEECH).unwrap();
    assert_eq!(expected_tree_hash(&root.join("speech"), entry), Ok(whole));
    // A card changed is still a tree mismatch.
    fs::write(root.join("speech/cards/silero-vad.md"), b"changed").unwrap();
    assert_eq!(speech_of(&verify(&root, &list)).reason, Some("treeHash"));
    assert_eq!(
        expected_tree_hash(&root.join("speech"), entry),
        Err("treeHash")
    );
}

#[test]
fn tampered_executable_refused() {
    let tmp = tempfile::tempdir().unwrap();
    let root = assemble(tmp.path());
    let list = entries(&generate(&repo(), Some(&root)).unwrap().entries);
    assert!(
        verify(&root, &list).iter().all(|v| v.ok),
        "{:?}",
        verify(&root, &list)
    );
    let exec = root.join("speech").join(exec_rel());
    let mut bytes = fs::read(&exec).unwrap();
    bytes.push(b'\n');
    fs::write(&exec, bytes).unwrap();
    let sv = verify(&root, &list)
        .into_iter()
        .find(|v| v.id == SPEECH)
        .unwrap();
    assert_eq!(
        (sv.ok, sv.code, sv.reason),
        (false, Some("PLUGIN_BUNDLED_MISMATCH"), Some("executable"))
    );
    // A missing executable is `executable` too, never left out in a verified build.
    fs::remove_file(&exec).unwrap();
    let sv = verify(&root, &list)
        .into_iter()
        .find(|v| v.id == SPEECH)
        .unwrap();
    assert_eq!((sv.reason, sv.omitted), (Some("executable"), false));
    // A change outside the platform part is `treeHash`.
    let tmp = tempfile::tempdir().unwrap();
    let root = assemble(tmp.path());
    let list = entries(&generate(&repo(), Some(&root)).unwrap().entries);
    fs::write(root.join("speech/i18n/en.json"), b"{}").unwrap();
    assert_eq!(speech_of(&verify(&root, &list)).reason, Some("treeHash"));
}
