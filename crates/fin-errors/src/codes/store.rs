//! The store feature's error codes (#323): seeded from the old exit tables, with the comments
//! they stood under there; details `Open` until typed (errors plan Task 4).

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::Class::*;
use crate::{Details, Entry};

const F: &str = "store";

pub const CODES: &[Entry] = &[
    Entry::open(F, "SCHEMA_VERSION", Validation),
    Entry::open(F, "PROJECT_NOT_FOUND", Validation),
    Entry::open(F, "PROJECT_EXISTS", Validation),
    Entry::open(F, "PROJECT_INVALID", Validation),
    Entry::open(F, "BRANCH_NOT_FOUND", Validation),
    // A branch name two active branches hold, after an import (spec 4 §4.9.1).
    Entry::open(F, "BRANCH_AMBIGUOUS", Validation),
    Entry::open(F, "PROJECT_DB_MISSING", Validation),
    Entry::open(F, "PROJECT_DB_MISMATCH", Validation),
    Entry::open(F, "PROJECT_DIR_UNWRITABLE", Validation),
    // Stored history that this code cannot or will not read (sub-project 4).
    Entry::open(F, "DB_TOO_NEW", Validation),
    Entry::open(F, "NOT_A_PROJECT_DB", Validation),
    // `fin project verify` found a problem (`details.failed`, `details.report`).
    Entry::open(F, "VERIFY_FAILED", Validation),
    // A project file or segment naming a hash algorithm this build does not know.
    Entry::open(F, "UNSUPPORTED_HASH", Validation),
    // A damaged database with no way to rebuild it (no rev 0 anywhere).
    Entry::open(F, "DB_CORRUPT", Validation),
    // A manual rebuild that would drop records the folder no longer holds; a project
    // folder written under another genesis than the project file's.
    Entry::open(F, "REBUILD_WOULD_LOSE", Validation),
    Entry::open(F, "GENESIS_MISMATCH", Validation),
    Entry::open(F, "NEWER_FORMAT", Validation),
    Entry::open(F, "INVALID_FORMAT", Validation),
    Entry::open(F, "REPLAY_FAILED", Validation),
    // A stored (migrated) record too large for a segment: export stops at it.
    Entry::open(F, "RECORD_TOO_LARGE", Validation),
    // A copy of a project folder opened by the server that uses the original (plan
    // Decision 6), or one whose original cannot be reached to tell.
    Entry::open(F, "PROJECT_COPY", Validation),
    Entry::open(F, "PROJECT_ORIGINAL_UNREACHABLE", Validation),
    // Branches (sub-project 4B): a display name an active or merged branch holds; a write to
    // an archived branch (`fix`: restore it).
    Entry::open(F, "NAME_TAKEN", Validation),
    Entry::open(F, "BRANCH_ARCHIVED", Validation),
    // History (sub-project 4B): the author has nothing to undo or redo on the branch.
    Entry::open(F, "NOTHING_TO_UNDO", Validation),
    Entry::open(F, "NOTHING_TO_REDO", Validation),
    Entry::open(F, "BASE_REV_AHEAD", Conflict),
    Entry::open(F, "SEGMENT_COLLISION", Conflict),
    Entry::open(F, "PROJECT_READ_ONLY", Conflict),
    Entry::open(F, "LEASE_TAKEOVER_REFUSED", Conflict),
    Entry::open(F, "LEASE_LOST", Conflict),
    Entry::open(F, "HISTORY_REWOUND", Conflict),
    Entry::open(F, "TX_SET_ASIDE", Conflict),
    Entry::open(F, "TX_TOO_LARGE", Usage),
    Entry::open(F, "DB_IN_USE", Unavailable),
    // A damaged project database whose automatic rebuild waits for the project folder to read
    // in full (`details.importError`); the next open tries again (SYNC-7).
    Entry::open(F, "REBUILD_DEFERRED", Unavailable),
    Entry::typed::<ServerTooOld>(F, Validation),
    Entry::typed::<EditTooNew>(F, Validation),
    // A status warning (#43, #54): the project folder's mount lets its client cache what the
    // lease reads longer than the lease's timing allows; the fix is a remount.
    Entry::typed::<MountCacheUnsafe>(F, Unavailable),
    // Raised before the catalogue knew them (#100, #669): rows at the class they had, `internal`
    // (exit 6), details `Open`; another class is a listed break (D39).
    Entry::open(F, "DB_ERROR", Internal),
    Entry::open(F, "NAMESPACE_UNCLAIMED", Internal),
    Entry::open(F, "REBUILD_CANCELLED", Internal),
    Entry::open(F, "TEST_FAULT", Internal),
    Entry::open(F, "BRANCH_RECORDS_IGNORED", Internal),
    Entry::open(F, "CLOCK_IGNORES_SLEEP", Internal),
    Entry::open(F, "COMPACTION_ABANDONED", Internal),
    Entry::open(F, "DB_REBUILT", Internal),
    Entry::open(F, "FOREIGN_FILES", Internal),
    Entry::open(F, "INCOMPLETE_FILES", Internal),
    Entry::open(F, "LEASE_CHECK", Internal),
    Entry::open(F, "LOCKED_FILES", Internal),
    Entry::open(F, "MISSING_FROM_FOLDER", Internal),
    Entry::open(F, "PROJECT_FILE_CONFLICT", Internal),
    Entry::open(F, "QUARANTINE", Internal),
    Entry::open(F, "REWOUND", Internal),
    Entry::open(F, "SALVAGE_INCOMPLETE", Internal),
    Entry::open(F, "SEED_DIFFERS", Internal),
    Entry::open(F, "SEED_PARTIAL", Internal),
    Entry::open(F, "SEED_UNCOMPARED", Internal),
    Entry::open(F, "SEGMENTS_MISSING", Internal),
    Entry::open(F, "SERVER_ID_RENEWED", Internal),
    Entry::open(F, "SPLIT_BRAIN_SUSPECTED", Internal),
    Entry::open(F, "STORAGE_OVERRIDE", Internal),
    Entry::open(F, "SYNC_ARRIVING", Internal),
];

