//! The claim files under `.finisher/devices/` (spec 4 §4.9.1): reading the listing (claims and
//! claim sets, as their union) and writing one claim once.

use std::collections::BTreeMap;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::names::{ClaimName, ClaimSetName};
use crate::{StoreError, fsio, unwritable};

/// The directory under `.finisher/`.
pub const DIR: &str = "devices";

/// `devices/` of `project_dir`.
pub fn dir(project_dir: &Path) -> PathBuf {
    project_dir.join(".finisher").join(DIR)
}

/// One claim: device `device` (`blake3(projectId ‖ serverId)` in hex, so the folder does not
/// publish the server id) mints in namespace `n` under `tag`. `nonce` is fresh per write, so
/// a twin writing the same name is told apart on read-back.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Claim {
    pub device: String,
    pub n: u32,
    pub tag: String,
    pub nonce: String,
}

/// A claim set (`set-<ulid>.json`): the claims compaction folded, with every earlier set's.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ClaimSet {
    pub claims: Vec<Claim>,
}

/// What `devices/` holds.
#[derive(Debug, Clone, Default)]
pub(crate) struct Listing {
    /// The union of claims and claim sets, one per `(device, n)` (a claim file wins over a
    /// set's copy), ordered by `(device, n)`.
    pub claims: BTreeMap<(String, u32), Claim>,
    /// The claim files by name.
    pub files: Vec<ClaimName>,
    /// The claim sets by name, oldest first.
    pub sets: Vec<ClaimSetName>,
    /// Listed by [`list`], which skips what it cannot read; [`list_strict`] does not.
    pub tolerant: bool,
}

impl Listing {
    /// Whether any listed claim holds `tag`.
    pub fn holds(&self, tag: &str) -> bool {
        self.claims.values().any(|c| c.tag == tag)
    }

    /// The claims of `device`.
    pub fn of<'a>(&'a self, device: &'a str) -> impl Iterator<Item = &'a Claim> + 'a {
        self.claims.values().filter(move |c| c.device == device)
    }
}

/// A claim file's content when it is well-formed and matches its name.
fn read_claim(path: &Path, name: &ClaimName) -> Option<Claim> {
    decode_claim(&fs::read(path).ok()?, name)
}

/// [`read_claim`] of bytes already read.
fn decode_claim(bytes: &[u8], name: &ClaimName) -> Option<Claim> {
    let c: Claim = serde_json::from_slice(bytes).ok()?;
    (c.device.get(..12) == Some(name.hash12()) && c.n == name.n() && fin_core::ids::is_tag(&c.tag))
        .then_some(c)
}

/// Lists `devices/`. A missing directory is empty. Unreadable or malformed files are skipped:
/// a claim that does not decode holds nothing (its device writes it again by name).
pub(crate) fn list(project_dir: &Path) -> Result<Listing, StoreError> {
    list_in(project_dir, false).map(|(l, _)| l)
}

/// [`list`] for an answer that depends on claim sets (a first claim, a collision move, a
/// claim folded away, #431): a file that cannot be read, or a claim set that does not
/// decode, is `IO_ERROR` (retried by the next write), never absent, as it may hold a claim
/// whose tag or nonce decides; so is a claim file that cannot be read (a first claim then
/// waits for it). A file deleted while listing (compaction retired it into a newer set)
/// lists the directory once more; gone again (a listing cache that keeps showing it), it is
/// `IO_ERROR` too, as the listing may miss the set that replaced it.
pub(crate) fn list_strict(project_dir: &Path) -> Result<Listing, StoreError> {
    match list_in(project_dir, true)? {
        (l, false) => Ok(l),
        (_, true) => match list_in(project_dir, true)? {
            (l, false) => Ok(l),
            (_, true) => {
                let d = dir(project_dir);
                Err(StoreError::io(&d)(io::Error::new(
                    io::ErrorKind::NotFound,
                    "claim files listed are gone: the listing is stale, try again",
                )))
            }
        },
    }
}

