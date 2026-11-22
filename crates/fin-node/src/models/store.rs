//! The model store on disk (plan 8C Decision 10): `<server-data>/plugins/models/`.
//!
//! - A model downloads into `.tmp-<sha256>/` (each file as fin-fetch's `<file-sha256>.part`
//!   with its `part.json`, so a restart resumes every file of a set) and is placed by one
//!   rename as `<sha256>/`: every file at its `name` beside `model.json {id, sha256, bytes,
//!   files: [{name, sha256, bytes}], licence, attribution, provenance, source, plugin,
//!   fetchedAt}` (`source`: the manifest's source, `bundled`, `registry` or `dev`).
//! - Placed files are read-only (0444 in a 0555 directory; on Windows the read-only
//!   attribute, inside server data whose owner-only ACL grants write to nobody but
//!   `finisherd`'s user). Only this module opens them for writing, to remove them.
//! - **Identity** ([`FileIdentity`]: size, mtime and ctime in ns, device, inode; on Windows the
//!   volume serial, the 128-bit file id and the change time) is taken before a file is hashed
//!   and recorded only if it is the same after; before the hash, the check waits until the
//!   filesystem's change-time stamp has moved past the file's (`settle`, #338), so a recorded
//!   identity is not "racily clean" for a write completed before the check. A file whose
//!   identity matches the recorded one
//!   is not hashed again ([`Store::verify`]); after a job, any difference discards the job's
//!   artifact ([`Store::after_job`]). This guards against accidental change, not against a
//!   writer with `finisherd`'s rights (Decision 10's residual while plugins run unconfined).
//!
//! napi-free (the tests include it by path).

// The model store's own directories under server data, never a library path.
#![allow(clippy::disallowed_methods)]

use std::collections::HashSet;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use fin_core::CoreError;
use fin_jobhost::spawner::PathGrant;
use fin_jobs::FileMode;
use fin_plugin_api::manifest::{ModelFile, ModelRef};
use fin_plugin_api::protocol::ModelPath;
use fin_plugin_api::validate::models::{file_name_ok, set_digest};
use serde::{Deserialize, Serialize};
use serde_json::json;

/// The file beside a model's files.
pub const MODEL_JSON: &str = "model.json";
const TMP_PREFIX: &str = ".tmp-";

/// One file of a model, as the manifest names it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct SpecFile {
    pub name: String,
    pub url: String,
    pub sha256: String,
    pub bytes: u64,
}

/// A model to fetch: a manifest `ModelRef` with its files spelled out, its plugin and the
/// manifest's source.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ModelSpec {
    pub id: String,
    pub sha256: String,
    pub bytes: u64,
    pub files: Vec<SpecFile>,
    pub licence: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub attribution: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub provenance: Option<String>,
    /// `bundled`, `registry` or `dev`.
    pub source: String,
    pub plugin: String,
}

fn invalid(id: &str, why: impl Into<String>) -> CoreError {
    let why = why.into();
    CoreError::new("INVALID_REQUEST", format!("model {id}: {why}"))
        .with_details(json!({ "model": id, "reason": why }))
}

