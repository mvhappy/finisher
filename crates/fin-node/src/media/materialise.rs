//! The local job-input materialiser (#327, arch D38; plan `2026-11-23-arch-job-inputs.md`
//! Task 4): binds the inputs a media job's `in/inputs.json` lists to where they are on this
//! server and writes `in/inputs.local.json`, the one file of a job directory that may hold a
//! host path. `finisherd`'s `LocalJobInputMaterialiser` calls it through the napi
//! `materialiseMediaInputs` (`mod.rs`); a cell binds its own. Nothing here touches napi, so
//! `tests/media_inputs.rs` includes it natively.
//!
//! What is granted and refused is 6A's, unchanged (it moved here from `inputs.rs`):
//!
//! - **An original** (`asset:<id>`) is the file its location leads to under this server's roots
//!   ([`super::roots::find`], then [`super::locate`]) with the facts the worker's opener checks
//!   (size, mtime, file id), or absent: no regular file there (no reason), or refused (never
//!   granted): a path climbing out of the project (`escapes`), a link that leads nowhere
//!   (`link`), a directory whose listing is not local (`cloudOnly`: the worker treats it as gone,
//!   so a look may use its proxy, owner answer 4), a library or linked folder this server has no
//!   folder for (`unmapped`), or a file reached by resolving links (a `legacy` absolute path, or
//!   a relative one through a linked folder) or below a library or linked folder whose
//!   fingerprint, read through the opened handle with the algorithm its tag names, is not the
//!   model's or which is empty (`changed`: a crafted project cannot forge the fingerprint of a
//!   file it has not read). A `legacy` location's stored string is the host's
//!   ([`LocalRequest::legacy`]): `in/inputs.json` never carries it. The facts are the handle's,
//!   serialised as [`fin_library::Expect`] so the encodings are the opener's.
//! - **A font file** (`font:<assetId>`) is found the same way and bound only when its bytes hash
//!   to the face its asset pins (`font_file`); otherwise absent, so the worker is granted
//!   nothing else from a font asset (it tries the next candidate of the same face).
//! - **A media-cache entry** (`cache:<key>`) is its directory under the cache root when one is
//!   there (no link followed), pinned by `attachProxies`/`attachPcm` for the job; **the font
//!   cache** (`fonts`) is the server's; **a library file** (`library:<id>`) is the library's
//!   root with the catalogue's `Expect` for the file the job names.
//!
//! The grants (`reads`) are exactly the bound files, the font cache directory, each cache
//! entry's files (listed by its own checked `meta.json`, which must recompute its key) and each
//! library root. A materialiser that moves an input off the machine
//! must require `identity.contentHash` for asset, font and library inputs (D40); this one moves
//! nothing.

use std::collections::BTreeMap;
use std::fs::File;
use std::path::{Path, PathBuf};

use fin_core::{AssetLocation, CoreError};
use fin_library::types::Expect;
use fin_media::cache::{EntryMeta, MAX_META_BYTES, META_FILE};
use fin_media::jobs::{
    BINDING_FILE, Bound, BoundFile, CacheEntry, INPUTS_FILE, InputBinding, InputSource, JobInputs,
};
use fin_probe::FileMeta;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use super::inputs::write_json;
use super::locate::{CHANGED, IO, Located, UNMAPPED, deny_dataless, refusal};
use super::roots::{Roots, find};

/// A library's place here, for its `library:<id>` input.
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct LibraryPlace {
    /// The library's canonical root.
    pub root: PathBuf,
    /// The catalogue's `Expect` of the file the job names (wire form).
    pub expect: Value,
    #[serde(default)]
    pub hydrate: bool,
}

/// What the local materialiser needs besides the input list: where things are on this server.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct LocalRequest {
    /// The list to bind, written as `in/inputs.json` first; absent: the one `prepare` wrote.
    #[serde(default)]
    pub inputs: Option<JobInputs>,
    /// Inputs to add to the list `prepare` wrote (a waveform's `pcm48` entry), written back.
    #[serde(default)]
    pub add: Vec<fin_media::jobs::JobInput>,
    /// Where asset locations lead (`media/roots.ts` `rootsOf`).
    #[serde(default)]
    pub roots: Option<Roots>,
    /// A `legacy` asset's stored schema-8 string, by asset id (`prepare`'s answer).
    #[serde(default)]
    pub legacy: BTreeMap<String, String>,
    /// `<server-data>/fonts`.
    #[serde(default)]
    pub font_cache: Option<PathBuf>,
    /// The media cache's root (`MediaCache.root`): entry `k` is `<root>/<k[0..2]>/<k>`.
    #[serde(default)]
    pub cache_root: Option<PathBuf>,
    /// Libraries by id.
    #[serde(default)]
    pub libraries: BTreeMap<String, LibraryPlace>,
}

/// What [`materialise_local`] made.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Materialised {
    pub binding: InputBinding,
    /// The sandbox read grants: sorted, once each.
    pub reads: Vec<String>,
}

