//! The library feature's error codes (#323): seeded from the old exit tables, with the comments
//! they stood under there; details `Open` until typed (errors plan Task 4).

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::Class::*;
use crate::{Details, Entry};

const F: &str = "library";

pub const CODES: &[Entry] = &[
    Entry::open(F, "ASSET_IN_USE", Validation),
    Entry::open(F, "ASSET_NOT_FOUND", Validation),
    Entry::open(F, "ASSET_UNREADABLE", Validation),
    // Libraries (sub-project 5D Decision 51): a root that cannot be a library, one that
    // overlaps another, a library or name the server does not know or already has, a file
    // or a path the catalog cannot answer (`details.fileIds` for an ambiguous one), a search
    // cursor that ran out or never was, a query the search refuses, a library that opens
    // nothing, two names the volume folds into one key (a warning).
    Entry::open(F, "LIBRARY_ROOT_INVALID", Validation),
    Entry::open(F, "LIBRARY_OVERLAP", Validation),
    Entry::open(F, "LIBRARY_NOT_FOUND", Validation),
    Entry::open(F, "LIBRARY_NAME_TAKEN", Validation),
    // Arch D40: a library or linked-folder id the server already gave another root.
    Entry::typed::<LibraryIdTaken>(F, Validation),
    Entry::open(F, "FILE_NOT_FOUND", Validation),
    Entry::open(F, "PATH_AMBIGUOUS", Validation),
    Entry::open(F, "CURSOR_EXPIRED", Validation),
    Entry::open(F, "CURSOR_INVALID", Validation),
    Entry::open(F, "SEARCH_QUERY_INVALID", Validation),
    Entry::open(F, "LIBRARY_METADATA_ONLY", Validation),
    Entry::open(F, "NAME_COLLISION", Validation),
    // Libraries (5D): a file whose data is not on this machine (a placeholder; `hydrate` is
    // the owner's call) and one that differs from its catalogued row (rescan, then retry).
    Entry::open(F, "FILE_CLOUD_ONLY", Conflict),
    Entry::open(F, "FILE_CHANGED", Conflict),
    // Libraries (5D Decision 51): a library offline or paused, a root that cannot be read, a
    // catalog newer than this build or unusable, and the reasons and warnings a status shows
    // (`library.status`): wait, or the owner acts, then retry.
    Entry::open(F, "LIBRARY_OFFLINE", Unavailable),
    Entry::open(F, "LIBRARY_PAUSED", Unavailable),
    Entry::open(F, "LIBRARY_ROOT_UNREADABLE", Unavailable),
    Entry::open(F, "CATALOG_TOO_NEW", Unavailable),
    Entry::open(F, "CATALOG_UNAVAILABLE", Unavailable),
    Entry::open(F, "CATALOG_NOT_OPEN", Unavailable),
    Entry::open(F, "ROOT_UNMOUNTED", Unavailable),
    Entry::open(F, "ROOT_VOLUME_CHANGED", Unavailable),
    Entry::open(F, "ROOT_EMPTY_SUSPECT", Unavailable),
    Entry::open(F, "ROOT_TIMEOUT", Unavailable),
    Entry::open(F, "ROOT_UNREACHABLE", Unavailable),
    Entry::open(F, "DIR_EMPTY_SUSPECT", Unavailable),
    Entry::open(F, "WATCH_DEGRADED", Unavailable),
    Entry::open(F, "WATCH_OVERFLOW", Unavailable),
    Entry::open(F, "WATCH_ERROR", Unavailable),
    Entry::open(F, "ENUMERATION_FALLBACK", Unavailable),
    // 7G (reserved by Task 1): `asset.update` refused (`details.reason`: `kindChanged`,
    // `fontPinned`, `tooShort`, `slotsMissing`, `sameContent`); a `fin guide` topic the server
    // does not have (`details.topic`, `topics`).
    Entry::open(F, "ASSET_UPDATE_INVALID", Validation),
    // Raised before the catalogue knew them (#100, #669): rows at the class they had, `internal`
    // (exit 6), details `Open`; another class is a listed break (D39).
    Entry::open(F, "CATALOG_ARGS_INVALID", Internal),
    Entry::open(F, "CATALOG_ARG_NOT_CLONEABLE", Internal),
    Entry::open(F, "CATALOG_EXTENSION_UNKNOWN", Internal),
    Entry::open(F, "CATALOG_OP_FAILED", Internal),
    Entry::open(F, "CATALOG_OP_UNKNOWN", Internal),
    Entry::open(F, "CATALOG_RESULT_NOT_CLONEABLE", Internal),
    Entry::open(F, "CATALOG_TEST_FAULT", Internal),
    Entry::open(F, "CATALOG_THREAD_EXITED", Internal),
    Entry::open(F, "CATALOG_THREAD_FAILED", Internal),
    Entry::open(F, "FILE_NOT_LISTED", Internal),
    Entry::open(F, "LIBRARY_BATCH_INVALID", Internal),
    Entry::open(F, "LIBRARY_BATCH_REFUSED", Internal),
    // #100: the refusal to accept a root that looks unmounted or empty, and a listing that would
    // mark most of a library missing after an accepted volume (the library goes offline): wait,
    // or the owner confirms the root, as `ROOT_EMPTY_SUSPECT` (exit 5). `WATCH_LIMIT` is a
    // `watchReason`, never sent as an error: the catalog's directories do not fit the kernel's
    // watch limit, so the library falls back to polling until the limit is raised, as the other
    // `WATCH_*` warnings (its sibling reasons `ENOSPC`, `EACCES`, `EMFILE`, `WATCH_ROOT_GONE`
    // are reasons, not codes).
    Entry::open(F, "LIBRARY_ROOT_SUSPECT", Unavailable),
    Entry::open(F, "ROOT_DROP_SUSPECT", Unavailable),
    Entry::open(F, "WATCH_LIMIT", Unavailable),
];

/// `LIBRARY_ID_TAKEN` (arch D40): a library or linked-folder id this server already holds.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct LibraryIdTaken {
    /// The id asked for.
    pub id: String,
}

impl Details for LibraryIdTaken {
    const CODE: &'static str = "LIBRARY_ID_TAKEN";
}
