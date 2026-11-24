//! The adoption at open of the analysis cache (plan 8C Task 14; `store.rs`'s module docs):
//! staging files go; a row whose files are gone is dropped; a pair of files without a row is
//! adopted when its meta parses strictly, names it, its recipe recomputes its id and the
//! artifact's size and BLAKE3 match (serving no project until a commit or `serve` names one);
//! anything else under a kind's directory is deleted. A built-in kind's directory is `<kind>/`,
//! a pack kind's `@<publisher>/<name>/<kind>/` (#313), `<kind>` read back by
//! `decode_pack_kind_dir` (#460: `f_aces/` is `fAces`); a name at the root or at the `@` levels
//! that is not a kind's (or its plugin id's) is left alone, a `<kind>` name that does not
//! decode too (an interim build's un-encoded `fAces/` among them). Never fails the open over a
//! leftover; a path it cannot read (not gone: `NotFound`, `ENOTDIR`, `ELOOP`) fails it as
//! `CACHE_IO`, its rows and files kept (#510). A row-less pair is deleted only when a file is
//! missing, is no file the cache makes (a link, not regular, hard-linked, over its cap) or fails
//! a check; one it cannot read (permissions, `EMFILE`, `EIO`) is kept with a warning and tried
//! again at the next open (#538). An adopted artifact's content is not validated: neither a
//! built-in's fin-core type nor a pack kind's `artifactSchema` (#451; fin-node reads no
//! manifest, and the artifact passed both at its commit), only its size, BLAKE3 and recipe.

// The cache's own files under server data, never a library path.
#![allow(clippy::disallowed_methods)]

use std::collections::BTreeSet;
use std::io::Read;
use std::path::Path;

use fin_core::CoreError;
use fin_core::analysis::{
    ArtifactKind, ArtifactRef, BuiltinArtifactKind, decode_pack_kind_dir, plugin_id_ok,
};
use serde::Serialize;

use super::commit::{MAX_ARTIFACT_BYTES, META_CAP, Meta};
use super::index::{Entry, cache_io};
use super::store::{Cache, hex16, remove_any};

/// What the adoption at open did.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Adopted {
    /// Artifacts without a row that passed the checks and got one.
    pub adopted: u64,
    /// Artifacts (an artifact and its meta count once) or other names that were deleted.
    pub deleted: u64,
    /// Rows whose files were gone.
    pub dropped: u64,
    /// The index did not open (another schema version, a damaged file) and was made anew.
    pub index_replaced: bool,
    pub warnings: Vec<String>,
}

impl Cache {
    /// The adoption at open (module docs).
    pub(super) fn adopt(&mut self) -> Result<Adopted, CoreError> {
        let mut out = Adopted::default();
        let names = list(&self.root)?;
        for (name, _) in &names {
            if name.starts_with(".tmp-")
                && let Err(e) = remove_any(&self.root.join(name))
            {
                out.warnings.push(format!("cannot remove {name}: {e}"));
            }
        }
        for id in self.index.refs()? {
            // A row whose files cannot be read is not gone: the open fails, nothing changed (#510).
            let present = match ArtifactRef::parse(&id) {
                Ok(r) => self.present(&r)?,
                Err(_) => false,
            };
            if !present {
                self.index.delete(&id)?;
                out.dropped += 1;
            }
        }
        let now = self.now();
        for (name, is_dir) in names {
            if let Some(kind) = BuiltinArtifactKind::from_name(&name).map(ArtifactKind::from) {
                self.adopt_kind(kind, &self.root.join(&name), is_dir, now, &mut out)?;
            } else if name.starts_with('@') && is_dir {
                self.adopt_publisher(&name, now, &mut out)?;
            }
        }
        Ok(out)
    }

    /// `@<publisher>/`: every `<name>/<kind>/` under it whose `<kind>` decodes
    /// (`decode_pack_kind_dir`, canonical names only) to a pack kind of a plugin id; any other
    /// name at these two levels, and anything there that is not a directory, is left alone (as
    /// an unknown name at the root is).
    fn adopt_publisher(
        &mut self,
        publisher: &str,
        now: i64,
        out: &mut Adopted,
    ) -> Result<(), CoreError> {
        let pub_dir = self.root.join(publisher);
        for (name, is_dir) in list(&pub_dir)? {
            let plugin = format!("{publisher}/{name}");
            if !is_dir || !plugin_id_ok(&plugin) {
                continue;
            }
            let plugin_dir = pub_dir.join(&name);
            for (dir_name, is_dir) in list(&plugin_dir)? {
                let kind = decode_pack_kind_dir(&dir_name)
                    .and_then(|k| ArtifactKind::parse(&format!("{plugin}:{k}")).ok());
                if let Some(kind) = kind {
                    self.adopt_kind(kind, &plugin_dir.join(&dir_name), is_dir, now, out)?;
                }
            }
        }
        Ok(())
    }

