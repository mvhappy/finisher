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
    let c: Claim = serde_json::from_slice(&fs::read(path).ok()?).ok()?;
    (c.device.get(..12) == Some(name.hash12())
        && c.n == name.n()
        && fin_core::ids::is_tag(&c.tag))
        .then_some(c)
}

/// Lists `devices/`. A missing directory is empty. Unreadable or malformed files are skipped:
/// a claim that does not decode holds nothing (its device writes it again by name).
pub(crate) fn list(project_dir: &Path) -> Result<Listing, StoreError> {
    let d = dir(project_dir);
    let rd = match fs::read_dir(&d) {
        Ok(rd) => rd,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(Listing::default()),
        Err(e) => return Err(StoreError::io(&d)(e)),
    };
    let mut out = Listing::default();
    let mut from_sets = Vec::new();
    for entry in rd {
        let Ok(entry) = entry else { continue };
        let name = entry.file_name().to_string_lossy().into_owned();
        if let Some(n) = ClaimName::parse(&name) {
            if let Some(c) = read_claim(&entry.path(), &n) {
                out.claims.insert((c.device.clone(), c.n), c);
            }
            out.files.push(n);
        } else if let Some(s) = ClaimSetName::parse(&name) {
            if let Some(set) = fs::read(entry.path())
                .ok()
                .and_then(|b| serde_json::from_slice::<ClaimSet>(&b).ok())
            {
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
    Ok(out)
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