fn is_hex64(s: &str) -> bool {
    s.len() == 64
        && s.bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

impl ModelSpec {
    /// A manifest's model: the `url` form is one file named after the URL's last path segment,
    /// whose hash is the model's; the `files` form is checked against its set digest.
    pub fn from_ref(r: &ModelRef, plugin: &str, source: &str) -> Result<ModelSpec, CoreError> {
        let files = match (&r.url, &r.files) {
            (Some(url), None) => {
                let path = url.split(['?', '#']).next().unwrap_or("");
                let name = path.rsplit('/').next().unwrap_or("");
                if !file_name_ok(name) {
                    return Err(invalid(
                        &r.id,
                        format!("{url} does not end in a plain file name"),
                    ));
                }
                vec![SpecFile {
                    name: name.to_string(),
                    url: url.clone(),
                    sha256: r.sha256.clone(),
                    bytes: r.bytes,
                }]
            }
            (None, Some(files)) => {
                let (sha, bytes) = set_digest(files);
                if sha != r.sha256 || bytes != r.bytes {
                    return Err(invalid(
                        &r.id,
                        "its sha256 or bytes is not its files' set digest",
                    ));
                }
                files
                    .iter()
                    .map(|f| SpecFile {
                        name: f.name.clone(),
                        url: f.url.clone(),
                        sha256: f.sha256.clone(),
                        bytes: f.bytes,
                    })
                    .collect()
            }
            _ => return Err(invalid(&r.id, "name exactly one of url and files")),
        };
        let spec = ModelSpec {
            id: r.id.clone(),
            sha256: r.sha256.clone(),
            bytes: r.bytes,
            files,
            licence: r.license.clone(),
            attribution: r.attribution.clone(),
            provenance: r.provenance.clone(),
            source: source.to_string(),
            plugin: plugin.to_string(),
        };
        spec.check()?;
        Ok(spec)
    }

    /// A file set (its id is the set digest).
    #[allow(dead_code)] // tests/models.rs builds its sets with it
    pub fn from_files(
        id: &str,
        files: Vec<SpecFile>,
        licence: &str,
        attribution: Option<String>,
        provenance: Option<String>,
        source: &str,
        plugin: &str,
    ) -> Result<ModelSpec, CoreError> {
        let as_model: Vec<ModelFile> = files
            .iter()
            .map(|f| ModelFile {
                name: f.name.clone(),
                url: f.url.clone(),
                sha256: f.sha256.clone(),
                bytes: f.bytes,
            })
            .collect();
        let (sha256, bytes) = set_digest(&as_model);
        let spec = ModelSpec {
            id: id.to_string(),
            sha256,
            bytes,
            files,
            licence: licence.to_string(),
            attribution,
            provenance,
            source: source.to_string(),
            plugin: plugin.to_string(),
        };
        spec.check()?;
        Ok(spec)
    }

    /// Hashes are lowercase hex, names plain and unique, sizes add up, the source known.
    pub fn check(&self) -> Result<(), CoreError> {
        let mut names = HashSet::new();
        if !is_hex64(&self.sha256) || self.files.is_empty() {
            return Err(invalid(
                &self.id,
                "a model has a SHA-256 and at least one file",
            ));
        }
        for f in &self.files {
            if !file_name_ok(&f.name)
                || f.name == MODEL_JSON
                || !names.insert(f.name.as_str())
                || !is_hex64(&f.sha256)
            {
                return Err(invalid(&self.id, format!("bad file {:?}", f.name)));
            }
        }
        if !matches!(self.source.as_str(), "bundled" | "registry" | "dev") {
            return Err(invalid(
                &self.id,
                format!("unknown manifest source {:?}", self.source),
            ));
        }
        let total = self
            .files
            .iter()
            .fold(0u64, |t, f| t.saturating_add(f.bytes));
        if total != self.bytes {
            return Err(invalid(&self.id, "its bytes are not its files' total"));
        }
        Ok(())
    }
}

/// What `model.json` holds.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ModelJson {
    pub id: String,
    pub sha256: String,
    pub bytes: u64,
    pub files: Vec<ModelJsonFile>,
    pub licence: String,
    pub attribution: Option<String>,
    pub provenance: Option<String>,
    pub source: String,
    pub plugin: String,
    pub fetched_at: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ModelJsonFile {
    pub name: String,
    pub sha256: String,
    pub bytes: u64,
}

/// A file's identity (see the module documentation).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct FileIdentity {
    pub name: String,
    pub size: u64,
    pub mtime_ns: i64,
    pub ctime_ns: i64,
    pub dev: u64,
    pub ino: u128,
}

/// A verified model's identities, and the files that had to be hashed.
#[derive(Debug)]
pub struct Verified {
    pub identities: Vec<FileIdentity>,
    pub rehashed: Vec<String>,
}

