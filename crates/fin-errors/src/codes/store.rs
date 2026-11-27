//! The store feature's error codes (#323): seeded from the old exit tables, with the comments
//! they stood under there. Details typed in errors plan Task 4a: the kernel's in fin-core
//! (`fin_core::details::store`), the rest in `store/`.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::Class::*;
use crate::{Details, Entry};

use fin_core::details::store as kernel;

#[path = "store/files.rs"]
mod files;
#[path = "store/writes.rs"]
mod writes;

const F: &str = "store";

pub const CODES: &[Entry] = &[
    Entry::typed::<kernel::SchemaVersion>(F, Validation),
    Entry::typed::<files::ProjectNotFound>(F, Validation),
    Entry::typed::<files::ProjectExists>(F, Validation),
    Entry::typed::<files::ProjectInvalid>(F, Validation),
    Entry::typed::<writes::BranchNotFound>(F, Validation),
    // A branch name two active branches hold, after an import (spec 4 §4.9.1).
    Entry::typed::<kernel::BranchAmbiguous>(F, Validation),
    Entry::typed::<files::ProjectDbMissing>(F, Validation),
    Entry::typed::<files::ProjectDbMismatch>(F, Validation),
    Entry::typed::<files::ProjectDirUnwritable>(F, Validation),
    // Stored history that this code cannot or will not read (sub-project 4).
    Entry::typed::<files::DbTooNew>(F, Validation),
    Entry::typed::<files::NotAProjectDb>(F, Validation),
    // `fin project verify` found a problem (`details.failed`, `details.report`).
    Entry::typed::<files::VerifyFailed>(F, Validation),
    // A project file or segment naming a hash algorithm this build does not know.
    // Open (#323 Task 4a): nothing raises it yet (the scan names it in a comment only).
    Entry::open(F, "UNSUPPORTED_HASH", Validation),
    // A damaged database with no way to rebuild it (no rev 0 anywhere).
    Entry::typed::<files::DbCorrupt>(F, Validation),
    // A manual rebuild that would drop records the folder no longer holds; a project
    // folder written under another genesis than the project file's.
    Entry::typed::<files::RebuildWouldLose>(F, Validation),
    Entry::typed::<files::GenesisMismatch>(F, Validation),
    Entry::typed::<kernel::NewerFormat>(F, Validation),
    Entry::typed::<kernel::InvalidFormat>(F, Validation),
    Entry::typed::<kernel::ReplayFailed>(F, Validation),
    // A stored (migrated) record too large for a segment: export stops at it.
    Entry::typed::<files::RecordTooLarge>(F, Validation),
    // A copy of a project folder opened by the server that uses the original (plan
    // Decision 6), or one whose original cannot be reached to tell.
    Entry::typed::<files::ProjectCopy>(F, Validation),
    Entry::typed::<files::ProjectOriginalUnreachable>(F, Validation),
    // Branches (sub-project 4B): a display name an active or merged branch holds; a write to
    // an archived branch (`fix`: restore it).
    Entry::typed::<writes::NameTaken>(F, Validation),
    Entry::typed::<writes::BranchArchived>(F, Validation),
    // History (sub-project 4B): the author has nothing to undo or redo on the branch.
    Entry::typed::<kernel::NothingToUndo>(F, Validation),
    Entry::typed::<kernel::NothingToRedo>(F, Validation),
    Entry::typed::<writes::BaseRevAhead>(F, Conflict),
    Entry::typed::<files::SegmentCollision>(F, Conflict),
    Entry::typed::<writes::ProjectReadOnly>(F, Conflict),
    Entry::typed::<writes::LeaseTakeoverRefused>(F, Conflict),
    Entry::typed::<writes::LeaseLost>(F, Conflict),
    Entry::typed::<writes::HistoryRewound>(F, Conflict),
    Entry::typed::<writes::TxSetAside>(F, Conflict),
    Entry::typed::<writes::TxTooLarge>(F, Usage),
    Entry::typed::<files::DbInUse>(F, Unavailable),
    // A damaged project database whose automatic rebuild waits for the project folder to read
    // in full (`details.importError`); the next open tries again (SYNC-7).
    Entry::typed::<files::RebuildDeferred>(F, Unavailable),
    Entry::typed::<ServerTooOld>(F, Validation),
    Entry::typed::<EditTooNew>(F, Validation),
    // A status warning (#43, #54): the project folder's mount lets its client cache what the
    // lease reads longer than the lease's timing allows; the fix is a remount.
    Entry::typed::<MountCacheUnsafe>(F, Unavailable),
    // Raised before the catalogue knew them (#100, #669): rows at the class they had, `internal`
    // (exit 6), details `Open`; another class is a listed break (D39).
    Entry::typed::<files::DbError>(F, Internal),
    // Open (#323 Task 4a), these to the end: every site sends `{}` (the Effect generator has no
    // form for an empty closed object): the errors here, and the status warnings after them
    // (`status/warnings.rs` `warn`, `rewind_warnings`; `MISSING_FROM_FOLDER` and `REWOUND` are
    // also a quarantine reason and a `HISTORY_REWOUND` reason, never an error's code there).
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
    Entry::typed::<files::SeedDiffers>(F, Internal),
    Entry::typed::<files::SeedPartial>(F, Internal),
    Entry::typed::<files::SeedUncompared>(F, Internal),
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