/// `SERVER_TOO_OLD` (#720): a client one model step ahead of its server, whose edits that server
/// cannot read (a breaking step ahead, or the server's own `SCHEMA_VERSION` refusal of the
/// client's newer stamp). Final: the copy follows read-only; the fix is to update the server.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ServerTooOld {
    /// The model schema the server runs.
    pub server_schema: u32,
    /// The model schema the client writes.
    pub client_schema: u32,
}

impl Details for ServerTooOld {
    const CODE: &'static str = "SERVER_TOO_OLD";
}

/// `EDIT_TOO_NEW` (#720, owner ruling option 1): one edit of a client one additive model step
/// ahead that the server's strict read cannot read (an op or key of the newer step). Per edit, not
/// final: the client stays writable, and its edits that use nothing new are committed at the
/// server's version. The fix is to update the server.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct EditTooNew {
    /// The model schema the server runs.
    pub server_schema: u32,
    /// The model schema the client wrote the edit at.
    pub client_schema: u32,
    /// The op the server cannot read, or the op holding the key it cannot read.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub op: Option<String>,
    /// The key the server's strict read did not read, or, for an edit that failed at apply,
    /// the parameter path (or effect kind) the server has no spec for.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub key: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub job: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub asset: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fix: Option<String>,
}

impl Details for EditTooNew {
    const CODE: &'static str = "EDIT_TOO_NEW";
}

/// `MOUNT_CACHE_UNSAFE` (#43, #54), a status warning: the project folder's Linux mount lets its
/// client serve the lease files and listings from a cache longer than the lease's timing allows
/// (cifs `cache=loose|singleclient|ro`, `actimeo`/`acdirmax`/`acregmax`/`closetimeo` above 1 s,
/// `vers=1.0`; NFS `nocto`). The fix is a remount.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct MountCacheUnsafe {
    /// The mount's file-system type (`cifs`, `smb3`, `nfs`, `nfs4`).
    pub fs_type: String,
    /// The offending options, as the mount table spells them.
    pub options: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub job: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub asset: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fix: Option<String>,
}

impl Details for MountCacheUnsafe {
    const CODE: &'static str = "MOUNT_CACHE_UNSAFE";
}