    /// One kind's directory `dir` (a name that is not a directory is deleted): pairs of files
    /// adopted or deleted, anything else deleted.
    fn adopt_kind(
        &mut self,
        kind: ArtifactKind,
        dir: &Path,
        is_dir: bool,
        now: i64,
        out: &mut Adopted,
    ) -> Result<(), CoreError> {
        if !is_dir {
            let _ = remove_any(dir);
            out.deleted += 1;
            return Ok(());
        }
        let mut groups: BTreeSet<String> = BTreeSet::new();
        for (file, _) in list(dir)? {
            let stem = file
                .strip_suffix(".meta.json")
                .or_else(|| file.strip_suffix(".json"))
                .filter(|s| hex16(s));
            match stem {
                Some(s) => {
                    groups.insert(s.to_string());
                }
                None => {
                    let _ = remove_any(&dir.join(&file));
                    out.deleted += 1;
                }
            }
        }
        for stem in groups {
            let Ok(r) = ArtifactRef::new(kind.clone(), stem) else {
                continue;
            };
            if self.index.contains(&r.to_string())? {
                continue;
            }
            match self.verify(&r) {
                Verdict::Valid(meta) => {
                    let meta = *meta;
                    let entry = Entry {
                        artifact: r.clone(),
                        kind: kind.clone(),
                        fingerprint: meta.recipe.input.fingerprint.clone(),
                        recipe: meta.recipe,
                        bytes: meta.bytes,
                        content_blake3: meta.content_blake3,
                        duration_ms: meta.duration_ms,
                        created_at: meta.created_at,
                        last_use_at: now,
                    };
                    self.index.insert(&entry, &[])?;
                    out.adopted += 1;
                }
                Verdict::Invalid => {
                    let _ = remove_any(&self.file_of(&r));
                    let _ = remove_any(&self.meta_of(&r));
                    out.deleted += 1;
                }
                Verdict::Unreadable(why) => out.warnings.push(format!(
                    "cannot read the cached artifact {r}, kept without a row: {why}"
                )),
            }
        }
        Ok(())
    }

    /// An artifact without a row: valid when its meta parses (strictly), names it, its recipe
    /// recomputes its id, and the artifact file has the meta's size and BLAKE3; invalid when a
    /// file is missing, is no cache file (`opened`) or fails one of those checks; unreadable on
    /// any other error (#538).
    fn verify(&self, r: &ArtifactRef) -> Verdict {
        let mut text = Vec::new();
        let meta = match opened(fin_shm::checked_open(&self.meta_of(r), META_CAP)) {
            Ok(f) => f,
            Err(v) => return v,
        };
        if let Err(e) = meta.take(META_CAP + 1).read_to_end(&mut text) {
            return Verdict::Unreadable(e.to_string());
        }
        let Ok(meta) = serde_json::from_slice::<Meta>(&text) else {
            return Verdict::Invalid;
        };
        if meta.artifact != r.to_string() || meta.recipe.check().is_err() {
            return Verdict::Invalid;
        }
        if &meta.recipe.artifact_ref(r.kind.clone()) != r || meta.bytes > MAX_ARTIFACT_BYTES {
            return Verdict::Invalid;
        }
        let file = match opened(fin_shm::checked_open(&self.file_of(r), meta.bytes)) {
            Ok(f) => f,
            Err(v) => return v,
        };
        let mut hasher = blake3::Hasher::new();
        let mut n = 0u64;
        let mut reader = file.take(meta.bytes + 1);
        let mut buf = vec![0u8; 1 << 16];
        loop {
            let got = match reader.read(&mut buf) {
                Ok(got) => got,
                Err(e) => return Verdict::Unreadable(e.to_string()),
            };
            if got == 0 {
                break;
            }
            n += got as u64;
            hasher.update(&buf[..got]);
        }
        if n == meta.bytes && hasher.finalize().to_hex().as_str() == meta.content_blake3 {
            Verdict::Valid(Box::new(meta))
        } else {
            Verdict::Invalid
        }
    }
}

/// What [`Cache::verify`] found of a pair without a row.
enum Verdict {
    /// Adopted.
    Valid(Box<Meta>),
    /// Deleted: a file is missing, is no cache file, or fails a content check.
    Invalid,
    /// Kept and warned about (why, without a host path): it may be readable at the next open.
    Unreadable(String),
}

/// A `checked_open` of a pair's file: a missing file, or one the cache never makes (a link at
/// a segment, not a regular file, hard-linked, over the cap), is [`Verdict::Invalid`] and is
/// deleted without following a link; any other refusal (`io`, `busy`: permissions, `EMFILE`,
/// `EIO`; `changed`: replaced while opened, as a restore running beside the open does) is
/// [`Verdict::Unreadable`].
fn opened(open: Result<std::fs::File, CoreError>) -> Result<std::fs::File, Verdict> {
    open.map_err(|e| {
        let reason = e.details["reason"].as_str().unwrap_or("");
        if matches!(
            reason,
            "missing" | "link" | "notRegular" | "hardLinked" | "overCap"
        ) {
            return Verdict::Invalid;
        }
        // `details.cause` is an OS error code or an `ErrorKind`; `e.message` names the host path.
        let cause = e.details["cause"].as_str().map(|c| match c.parse::<i32>() {
            Ok(code) => std::io::Error::from_raw_os_error(code).to_string(),
            Err(_) => c.to_string(),
        });
        Verdict::Unreadable(match cause {
            Some(cause) => format!("{reason}: {cause}"),
            None => reason.to_string(),
        })
    })
}

/// The names in `dir`, each with whether it is a real directory (links are not followed).
fn list(dir: &Path) -> Result<Vec<(String, bool)>, CoreError> {
    let read = std::fs::read_dir(dir)
        .map_err(|e| cache_io("io", format!("the analysis cache could not be listed: {e}")))?;
    let mut out = Vec::new();
    for e in read {
        let e =
            e.map_err(|e| cache_io("io", format!("the analysis cache could not be listed: {e}")))?;
        // An unknown type is an error, never "not a folder" (that name would be removed); a
        // name gone since the listing is skipped.
        let is_dir = match e.file_type() {
            Ok(t) => t.is_dir(),
            Err(e) if super::store::gone(&e) => continue,
            Err(e) => {
                return Err(cache_io(
                    "io",
                    format!("the analysis cache could not be listed: {e}"),
                ));
            }
        };
        out.push((e.file_name().to_string_lossy().into_owned(), is_dir));
    }
    out.sort();
    Ok(out)
}