/// `found`'s file through the library's opener: from its root by its chain, no link followed,
/// the handle's identity checked against `expect`, a placeholder never hydrated.
fn open(found: &Located, expect: &Expect) -> Result<File, Option<&'static str>> {
    fin_library::open_for_read(&found.root, &found.rel, expect, false).map_err(|e| refusal(&e))
}

/// `path` with `expect` as a binding carries it: `Expect`'s own serde form holds the encodings
/// (`mtimeNs` decimal, `fileId` base64); the device is the host's check, not the worker's (it
/// opens the file from its own folder).
fn wire(path: &Path, expect: &Expect) -> Option<BoundFile> {
    let mut wire = serde_json::to_value(expect).ok()?;
    wire["path"] = json!(path.to_str()?);
    wire.as_object_mut()?.remove("dev");
    serde_json::from_value(wire).ok()
}

/// The original of an asset at `location` under `roots` with the model's `fingerprint`, as a
/// binding places it (module docs): `Err(None)` when no regular file is there, `Err(Some(why))`
/// refused. Every original a job or a host check reads is found here.
pub fn original_here(
    roots: &Roots,
    location: &AssetLocation,
    fingerprint: &str,
) -> Result<BoundFile, Option<&'static str>> {
    deny_dataless().map_err(|_| Some(IO))?;
    let found = find(roots, location)?;
    let expect = found.expect().ok_or(None)?;
    if found.verify {
        // Reached by resolving links, or below a folder that is not the project's: a crafted
        // project could name any file the server can read, but only one whose bytes it has read
        // carries its fingerprint (renders already require the match: plan 6E Task 7a). An
        // empty file's is its size (and for `fp1` its mtime) alone.
        if expect.size == 0 {
            return Err(Some(CHANGED));
        }
        let mut file = open(&found, &expect)?;
        let meta = file.metadata().map_err(|_| Some(CHANGED))?;
        // By the algorithm the stored value's tag names (`fp1` for a `legacy` asset).
        let same = fin_probe::fingerprint_matches(fingerprint, &mut file, FileMeta::of(&meta));
        if !same.unwrap_or(false) {
            return Err(Some(CHANGED));
        }
    }
    wire(&found.path, &expect).ok_or(None)
}

/// The file of a font asset at `location` as a binding places it, or `None`: [`find`] refuses
/// its location or finds no regular file (a cloud placeholder is never read), it is over
/// `fin_fonts::MAX_FILE_SIZE`, or its bytes are not the face its asset pins (`sha256`). A font
/// asset's path is the project's to say, so without this check a crafted project could name any
/// file the server can read with a cached face's sha256 and have the cold worker granted it.
/// The bytes are read through the opener with the facts the binding carries, so the worker's
/// open finds the file that was hashed.
fn font_file(roots: &Roots, location: &AssetLocation, sha256: &str) -> Option<BoundFile> {
    use std::io::Read;
    deny_dataless().ok()?;
    let found = find(roots, location).ok()?;
    let expect = found.expect()?;
    if expect.size == 0 || expect.size > fin_fonts::MAX_FILE_SIZE {
        return None;
    }
    let mut bytes = Vec::new();
    open(&found, &expect)
        .ok()?
        .take(fin_fonts::MAX_FILE_SIZE + 1)
        .read_to_end(&mut bytes)
        .ok()?;
    let ok = bytes.len() as u64 == expect.size && fin_fonts::sha256_hex(&bytes) == sha256;
    ok.then(|| wire(&found.path, &expect)).flatten()
}

/// The location an asset input leads to here: its own, or for a `legacy` one the stored string
/// the host's model holds (`None`: the request does not have it).
fn location_of(
    req: &LocalRequest,
    asset: &str,
    location: &Option<AssetLocation>,
    legacy: bool,
) -> Option<AssetLocation> {
    if legacy {
        return req.legacy.get(asset).map(AssetLocation::legacy);
    }
    location.clone()
}

/// A directory here, no link followed at its last segment (the cache's and the server's own
/// folders above it are the host's).
#[allow(clippy::disallowed_methods)] // the host's own folders (`scripts/clippy-allow.json`)
fn is_dir(p: &Path) -> bool {
    std::fs::symlink_metadata(p).is_ok_and(|m| m.is_dir())
}

/// The files a worker reads from the cache entry `key` at `dir`, or `None` when the entry is not
/// one: its `meta.json` is read through the checked opener (no link, a regular file, capped),
/// must pass `EntryMeta::check` (each listed name a plain file name) and recompute `key`.
fn entry_files(dir: &Path, key: &str, entry: CacheEntry) -> Option<Vec<PathBuf>> {
    use std::io::Read;
    let file = fin_shm::checked_open(&dir.join(META_FILE), MAX_META_BYTES).ok()?;
    let mut bytes = Vec::new();
    file.take(MAX_META_BYTES + 1).read_to_end(&mut bytes).ok()?;
    let meta: EntryMeta = serde_json::from_slice(&bytes).ok()?;
    if meta.check().ok()?.as_str() != key {
        return None;
    }
    let meta_file = dir.join(META_FILE);
    Some(match entry {
        CacheEntry::Proxy => vec![dir.join("proxy.mp4"), dir.join("table.bin"), meta_file],
        CacheEntry::Pcm48 => std::iter::once(meta_file)
            .chain(meta.files.iter().map(|f| dir.join(&f.name)))
            .collect(),
    })
}

