//! The bundled plugins this binary was built with (8A plan Task 10, Decision 24): the
//! compiled-in `BUNDLED_PLUGINS` list `build.rs` generated from `resources/plugins/bundled/`
//! (`bundled_gen.rs`), and the check of a resources folder against it.
//!
//! The list detects corruption and partial updates of the resources. Before sub-project 11's
//! code signing nothing else protects them: a user (or malware with the user's rights) who
//! rewrites both the resources and this binary is not detected (Decision 25), which is why
//! `finisherd` reports `bundledIntegrity: hashesOnly`.
//!
//! **Native packages** (8C Decision 18): an entry with a whole `tree_hash` is checked whole; when
//! that fails but its platform-free `rest_hash` matches, the difference is the platform part
//! (`bin/`, or the manifest's `platforms` and `runtime`) and the reason is `executable`. A build
//! made without the assembled folder (`executables() == "unverified"`) has only the
//! platform-free hash of a native package: a folder that matches it is accepted with whatever
//! executables it holds (its whole hash taken now is what the plan must stage), and a folder
//! with no executable for this platform (the repository's own tree) is **omitted**: not listed,
//! not installed, nothing revoked.

// It stats and reads the app's own resources/plugins/bundled folder, never a library path.
#![allow(clippy::disallowed_methods)]

use std::path::Path;

use fin_registry::package::{rest_hash, tree_hash};
use serde::Serialize;

include!(concat!(env!("OUT_DIR"), "/bundled_plugins.rs"));

const MARKER_PREFIX: &str = "finisher-bundled-executables=";

/// `verified` when this binary's list was made from an assembled folder (its hashes cover the
/// bundled executables), else `unverified`.
pub(crate) fn executables() -> &'static str {
    // `black_box` keeps the whole marker in the binary for `scripts/check-bundled-native.mjs`:
    // without it a release build folds the prefix away and stores only the suffix (#228).
    std::hint::black_box(BUNDLED_EXECUTABLES_MARKER)
        .strip_prefix(MARKER_PREFIX)
        .unwrap_or("unverified")
}

/// One bundled plugin as compiled in.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Entry {
    pub(crate) id: String,
    pub(crate) version: String,
    /// The whole tree's hash; `None` for a native package of an unverified build.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) tree_hash: Option<String>,
    /// A native package's platform-free hash.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) rest_hash: Option<String>,
}

/// The compiled-in list, in id order.
pub(crate) fn compiled() -> Vec<Entry> {
    BUNDLED_PLUGINS
        .iter()
        .map(|(id, version, tree, rest)| Entry {
            id: (*id).into(),
            version: (*version).into(),
            tree_hash: tree.map(Into::into),
            rest_hash: rest.map(Into::into),
        })
        .collect()
}

impl Entry {
    /// The folder under the resources root: the id without its `@finisher/`.
    pub(crate) fn folder(&self) -> &str {
        self.id.rsplit('/').next().unwrap_or(&self.id)
    }
}

/// This host's platform as manifests name it.
pub(crate) fn this_platform() -> &'static str {
    match (std::env::consts::OS, std::env::consts::ARCH) {
        ("macos", "aarch64") => "darwin-arm64",
        ("macos", _) => "darwin-x64",
        ("windows", "aarch64") => "win32-arm64",
        ("windows", _) => "win32-x64",
        (_, "aarch64") => "linux-arm64",
        _ => "linux-x64",
    }
}

/// How one bundled tree compared with the compiled-in hashes.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Verified {
    pub(crate) id: String,
    pub(crate) version: String,
    /// The compiled-in whole hash, or for an unverified native package the folder's own whole
    /// hash taken now (empty when it could not be taken).
    pub(crate) tree_hash: String,
    pub(crate) ok: bool,
    /// `PLUGIN_BUNDLED_MISMATCH` when `ok` is false.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) code: Option<&'static str>,
    /// `missing` (no such folder), `unreadable` (a symlink, a special file, an I/O error),
    /// `treeHash` (readable, different) or `executable` (only the platform part differs).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) reason: Option<&'static str>,
    /// An unverified build's native package with no executable for this platform: left out.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub(crate) omitted: bool,
}

/// Whether `dir`'s manifest names an executable for this platform that is in the folder.
fn has_executable(dir: &Path) -> bool {
    std::fs::read(dir.join("finisher-plugin.json"))
        .ok()
        .and_then(|b| serde_json::from_slice::<serde_json::Value>(&b).ok())
        .and_then(|m| {
            m["runtime"]["exec"][this_platform()]
                .as_str()
                .map(|rel| dir.join(rel).is_file())
        })
        .unwrap_or(false)
}

/// `(reason, whole hash, omitted)` for `dir` against `e`.
fn check(dir: &Path, e: &Entry) -> (Option<&'static str>, String, bool) {
    let whole = || tree_hash(dir).map_err(|_| "unreadable");
    let rest = || match (&e.rest_hash, rest_hash(dir)) {
        (_, Err(_)) => Err("unreadable"),
        (Some(want), Ok(got)) if *want == got => Ok(true),
        _ => Ok(false),
    };
    match &e.tree_hash {
        Some(want) => match whole() {
            Err(r) => (Some(r), want.clone(), false),
            Ok(got) if got == *want => (None, want.clone(), false),
            Ok(_) if e.rest_hash.is_some() && rest() == Ok(true) => {
                (Some("executable"), want.clone(), false)
            }
            Ok(_) => (Some("treeHash"), want.clone(), false),
        },
        None => match rest() {
            Err(r) => (Some(r), String::new(), false),
            Ok(false) => (Some("treeHash"), String::new(), false),
            Ok(true) if !has_executable(dir) => (None, String::new(), true),
            Ok(true) => match whole() {
                Ok(h) => (None, h, false),
                Err(r) => (Some(r), String::new(), false),
            },
        },
    }
}

/// Re-hashes every entry's tree under `root` (`root/<folder>`).
pub(crate) fn verify(root: &Path, entries: &[Entry]) -> Vec<Verified> {
    entries
        .iter()
        .map(|e| {
            let dir = root.join(e.folder());
            let (reason, tree_hash, omitted) = if dir.is_dir() {
                check(&dir, e)
            } else {
                (
                    Some("missing"),
                    e.tree_hash.clone().unwrap_or_default(),
                    false,
                )
            };
            Verified {
                id: e.id.clone(),
                version: e.version.clone(),
                tree_hash,
                ok: reason.is_none() && !omitted,
                code: reason.map(|_| "PLUGIN_BUNDLED_MISMATCH"),
                reason,
                omitted,
            }
        })
        .collect()
}

/// The whole hash a plan of `e` from `dir` must stage: the compiled-in one, or for an
/// unverified native package the folder's own, taken once its platform-free hash matched.
/// `Err` is the mismatch's reason.
pub(crate) fn expected_tree_hash(dir: &Path, e: &Entry) -> Result<String, &'static str> {
    if let Some(h) = &e.tree_hash {
        return Ok(h.clone());
    }
    match check(dir, e) {
        (None, h, false) => Ok(h),
        (Some(r), _, _) => Err(r),
        (None, _, true) => Err("executable"),
    }
}