/// The listing, and whether (strict) a listed file was gone when read.
fn list_in(project_dir: &Path, strict: bool) -> Result<(Listing, bool), StoreError> {
    let d = dir(project_dir);
    let rd = match fs::read_dir(&d) {
        Ok(rd) => rd,
        Err(e) if e.kind() == io::ErrorKind::NotFound => {
            let empty = Listing {
                tolerant: !strict,
                ..Listing::default()
            };
            return Ok((empty, false));
        }
        Err(e) => return Err(StoreError::io(&d)(e)),
    };
    let mut out = Listing {
        tolerant: !strict,
        ..Listing::default()
    };
    let mut from_sets = Vec::new();
    let mut gone = false;
    // A strict read: `None` for a file gone since the listing, an error for any other failure.
    let mut read = |path: &Path| -> Result<Option<Vec<u8>>, StoreError> {
        match fs::read(path) {
            Ok(b) => Ok(Some(b)),
            Err(e) if e.kind() == io::ErrorKind::NotFound => {
                gone = true;
                Ok(None)
            }
            Err(e) => Err(StoreError::io(path)(e)),
        }
    };
    for entry in rd {
        let entry = match entry {
            Ok(entry) => entry,
            Err(e) if strict => return Err(StoreError::io(&d)(e)),
            Err(_) => continue,
        };
        let name = entry.file_name().to_string_lossy().into_owned();
        let path = entry.path();
        if let Some(n) = ClaimName::parse(&name) {
            let bytes = if strict {
                read(&path)?
            } else {
                fs::read(&path).ok()
            };
            if let Some(c) = bytes.and_then(|b| decode_claim(&b, &n)) {
                out.claims.insert((c.device.clone(), c.n), c);
            }
            out.files.push(n);
        } else if let Some(s) = ClaimSetName::parse(&name) {
            let set = if strict {
                match read(&path)? {
                    Some(b) => Some(serde_json::from_slice::<ClaimSet>(&b).map_err(|e| {
                        StoreError::io(&path)(io::Error::new(
                            io::ErrorKind::InvalidData,
                            format!("the claim set does not decode: {e}"),
                        ))
                    })?),
                    None => None,
                }
            } else {
                fs::read(&path)
                    .ok()
                    .and_then(|b| serde_json::from_slice::<ClaimSet>(&b).ok())
            };
            if let Some(set) = set {
                from_sets.extend(set.claims);
            }
            out.sets.push(s);
        }
    }
    for c in from_sets {
        if fin_core::ids::is_tag(&c.tag) {
            out.claims.entry((c.device.clone(), c.n)).or_insert(c);
        }
    }
    out.files.sort();
    out.sets.sort();
    Ok((out, gone))
}

/// Reads claim `name` by name, past any directory listing cache.
pub(crate) fn read_by_name(project_dir: &Path, name: &ClaimName) -> Option<Claim> {
    read_claim(&dir(project_dir).join(name.to_string()), name)
}

/// Writes `claim` once (`write_once`; an existing file is kept) and returns what the file
/// holds after: `claim` itself, or the claim that was there first. A folder that cannot be
/// written is `PROJECT_DIR_UNWRITABLE`: a device that cannot claim allocates nothing.
pub(crate) fn write(project_dir: &Path, claim: &Claim) -> Result<Claim, StoreError> {
    let d = dir(project_dir);
    fs::create_dir_all(&d).map_err(unwritable(&d))?;
    let name = ClaimName::new(&claim.device[..12], claim.n).expect("a device hash is hex");
    let bytes = serde_json::to_vec(claim)?;
    match fsio::write_once(&d, &name.to_string(), &bytes) {
        Ok(()) => {}
        Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {}
        Err(e) => {
            // The final directory fsync can fail with the file in place: read it back.
            if read_by_name(project_dir, &name).is_none() {
                return Err(unwritable(&d.join(name.to_string()))(e));
            }
        }
    }
    read_by_name(project_dir, &name).ok_or_else(|| {
        unwritable(&d.join(name.to_string()))(io::Error::new(
            io::ErrorKind::InvalidData,
            "the claim does not read back",
        ))
    })
}