fn path_str(p: &Path) -> String {
    p.to_string_lossy().into_owned()
}

/// Binds each input of `list` (module docs).
pub fn materialise_local(list: &JobInputs, req: &LocalRequest) -> Materialised {
    let mut binding = InputBinding::new();
    let mut reads: Vec<String> = Vec::new();
    for input in &list.inputs {
        let bound = bind(&input.source, input.identity.as_ref(), req, &mut reads);
        binding.inputs.insert(input.name.clone(), bound);
    }
    reads.sort();
    reads.dedup();
    Materialised { binding, reads }
}

fn bind(
    source: &InputSource,
    identity: Option<&fin_media::jobs::InputIdentity>,
    req: &LocalRequest,
    reads: &mut Vec<String>,
) -> Bound {
    let unmapped = Bound::absent(Some(UNMAPPED));
    match source {
        InputSource::Asset {
            asset,
            location,
            legacy,
        } => {
            let (Some(roots), Some(loc)) = (&req.roots, location_of(req, asset, location, *legacy))
            else {
                return unmapped;
            };
            let fingerprint = identity.map_or("", |i| i.fingerprint.as_str());
            match original_here(roots, &loc, fingerprint) {
                Ok(f) => {
                    reads.push(f.path.clone());
                    Bound::Present(f)
                }
                Err(why) => Bound::absent(why),
            }
        }
        InputSource::Font {
            asset,
            location,
            legacy,
            sha256,
        } => {
            let (Some(roots), Some(loc)) = (&req.roots, location_of(req, asset, location, *legacy))
            else {
                return unmapped;
            };
            match font_file(roots, &loc, sha256) {
                Some(f) => {
                    reads.push(f.path.clone());
                    Bound::Present(f)
                }
                None => Bound::absent(None),
            }
        }
        InputSource::Cache { key, entry } => {
            let dir = req.cache_root.as_ref().and_then(|root| {
                let k = fin_media::cache::CacheKey::parse(key).ok()?;
                Some(root.join(k.shard()).join(k.as_str()))
            });
            let found = dir
                .filter(|d| is_dir(d))
                .and_then(|d| entry_files(&d, key, *entry).map(|files| (d, files)));
            match found {
                Some((d, files)) => {
                    reads.extend(files.iter().map(|p| path_str(p)));
                    Bound::PresentDir { dir: path_str(&d) }
                }
                // Gone, or not the entry its key names (a corrupt or planted `meta.json`).
                None => Bound::absent(None),
            }
        }
        InputSource::Fonts {} => match req.font_cache.as_ref().filter(|d| is_dir(d)) {
            Some(d) => {
                reads.push(path_str(d));
                Bound::PresentDir { dir: path_str(d) }
            }
            None => Bound::absent(None),
        },
        InputSource::Library { library, .. } => match req.libraries.get(library) {
            Some(l) => {
                reads.push(path_str(&l.root));
                Bound::LibraryFile {
                    root: path_str(&l.root),
                    expect: l.expect.clone(),
                    hydrate: l.hydrate,
                }
            }
            None => unmapped,
        },
    }
}

/// What `materialiseMediaInputs` resolves to.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct Answer {
    reads: Vec<String>,
    /// The inputs bound absent, with the reason (none: not found).
    absent: Vec<Value>,
}

fn file_name(rel: &str) -> &str {
    rel.rsplit('/').next().unwrap_or(rel)
}

/// Binds the inputs of the job whose `in/` is `dir` and writes the binding (module docs).
pub fn materialise_dir(dir: &Path, req: LocalRequest) -> Result<String, CoreError> {
    let (mut list, mut write) = match &req.inputs {
        Some(list) => (list.clone(), true),
        None => (super::inputs::read_inputs(dir)?, false),
    };
    for input in &req.add {
        write |= list.get(&input.name).is_none();
        list.add(input.clone());
    }
    list.check()?;
    if write {
        write_json(dir, file_name(INPUTS_FILE), &list)?;
    }
    let m = materialise_local(&list, &req);
    write_json(dir, file_name(BINDING_FILE), &m.binding)?;
    let absent = m
        .binding
        .inputs
        .iter()
        .filter_map(|(n, b)| match b {
            Bound::Absent { reason } => Some(json!({ "input": n, "reason": reason })),
            _ => None,
        })
        .collect();
    serde_json::to_string(&Answer {
        reads: m.reads,
        absent,
    })
    .map_err(|e| CoreError::new("INTERNAL", e.to_string()))
}

#[cfg(test)]
#[path = "materialise_tests.rs"]
mod tests;
