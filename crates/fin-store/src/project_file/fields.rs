//! The project file's fields and versions ([`super`] reads and writes it): [`ProjectFile`],
//! [`FORMAT_VERSION`]/[`MIN_READER_VERSION`], and the [`Genesis`] a rebuild starts from.

use fin_core::{CoreError, Rational, SCHEMA_VERSION};
use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::StoreError;

/// The project file's format revision written by this code (4: U2 stage 3, per-branch leases
/// under `.finisher/leases/`; 3 was U2 stage 2's per-branch logs and format-4 segments, 2 U2
/// stage 1's device tags and `.finisher/devices/`; spec §4.9.5). A folder below it opens
/// read-only `OLD_LAYOUT`…
pub const FORMAT_VERSION: u32 = 4;
/// …and the oldest reader that understands it (a stage-2 build, at 3, meets 4 as
/// `NEWER_FORMAT` and never takes the root `lease.json` beside a branch lease).
pub const MIN_READER_VERSION: u32 = 4;

/// What the rev-0 project is built from: `fin_core::new_project(id, name, rate)`. `name` is
/// the name at creation (a later rename changes the file's `name`, not the history).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Genesis {
    pub name: String,
    pub rate: Rational,
}

/// The genesis every segment and snapshot header names (`genesisHash`): BLAKE3 of the
/// genesis's JSON (`{"name","rate"}`, field order fixed by the struct). A rebuild refuses a
/// project file whose genesis does not hash to it (`GENESIS_MISMATCH`), and verify reports
/// it: an edited `genesis.rate` would otherwise silently change a rebuilt history.
pub fn genesis_hash(g: &Genesis) -> String {
    crate::db::hash_bytes(&serde_json::to_vec(g).expect("a genesis always serialises"))
}

/// `GENESIS_MISMATCH` for segment `files` written under another genesis than `expected`
/// (an import error: they are not imported, and writes wait until they are moved out).
pub(crate) fn genesis_mismatch(expected: &str, files: Vec<String>) -> CoreError {
    CoreError::new(
        "GENESIS_MISMATCH",
        format!(
            "{} segment file(s) in the project folder were written under another genesis than this project's",
            files.len()
        ),
    )
    .with_details(json!({ "expected": expected, "files": files }))
    .with_fix("move these segment files out of .finisher/segments: they are not this project's history")
}

/// The genesis of a rev-0 project (its creation name and rate).
pub(crate) fn genesis_of(rev0: &fin_core::Project) -> Genesis {
    Genesis {
        name: rev0.name.clone(),
        rate: rev0.rate,
    }
}

/// The database's `genesisHash` (`meta`), computed from its rev-0 snapshot of `main` and
/// stored the first time.
pub(crate) fn db_genesis_hash(conn: &rusqlite::Connection) -> Result<String, StoreError> {
    if let Some(h) = crate::db::meta(conn, "genesisHash")? {
        return Ok(h);
    }
    let rev0 = crate::db::snapshot_at(conn, crate::MAIN, 0)?
        .ok_or_else(|| CoreError::new("DB_ERROR", "the database has no rev-0 snapshot of main"))?;
    let h = genesis_hash(&genesis_of(&rev0));
    crate::db::set_meta(conn, "genesisHash", &h)?;
    Ok(h)
}

/// `finisher.project.json`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProjectFile {
    pub id: String,
    pub name: String,
    pub schema_version: u32,
    /// The oldest model schema that reads this project (arch D39): absent while it equals
    /// `schemaVersion` (`fin_core::upgrade::floor_for`), so a file written up to the first
    /// additive step keeps its bytes. [`Self::is_newer`] compares it, not `schemaVersion`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub min_schema_version: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub format_version: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub min_reader_version: Option<u32>,
    /// The storage kind detected when the file was written (informational).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub storage: Option<String>,
    /// User override of the detected storage kind (`local`, `network` or `sync[:<provider>]`).
    /// Kept as raw JSON so a bad value cannot stop the project from opening: it is ignored
    /// with a warning instead ([`Store::storage_warning`](crate::Store::storage_warning)).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub storage_override: Option<serde_json::Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub genesis: Option<Genesis>,
    /// The key this project was created with (`Store::create`'s `idem`), hashed
    /// (`blake3:<hex>`, keyed by the project id): a retry of that create returns this project
    /// on any server, with or without its database. Never the key itself.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub create_key: Option<String>,
    /// The collection flag (`crate::collect`): `"never"`, or absent. Raw, so a value from a
    /// newer Finisher round-trips (and reads as `never`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub collect: Option<serde_json::Value>,
    /// The serving device's hash when this folder was made by a pull (U2 stage 2, spec 4
    /// §4.9.4 "Branch authority"): such a folder is not `main`'s home. Read only; sub-project
    /// 12 writes it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub replica_of: Option<String>,
    /// Fields of a newer revision, kept on rewrite.
    #[serde(flatten)]
    pub other: serde_json::Map<String, serde_json::Value>,
}

impl ProjectFile {
    /// A new project's file.
    pub(crate) fn new(id: &str, genesis: Genesis, storage: String) -> ProjectFile {
        ProjectFile {
            id: id.to_string(),
            name: genesis.name.clone(),
            schema_version: SCHEMA_VERSION,
            min_schema_version: fin_core::upgrade::floor_for(SCHEMA_VERSION),
            format_version: Some(FORMAT_VERSION),
            min_reader_version: Some(MIN_READER_VERSION),
            storage: Some(storage),
            storage_override: None,
            genesis: Some(genesis),
            create_key: None,
            collect: None,
            replica_of: None,
            other: serde_json::Map::new(),
        }
    }

    /// Written by a newer Finisher that this one cannot read: a `minReaderVersion` above our
    /// format version, or a model floor (`minSchemaVersion`, absent: `schemaVersion`) above
    /// ours. Either opens read-only (`NEWER_FORMAT`). A newer model whose floor this code
    /// meets is an additive step: the project opens, and its records are read tolerantly
    /// (arch D39).
    pub fn is_newer(&self) -> bool {
        self.min_schema_version.unwrap_or(self.schema_version) > SCHEMA_VERSION
            || self.min_reader_version.is_some_and(|v| v > FORMAT_VERSION)
    }

    /// Written in a layout older than this code's (`formatVersion` below [`FORMAT_VERSION`];
    /// absent counts as 1): opens read-only (`OLD_LAYOUT`) unless [`Self::is_newer`], which
    /// wins. Such a folder is never converted, leased or rewritten (spec §4.9.5).
    pub fn is_old(&self) -> bool {
        self.format_version.unwrap_or(1) < FORMAT_VERSION
    }
}

/// The genesis of a sub-project 2 project, from its database's rev-0 snapshot: only if
/// `new_project` rebuilds exactly that snapshot (otherwise a rebuild would not reproduce the
/// history, and nothing is backfilled).
pub(crate) fn genesis_from(id: &str, rev0: &fin_core::Project) -> Option<Genesis> {
    let g = Genesis {
        name: rev0.name.clone(),
        rate: rev0.rate,
    };
    let rebuilt = fin_core::new_project(id.to_string(), g.name.clone(), g.rate).ok()?;
    (rebuilt == *rev0).then_some(g)
}