#[cfg(unix)]
pub fn identity(name: &str, path: &Path) -> io::Result<FileIdentity> {
    use std::os::unix::fs::MetadataExt;
    let m = fs::symlink_metadata(path)?;
    if !m.is_file() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            format!("{} is not a regular file", path.display()),
        ));
    }
    Ok(FileIdentity {
        name: name.to_string(),
        size: m.len(),
        mtime_ns: m
            .mtime()
            .saturating_mul(1_000_000_000)
            .saturating_add(m.mtime_nsec()),
        ctime_ns: m
            .ctime()
            .saturating_mul(1_000_000_000)
            .saturating_add(m.ctime_nsec()),
        dev: m.dev(),
        ino: u128::from(m.ino()),
    })
}

#[cfg(windows)]
pub fn identity(name: &str, path: &Path) -> io::Result<FileIdentity> {
    super::win_identity::identity(name, path)
}

/// Makes `path` (a file or a directory) writable by its owner, or read-only.
pub fn set_writable(path: &Path, on: bool) -> io::Result<()> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let dir = fs::symlink_metadata(path)?.is_dir();
        let mode = match (dir, on) {
            (true, true) => 0o755,
            (true, false) => 0o555,
            (false, true) => 0o644,
            (false, false) => 0o444,
        };
        fs::set_permissions(path, fs::Permissions::from_mode(mode))
    }
    #[cfg(not(unix))]
    {
        let mut p = fs::symlink_metadata(path)?.permissions();
        #[allow(clippy::permissions_set_readonly_false)]
        p.set_readonly(!on);
        fs::set_permissions(path, p)
    }
}

fn io_error(what: &str, path: &Path, e: &io::Error) -> CoreError {
    CoreError::new("IO_ERROR", format!("cannot {what} {}: {e}", path.display()))
        .with_details(json!({ "path": path.display().to_string() }))
}

fn mismatch(spec: &ModelSpec, file: &str, reason: &str, message: String) -> CoreError {
    CoreError::new(
        "MODEL_HASH_MISMATCH",
        format!("model {}: {message}", spec.id),
    )
    .with_details(json!({ "model": spec.id, "file": file, "reason": reason }))
}

/// Removes `path` whatever its permissions (directories made writable first).
fn remove_tree(path: &Path) -> io::Result<()> {
    let Ok(m) = fs::symlink_metadata(path) else {
        return Ok(());
    };
    if m.is_dir() {
        let _ = set_writable(path, true);
        for e in fs::read_dir(path)? {
            remove_tree(&e?.path())?;
        }
        fs::remove_dir(path)
    } else {
        if !m.file_type().is_symlink() {
            let _ = set_writable(path, true);
        }
        fs::remove_file(path)
    }
}

pub struct Store {
    root: PathBuf,
    /// [`super::settle::settle`], or a test's stand-in ([`Store::with_settle`]).
    settle: fn(&Path, i64, i64, std::time::Duration) -> bool,
}

impl Store {
    /// Opens (creating) the store at `root`.
    pub fn open(root: &Path) -> Result<Store, CoreError> {
        fs::create_dir_all(root).map_err(|e| io_error("create", root, &e))?;
        Ok(Store {
            root: root.to_path_buf(),
            settle: super::settle::settle,
        })
    }

    /// This store with `settle` in place of [`super::settle::settle`] (tests, which include this
    /// module by path).
    #[allow(dead_code)]
    pub fn with_settle(self, settle: fn(&Path, i64, i64, std::time::Duration) -> bool) -> Store {
        Store { settle, ..self }
    }

    /// `<root>/<sha256>`.
    pub fn dir(&self, sha256: &str) -> PathBuf {
        self.root.join(sha256)
    }

    /// `<root>/.tmp-<sha256>`.
    pub fn tmp_dir(&self, sha256: &str) -> PathBuf {
        self.root.join(format!("{TMP_PREFIX}{sha256}"))
    }

