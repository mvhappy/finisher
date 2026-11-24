//! The analysis cache (plan 8C Task 14; pl §8.1): `<server-data>/cache/analysis/`, napi-free.
//! `fin-node`'s cache thread owns one [`Cache`] and runs every call on it in order (`mod.rs`);
//! the tests drive it directly. Nothing else writes here: plugins never see a cache path.
//!
//! Layout: `<kind>/<hex16>.json` (the artifact's bytes exactly as the analyzer wrote them, so its
//! BLAKE3 is the entry's `contentBlake3`), `<kind>/<hex16>.meta.json` ([`Meta`], the host's own
//! record of the recipe), `index.db` ([`super::index`]) and `.tmp-*` staging files. `<kind>/` is
//! a built-in's name or a pack kind's `@<publisher>/<name>/<kind>/` ([`kind_dir`], #313), each
//! uppercase `X` of a pack's `<kind>` written `_x` (`@acme/vision:fAces` is
//! `@acme/vision/f_aces/`, #460: two spellings of a kind are two directories on a
//! case-insensitive file system too); a pack's kind is an opaque entry whether or not its pack
//! is installed (listed, counted, served by ref, evicted).
//!
//! - **Commits** ([`Cache::commit`]) run the checks of `commit.rs` on the plugin's file, then
//!   sync the index (#509: no deleted row comes back over the files), write the copy and its
//!   meta to staging, rename the meta and then the artifact into place,
//!   insert the row, and evict down to the cap (never the entry just made). The same ref again
//!   is checked the same way and then answers the existing entry (first wins), adding the
//!   projects it names.
//! - **Reach:** an artifact serves a project only once a commit or [`Cache::serve`] names it
//!   (`entry_projects`); [`Cache::get`] and [`Cache::find`] with a project answer nothing else.
//!   Without a project they are the host's own reads.
//! - **Pins:** `job:<id>` (a running job's input) and `project:<id>` (an artifact an open
//!   project's captions cite) hold an entry against eviction; none outlives a server run.
//! - **Eviction:** least recently used first, unpinned only, down to the cap
//!   (`analysis.cacheMaxGiB`, default 2 GiB). Artifacts are regenerable.
//! - **Adoption at open:** staging files go; a row whose files are gone is dropped; a pair of
//!   files without a row is adopted when its meta parses, its recipe recomputes its name and the
//!   artifact's size and BLAKE3 match (serving no project until a commit or `serve` names one),
//!   kept with a warning when unreadable (#538); anything else under a kind's directory, a kind
//!   folder that is a link among them (#538: never followed), is deleted. A name at the root or
//!   the `@` levels that is no kind's directory (a `<kind>` name that does not decode among
//!   them) is left alone (`adopt.rs`).

// The cache's own files and the jobs' outputs under server data, never a library path.
#![allow(clippy::disallowed_methods)]

use std::collections::BTreeMap;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use fin_core::CoreError;
use fin_core::analysis::{ArtifactKind, ArtifactRef, RuntimeClass};
use fin_plugin_api::schema_subset::CompiledArgs;
use serde_json::json;

use super::adopt::Adopted;
use super::commit::{CommitArgs, Committed, MAX_ARTIFACT_BYTES, Meta, check_args, parse_content};
use super::index::{Entry, Index, cache_io};

/// The clock (unix ms); tests pass their own.
pub type Clock = Arc<dyn Fn() -> i64 + Send + Sync>;

pub const GIB: u64 = 1 << 30;

/// The cap without `analysis.cacheMaxGiB`.
pub const DEFAULT_CAP: u64 = 2 * GIB;

/// Test faults (the tests or fin-node's `test-hooks` feature only).
#[cfg(any(test, feature = "test-hooks"))]
#[derive(Default)]
pub struct Faults {
    /// Runs once, in the next commit, between the checks of the plugin's file and its copy.
    pub after_open: Option<Box<dyn FnMut() + Send>>,
    /// Runs once, in the next commit that places files, just before the first rename (#509).
    pub before_place: Option<Box<dyn FnMut() + Send>>,
}

pub use fin_core::analysis::{AnalysisCacheStatus as Status, AnalysisGcResult as GcResult};