    /// At start: removes every temp directory but those of `keep` (the models still being
    /// fetched), and in those everything but fin-fetch's `<sha256>.part` and `.part.json`
    /// pairs, so their downloads resume. Returns what it removed.
    pub fn sweep(&self, keep: &[String]) -> Vec<PathBuf> {
        let mut removed = Vec::new();
        let Ok(entries) = fs::read_dir(&self.root) else {
            return removed;
        };
        for e in entries.flatten() {
            let name = e.file_name().to_string_lossy().into_owned();
            let Some(sha) = name.strip_prefix(TMP_PREFIX) else {
                continue;
            };
            let path = e.path();
            if !(is_hex64(sha) && keep.iter().any(|k| k == sha) && path.is_dir()) {
                if remove_tree(&path).is_ok() {
                    removed.push(path);
                }
                continue;
            }
            for f in fs::read_dir(&path).into_iter().flatten().flatten() {
                let n = f.file_name().to_string_lossy().into_owned();
                let stem = n
                    .strip_suffix(".part")
                    .or_else(|| n.strip_suffix(".part.json"));
                let keep_it =
                    stem.is_some_and(is_hex64) && f.file_type().is_ok_and(|t| t.is_file());
                if !keep_it && remove_tree(&f.path()).is_ok() {
                    removed.push(f.path());
                }
            }
        }
        removed
    }

    /// `model.json` of a placed model.
    pub fn model_json(&self, sha256: &str) -> Option<ModelJson> {
        let bytes = fs::read(self.dir(sha256).join(MODEL_JSON)).ok()?;
        serde_json::from_slice(&bytes).ok()
    }

    /// Moves a completely downloaded model (every file's `.part` in its temp directory) into
    /// place: the files at their names and `model.json`, read-only, then one rename.
    pub fn place(&self, spec: &ModelSpec, fetched_at: i64) -> Result<(), CoreError> {
        let tmp = self.tmp_dir(&spec.sha256);
        let mut placed: Vec<&SpecFile> = Vec::new();
        for f in &spec.files {
            let to = tmp.join(&f.name);
            let part = fin_fetch::part_path(&tmp, &f.sha256);
            let moved = match placed.iter().find(|p| p.sha256 == f.sha256) {
                // Two files with one digest share one download.
                Some(p) => fs::copy(tmp.join(&p.name), &to).map(|_| ()),
                None => fs::rename(&part, &to),
            };
            moved.map_err(|e| io_error("place", &to, &e))?;
            let _ = fs::remove_file(fin_fetch::json_path(&tmp, &f.sha256));
            placed.push(f);
        }
        let json = ModelJson {
            id: spec.id.clone(),
            sha256: spec.sha256.clone(),
            bytes: spec.bytes,
            files: spec
                .files
                .iter()
                .map(|f| ModelJsonFile {
                    name: f.name.clone(),
                    sha256: f.sha256.clone(),
                    bytes: f.bytes,
                })
                .collect(),
            licence: spec.licence.clone(),
            attribution: spec.attribution.clone(),
            provenance: spec.provenance.clone(),
            source: spec.source.clone(),
            plugin: spec.plugin.clone(),
            fetched_at,
        };
        let mj = tmp.join(MODEL_JSON);
        let text = serde_json::to_vec_pretty(&json)
            .map_err(|e| CoreError::new("INTERNAL", e.to_string()))?;
        fs::write(&mj, text).map_err(|e| io_error("write", &mj, &e))?;
        for n in spec
            .files
            .iter()
            .map(|f| f.name.as_str())
            .chain([MODEL_JSON])
        {
            let p = tmp.join(n);
            set_writable(&p, false).map_err(|e| io_error("protect", &p, &e))?;
        }
        let dir = self.dir(&spec.sha256);
        if dir.exists() {
            let _ = remove_tree(&dir);
        }
        fs::rename(&tmp, &dir).map_err(|e| io_error("place", &dir, &e))?;
        set_writable(&dir, false).map_err(|e| io_error("protect", &dir, &e))
    }

    /// Checks a placed model: each file whose identity is not the recorded one is hashed,
    /// its identity taken before and after; a wrong digest, a missing (or not regular) file or
    /// a file that changed while it was hashed is `MODEL_HASH_MISMATCH`; a file that cannot be
    /// read is `IO_ERROR`.
    pub fn verify(
        &self,
        spec: &ModelSpec,
        recorded: Option<&[FileIdentity]>,
    ) -> Result<Verified, CoreError> {
        self.verify_with(spec, recorded, &mut |_| {})
    }