pub struct Cache {
    pub(super) root: PathBuf,
    pub(super) index: Index,
    cap: u64,
    clock: Clock,
    seq: u64,
    #[cfg(any(test, feature = "test-hooks"))]
    pub faults: Faults,
}

fn system_now() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| i64::try_from(d.as_millis()).unwrap_or(i64::MAX))
}

fn valid_id(id: &str) -> bool {
    (1..=64).contains(&id.len())
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
}

fn bad(field: &str, message: &str) -> CoreError {
    CoreError::new("INVALID_REQUEST", message.to_string())
        .with_details(json!({ "field": field, "reason": "analysisCache" }))
}

/// Project ids as given, each `[A-Za-z0-9_-]{1,64}`, deduplicated.
pub fn check_projects(projects: &[String]) -> Result<Vec<String>, CoreError> {
    let mut out: Vec<String> = Vec::with_capacity(projects.len());
    for p in projects {
        if !valid_id(p) {
            return Err(bad("projects", "a project id is [A-Za-z0-9_-]{1,64}"));
        }
        if !out.contains(p) {
            out.push(p.clone());
        }
    }
    Ok(out)
}

/// A pin holder: `job:<id>` or `project:<id>`.
pub fn check_holder(holder: &str) -> Result<(), CoreError> {
    let ok = ["job:", "project:"]
        .iter()
        .find_map(|p| holder.strip_prefix(p))
        .is_some_and(valid_id);
    if ok {
        Ok(())
    } else {
        Err(bad("holder", "a pin holder is job:<id> or project:<id>"))
    }
}

/// Whether `path` is a regular file: absent when it is `NotFound` or a name on its path is no
/// folder (`ENOTDIR`, `ELOOP`: the adoption deletes such a name); any other failure (a folder
/// that lost its search permission) is the error, so nothing is taken for gone (#510).
pub(super) fn file_present(path: &Path) -> std::io::Result<bool> {
    match std::fs::symlink_metadata(path) {
        Ok(m) => Ok(m.is_file()),
        Err(e) if gone(&e) => Ok(false),
        Err(e) => Err(e),
    }
}

/// Whether each segment of `kind`'s directory under `root` (`<kind>`, or `@<publisher>`,
/// `<name>` and `<kind>`) is a real directory, none followed: a link or a file there (even a
/// link to a folder this user cannot search) means the kind's files are gone (#538).
fn kind_dir_present(root: &Path, kind: &ArtifactKind) -> std::io::Result<bool> {
    let mut dir = root.to_path_buf();
    for segment in kind.dir_segments() {
        dir.push(&*segment);
        match std::fs::symlink_metadata(&dir) {
            Ok(m) if m.is_dir() => {}
            Ok(_) => return Ok(false),
            Err(e) if gone(&e) => return Ok(false),
            Err(e) => return Err(e),
        }
    }
    Ok(true)
}

pub(super) fn gone(e: &std::io::Error) -> bool {
    use std::io::ErrorKind;
    #[cfg(unix)]
    let looped = e.raw_os_error() == Some(libc::ELOOP);
    #[cfg(not(unix))]
    let looped = false;
    matches!(e.kind(), ErrorKind::NotFound | ErrorKind::NotADirectory) || looped
}

/// Removes a file, a link or a directory without following a link.
pub(super) fn remove_any(path: &Path) -> std::io::Result<()> {
    match std::fs::symlink_metadata(path) {
        Ok(m) if m.is_dir() => std::fs::remove_dir_all(path),
        Ok(_) => std::fs::remove_file(path),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(e) => Err(e),
    }
}

pub(super) fn hex16(s: &str) -> bool {
    s.len() == 16 && s.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

/// The directory of `kind`'s entries under the cache `root`: `<kind>/` for a built-in,
/// `@<publisher>/<name>/<kind>/` for a pack's, `<kind>`'s uppercase `X` written `_x`
/// (`ArtifactKind::dir_segments`: no `:` in any segment, no uppercase in a pack's `<kind>`,
/// #460). The one place a kind becomes a path.
pub fn kind_dir(root: &Path, kind: &ArtifactKind) -> PathBuf {
    let mut dir = root.to_path_buf();
    for segment in kind.dir_segments() {
        dir.push(&*segment);
    }
    dir
}

/// The artifact file of `artifact` under the cache `root` (whether or not it exists); the
/// napi `fileOf` answers it.
pub fn artifact_file(root: &Path, artifact: &ArtifactRef) -> PathBuf {
    kind_dir(root, &artifact.kind).join(format!("{}.json", artifact.hex16))
}

/// A napi `kind` argument (`analysisArtifactRef`, `find`): any kind name, a built-in's or a
/// pack's (`INVALID_REQUEST {field: kind}` otherwise).
pub fn kind_arg(kind: &str) -> Result<ArtifactKind, CoreError> {
    ArtifactKind::parse(kind).map_err(|why| bad("kind", &why))
}

fn io(message: String) -> CoreError {
    cache_io("io", message)
}

impl Cache {
    /// The cache root of `server_data`.
    pub fn root_of(server_data: &Path) -> PathBuf {
        server_data.join("cache").join("analysis")
    }

    /// Opens (creating) the cache of `server_data` with `cap` bytes (`None`: 2 GiB) and adopts
    /// what a crash left (module docs).
    pub fn open(
        server_data: &Path,
        cap: Option<u64>,
        clock: Option<Clock>,
    ) -> Result<(Cache, Adopted), CoreError> {
        let root = Self::root_of(server_data);
        std::fs::create_dir_all(&root)
            .map_err(|e| io(format!("cannot make {}: {e}", root.display())))?;
        // Resolved once: every open below it refuses a link.
        let root = std::fs::canonicalize(&root)
            .map_err(|e| io(format!("cannot resolve {}: {e}", root.display())))?;
        let (index, replaced) = Index::open(&root.join("index.db"))?;
        index.clear_pins()?;
        let mut cache = Cache {
            root,
            index,
            cap: cap.unwrap_or(DEFAULT_CAP),
            clock: clock.unwrap_or_else(|| Arc::new(system_now)),
            seq: 0,
            #[cfg(any(test, feature = "test-hooks"))]
            faults: Faults::default(),
        };
        let mut adopted = cache.adopt()?;
        adopted.index_replaced = replaced;
        Ok((cache, adopted))
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    pub(super) fn now(&self) -> i64 {
        (self.clock)()
    }

    /// The artifact file of `artifact` (whether or not it exists).
    pub fn file_of(&self, artifact: &ArtifactRef) -> PathBuf {
        artifact_file(&self.root, artifact)
    }

    pub(super) fn meta_of(&self, artifact: &ArtifactRef) -> PathBuf {
        kind_dir(&self.root, &artifact.kind).join(format!("{}.meta.json", artifact.hex16))
    }

    /// Whether both files of `artifact` are there, under real kind folders (`kind_dir_present`);
    /// an error that is not gone (`file_present`) is `CACHE_IO`, and the caller changes nothing
    /// (#510: a row is deleted only for files gone).
    pub(super) fn present(&self, artifact: &ArtifactRef) -> Result<bool, CoreError> {
        let fail = |e: std::io::Error| {
            io(format!(
                "cannot read a cached artifact's metadata ({artifact}): {e}"
            ))
        };
        Ok(kind_dir_present(&self.root, &artifact.kind).map_err(fail)?
            && file_present(&self.file_of(artifact)).map_err(fail)?
            && file_present(&self.meta_of(artifact)).map_err(fail)?)
    }

    /// Commits one artifact of a job that has exited (`commit.rs`; module docs). An existing
    /// entry is answered (`existed: true`) unless, for a pack kind, its cached copy fails the
    /// schema passed (`cached_refusal`): the commit is then refused and nothing changes (#451).
    pub fn commit(&mut self, a: &CommitArgs) -> Result<Committed, CoreError> {
        let schema = check_args(a)?;
        let projects = check_projects(&a.projects)?;
        #[cfg(any(test, feature = "test-hooks"))]
        let hook = self.faults.after_open.take();
        #[cfg(not(any(test, feature = "test-hooks")))]
        let hook = None;
        let bytes = super::commit::checked_copy(a, schema.as_ref(), hook)?;
        let id = a.artifact.to_string();
        if self.index.contains(&id)? {
            if self.present(&a.artifact)? {
                if let Some(refused) = self.cached_refusal(a, &id, schema.as_ref())? {
                    return Err(refused);
                }
                self.index.add_projects(&id, &projects)?;
                self.index.touch(&id, self.now())?;
                let entry = self.index.get(&id)?.ok_or_else(|| {
                    cache_io("index", "an entry went while it was committed again")
                })?;
                return Ok(Committed {
                    entry,
                    existed: true,
                });
            }
            self.index.delete(&id)?;
        }
        // Durable before files are placed: no deleted row can come back over them (#509).
        self.index.sync()?;
        let now = self.now();
        let entry = Entry {
            artifact: a.artifact.clone(),
            kind: a.artifact.kind.clone(),
            fingerprint: a.recipe.input.fingerprint.clone(),
            recipe: a.recipe.clone(),
            bytes: bytes.len() as u64,
            content_blake3: a.content_blake3.clone(),
            duration_ms: a.duration_ms,
            created_at: now,
            last_use_at: now,
        };
        let meta = Meta {
            artifact: id.clone(),
            recipe: a.recipe.clone(),
            bytes: entry.bytes,
            content_blake3: entry.content_blake3.clone(),
            duration_ms: a.duration_ms,
            created_at: now,
        };
        let meta_bytes = serde_json::to_vec(&meta).map_err(|e| io(e.to_string()))?;
        let dir = kind_dir(&self.root, &a.artifact.kind);
        std::fs::create_dir_all(&dir)
            .map_err(|e| io(format!("cannot make {}: {e}", dir.display())))?;
        let staged_meta = self.stage(&a.artifact, "meta.json", &meta_bytes)?;
        let staged = match self.stage(&a.artifact, "json", &bytes) {
            Ok(p) => p,
            Err(e) => {
                let _ = std::fs::remove_file(&staged_meta);
                return Err(e);
            }
        };
        #[cfg(any(test, feature = "test-hooks"))]
        if let Some(mut f) = self.faults.before_place.take() {
            f();
        }
        // The meta first: a crash between the two renames leaves a meta without its artifact,
        // which the adoption deletes; never an artifact without the record of its recipe.
        let placed = std::fs::rename(&staged_meta, self.meta_of(&a.artifact))
            .and_then(|()| std::fs::rename(&staged, self.file_of(&a.artifact)));
        if let Err(e) = placed {
            let _ = std::fs::remove_file(&staged_meta);
            let _ = std::fs::remove_file(&staged);
            // A meta placed without its artifact (the second rename failed) goes too.
            if file_present(&self.file_of(&a.artifact)).is_ok_and(|f| !f) {
                let _ = std::fs::remove_file(self.meta_of(&a.artifact));
            }
            return Err(io(format!("cannot move an artifact into the cache: {e}")));
        }
        // The renames durable before the row (#509): a row never outlives the files it names.
        sync_dir(&dir).map_err(|e| io(format!("cannot sync the cache folder: {e}")))?;
        self.index.insert(&entry, &projects)?;
        self.evict(self.cap, Some(&id))?;
        Ok(Committed {
            entry,
            existed: false,
        })
    }

    /// The refusal of a recommit whose cached copy of `id` fails `schema`, the one passed with
    /// it (#451): `PLUGIN_OUTPUT_INVALID {reason: schema, rule: artifactSchema, cached: true,
    /// problems, truncated}`, nothing changed and the new copy not kept. A schema change takes
    /// a new analyzer version, which re-keys (#451 decision 3), so a ref committed again under
    /// another schema is the plugin's bug; the stale entry leaves by eviction or a purge. No
    /// schema (a built-in kind): its content was checked by its fin-core type at its commit.
    ///
    /// The cached file itself is read (at most `MAX_ARTIFACT_BYTES`) and checked, never trusted
    /// from its row's digest: after a power loss an index row may outlive a gc and describe
    /// bytes a later commit wrote (WAL `synchronous=NORMAL`; review of #451). One that cannot
    /// be read is `CACHE_IO` (the host's own file), nothing changed either.
    fn cached_refusal(
        &self,
        a: &CommitArgs,
        id: &str,
        schema: Option<&CompiledArgs>,
    ) -> Result<Option<CoreError>, CoreError> {
        let Some(schema) = schema else {
            return Ok(None);
        };
        let Some(entry) = self.index.get(id)? else {
            return Ok(None);
        };
        let mut bytes = Vec::new();
        std::fs::File::open(self.file_of(&a.artifact))
            .and_then(|f| f.take(MAX_ARTIFACT_BYTES + 1).read_to_end(&mut bytes))
            .map_err(|e| io(format!("cannot read a cached artifact to check it: {e}")))?;
        let Err(mut e) = parse_content(&a.artifact.kind, &bytes, entry.duration_ms, Some(schema))
        else {
            return Ok(None);
        };
        e.message = format!(
            "the cached {id} does not match the schema passed with it again (a schema change \
             takes a new analyzer version): {}",
            e.message
        );
        e.details["cached"] = json!(true);
        Ok(Some(e))
    }

    /// Writes `bytes` to a new staging file `.tmp-<pid>-<n>-<hex16>.<ext>` (made `O_EXCL`, no
    /// link followed), synced.
    fn stage(
        &mut self,
        artifact: &ArtifactRef,
        ext: &str,
        bytes: &[u8],
    ) -> Result<PathBuf, CoreError> {
        self.seq += 1;
        let path = self.root.join(format!(
            ".tmp-{}-{}-{}.{ext}",
            std::process::id(),
            self.seq,
            artifact.hex16
        ));
        let mut file = fin_shm::create_new_output(&path)?;
        let done = file.write_all(bytes).and_then(|()| file.sync_all());
        drop(file);
        if let Err(e) = done {
            let _ = std::fs::remove_file(&path);
            return Err(io(format!("cannot write a staged artifact: {e}")));
        }
        Ok(path)
    }

    /// The entry `artifact`, its last use set to now. With `project`, only when the artifact
    /// serves it. `None` for a malformed ref, no entry, or an entry whose files went (its row is
    /// dropped then); `CACHE_IO` when they cannot be read, the row kept (#510).
    pub fn get(
        &mut self,
        artifact: &str,
        project: Option<&str>,
    ) -> Result<Option<Entry>, CoreError> {
        let Ok(r) = ArtifactRef::parse(artifact) else {
            return Ok(None);
        };
        let id = r.to_string();
        let Some(mut entry) = self.index.get(&id)? else {
            return Ok(None);
        };
        if let Some(p) = project
            && !self.index.serves(&id, p)?
        {
            return Ok(None);
        }
        self.live(&r, &mut entry)
    }

    /// Touches a found entry, or drops its row when its files went.
    fn live(&mut self, r: &ArtifactRef, entry: &mut Entry) -> Result<Option<Entry>, CoreError> {
        if !self.present(r)? {
            self.index.delete(&entry.artifact.to_string())?;
            return Ok(None);
        }
        let now = self.now();
        self.index.touch(&entry.artifact.to_string(), now)?;
        entry.last_use_at = now;
        Ok(Some(entry.clone()))
    }

    /// The newest artifact of `kind` made from `fingerprint` (Decision 17's `analysis.find`):
    /// with `runtime`, only one whose recipe names that runtime class; with `project`, only one
    /// serving it.
    pub fn find(
        &mut self,
        fingerprint: &str,
        kind: ArtifactKind,
        runtime: Option<&RuntimeClass>,
        project: Option<&str>,
    ) -> Result<Option<Entry>, CoreError> {
        for mut e in self.index.of_fingerprint(fingerprint, &kind)? {
            if runtime.is_some_and(|rt| &e.recipe.runtime != rt) {
                continue;
            }
            if let Some(p) = project
                && !self.index.serves(&e.artifact.to_string(), p)?
            {
                continue;
            }
            let r = e.artifact.clone();
            if let Some(found) = self.live(&r, &mut e)? {
                return Ok(Some(found));
            }
        }
        Ok(None)
    }

    /// Records that `artifact` serves `project`; false when there is no such entry.
    pub fn serve(&mut self, project: &str, artifact: &str) -> Result<bool, CoreError> {
        let project = check_projects(&[project.to_string()])?.remove(0);
        let Ok(r) = ArtifactRef::parse(artifact) else {
            return Ok(false);
        };
        let id = r.to_string();
        if !self.index.contains(&id)? {
            return Ok(false);
        }
        self.index.add_projects(&id, &[project])?;
        Ok(true)
    }

    pub fn projects_of(&self, artifact: &str) -> Result<Vec<String>, CoreError> {
        self.index.projects_of(artifact)
    }

    /// Pins `artifact` for `holder`; false when there is no such entry.
    pub fn pin(&mut self, artifact: &str, holder: &str) -> Result<bool, CoreError> {
        check_holder(holder)?;
        match ArtifactRef::parse(artifact) {
            Ok(r) => self.index.pin(&r.to_string(), holder),
            Err(_) => Ok(false),
        }
    }

    /// Removes `holder`'s pin of `artifact`; whether there was one.
    pub fn unpin(&mut self, artifact: &str, holder: &str) -> Result<bool, CoreError> {
        check_holder(holder)?;
        Ok(self.index.unpin(Some(artifact), holder)? > 0)
    }

    /// Removes every pin of `holder` (a job's end, a project's close); how many.
    pub fn release(&mut self, holder: &str) -> Result<u64, CoreError> {
        check_holder(holder)?;
        self.index.unpin(None, holder)
    }

    pub fn pins_of(&self, artifact: &str) -> Result<Vec<String>, CoreError> {
        self.index.pinned(artifact)
    }

    pub fn status(&self) -> Result<Status, CoreError> {
        let (entries, bytes, pinned) = self.index.usage()?;
        // Every kind with an entry, by its full name: a pack's whether or not it is installed.
        let by_kind: BTreeMap<String, u64> = self.index.count_by_kind()?.into_iter().collect();
        Ok(Status {
            entries,
            bytes,
            cap_bytes: self.cap,
            pinned,
            by_kind,
        })
    }

    /// Sets the cap (`None`: 2 GiB) and evicts down to it.
    pub fn set_cap(&mut self, cap: Option<u64>) -> Result<GcResult, CoreError> {
        self.cap = cap.unwrap_or(DEFAULT_CAP);
        self.evict(self.cap, None)
    }

    /// Evicts down to `target` bytes (at most the cap; the cap without one).
    pub fn gc(&mut self, target: Option<u64>) -> Result<GcResult, CoreError> {
        let target = target.map_or(self.cap, |t| t.min(self.cap));
        self.evict(target, None)
    }

    /// Unpinned entries, least recently used first, until at most `target` bytes are held;
    /// `keep` is never evicted (the entry a commit has just put in place). An artifact that
    /// cannot be removed now (Windows: a file still open) stays for the next pass.
    fn evict(&mut self, target: u64, keep: Option<&str>) -> Result<GcResult, CoreError> {
        let (_, mut bytes, _) = self.index.usage()?;
        let mut out = GcResult::default();
        if bytes > target {
            for row in self.index.eviction_order()? {
                if bytes <= target {
                    break;
                }
                if Some(row.artifact.as_str()) == keep {
                    continue;
                }
                if let Ok(r) = ArtifactRef::parse(&row.artifact) {
                    // The artifact first: a crash after it leaves a row without a file (dropped
                    // at the next open) and a lone meta (deleted by the adoption).
                    if remove_any(&self.file_of(&r)).is_err() {
                        continue;
                    }
                    let _ = remove_any(&self.meta_of(&r));
                }
                self.index.delete(&row.artifact)?;
                bytes = bytes.saturating_sub(row.bytes);
                out.evicted += 1;
                out.freed_bytes += row.bytes;
            }
        }
        out.bytes = bytes;
        Ok(out)
    }
}

/// Syncs a directory after renames into it (unix; elsewhere the renames stay best effort, as a
/// directory cannot be synced). A failure fails the commit before its row is inserted: the pair
/// placed is adopted at the next open (#509).
fn sync_dir(dir: &Path) -> std::io::Result<()> {
    #[cfg(unix)]
    std::fs::File::open(dir)?.sync_all()?;
    #[cfg(not(unix))]
    let _ = dir;
    Ok(())
}