    /// [`Store::verify`] with `between(path)` called after a file's first identity and
    /// before its hash (tests).
    pub fn verify_with(
        &self,
        spec: &ModelSpec,
        recorded: Option<&[FileIdentity]>,
        between: &mut dyn FnMut(&Path),
    ) -> Result<Verified, CoreError> {
        let dir = self.dir(&spec.sha256);
        if !dir.is_dir() {
            return Err(CoreError::new(
                "MODEL_MISSING",
                format!("model {} is not on this server", spec.id),
            )
            .with_details(json!({ "models": [spec.id] })));
        }
        let mut out = Verified {
            identities: Vec::new(),
            rehashed: Vec::new(),
        };
        use super::settle::Clock as _;
        let settle_by = super::settle::RealClock.mono() + super::settle::SETTLE_CAP;
        for f in &spec.files {
            let path = dir.join(&f.name);
            let before = identity(&f.name, &path).map_err(|e| match e.kind() {
                io::ErrorKind::NotFound | io::ErrorKind::InvalidData => {
                    mismatch(spec, &f.name, "missing", format!("{}: {e}", f.name))
                }
                _ => io_error("read", &path, &e),
            })?;
            if recorded.is_some_and(|r| r.contains(&before)) {
                out.identities.push(before);
                continue;
            }
            // A write completed in the tick of `before` is read by the hash; one after it moves the
            // ctime. The result only says which clock ended the wait; once the deadline has
            // passed, the identity is recorded unsettled (settle.rs).
            (self.settle)(&self.root, before.ctime_ns, before.mtime_ns, settle_by);
            between(&path);
            let digest = fin_fetch::hash_file(&path).map_err(|e| io_error("hash", &path, &e))?;
            if digest != f.sha256 {
                return Err(mismatch(
                    spec,
                    &f.name,
                    "digest",
                    format!("{} has SHA-256 {digest}, not {}", f.name, f.sha256),
                ));
            }
            let after = identity(&f.name, &path).map_err(|e| io_error("read", &path, &e))?;
            if after != before {
                return Err(mismatch(
                    spec,
                    &f.name,
                    "changedWhileHashing",
                    format!("{} changed while it was hashed", f.name),
                ));
            }
            out.identities.push(after);
            out.rehashed.push(f.name.clone());
        }
        Ok(out)
    }

    /// After a job that used the model, before its artifact is committed: any file whose
    /// identity is not the recorded one discards the artifact (`ANALYSIS_FAILED {stage:
    /// model}`); the caller then verifies the model again.
    pub fn after_job(&self, spec: &ModelSpec, recorded: &[FileIdentity]) -> Result<(), CoreError> {
        let dir = self.dir(&spec.sha256);
        for f in &spec.files {
            let now = identity(&f.name, &dir.join(&f.name)).ok();
            if now.as_ref().is_none_or(|n| !recorded.contains(n)) {
                return Err(CoreError::new(
                    "ANALYSIS_FAILED",
                    format!(
                        "model {}'s file {} changed while a job used it",
                        spec.id, f.name
                    ),
                )
                .with_details(json!({ "stage": "model", "model": spec.id, "file": f.name })));
            }
        }
        Ok(())
    }

    /// Deletes a placed model and its temp directory (missing ones are fine).
    pub fn remove(&self, sha256: &str) -> Result<(), CoreError> {
        for p in [self.dir(sha256), self.tmp_dir(sha256)] {
            remove_tree(&p).map_err(|e| io_error("remove", &p, &e))?;
        }
        Ok(())
    }

    /// A job's grants on the models it uses: each model's directory, read-only. Nothing
    /// under the store is ever granted for writing.
    pub fn grants(&self, shas: &[String]) -> Vec<PathGrant> {
        shas.iter()
            .map(|s| PathGrant {
                path: self.dir(s),
                mode: FileMode::Read,
            })
            .collect()
    }

    /// What a job is told of a model (the generated `ModelPath`): no directory, its root is the
    /// handle `model:<id>` (arch D46); [`Store::grants`] names the directory.
    pub fn paths(&self, spec: &ModelSpec) -> ModelPath {
        ModelPath {
            id: spec.id.clone(),
            sha256: spec.sha256.clone(),
            files: spec.files.iter().map(|f| f.name.clone()).collect(),
        }
    }
}
