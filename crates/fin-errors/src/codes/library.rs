//! The library feature's error codes (#323): seeded from the old exit tables, with the comments
//! they stood under there; details typed in Task 4e (`library/files.rs`, `library/catalog.rs`).
//! Thirteen stay `Open` (the reason beside each row).

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::Class::*;
use crate::{Details, Entry};

#[path = "library/catalog.rs"]
mod catalog;
#[path = "library/files.rs"]
mod files;
pub use catalog::*;
pub use files::*;

const F: &str = "library";

pub const CODES: &[Entry] = &[
    Entry::typed::<AssetInUse>(F, Validation),
    Entry::typed::<AssetNotFound>(F, Validation),
    Entry::typed::<AssetUnreadable>(F, Validation),
    // Libraries (sub-project 5D Decision 51): a root that cannot be a library, one that
    // overlaps another, a library or name the server does not know or already has, a file
    // or a path the catalog cannot answer (`details.fileIds` for an ambiguous one), a search
    // cursor that ran out or never was, a query the search refuses, a library that opens
    // nothing, two names the volume folds into one key (a warning).
    Entry::typed::<LibraryRootInvalid>(F, Validation),
    Entry::typed::<LibraryOverlap>(F, Validation),
    Entry::typed::<LibraryNotFound>(F, Validation),
    Entry::typed::<LibraryNameTaken>(F, Validation),
    // Arch D40: a library or linked-folder id the server already gave another root.
    Entry::typed::<LibraryIdTaken>(F, Validation),
    Entry::typed::<FileNotFound>(F, Validation),
    Entry::typed::<PathAmbiguous>(F, Validation),
    // Stays `Open` (Task 4e): every site sends `{}` (the Effect generator has no form for an
    // empty closed object).
    Entry::open(F, "CURSOR_EXPIRED", Validation),
    Entry::typed::<CursorInvalid>(F, Validation),
    Entry::typed::<SearchQueryInvalid>(F, Validation),
    Entry::typed::<LibraryMetadataOnly>(F, Validation),
    Entry::typed::<NameCollision>(F, Validation),
    // Libraries (5D): a file whose data is not on this machine (a placeholder; `hydrate` is
    // the owner's call) and one that differs from its catalogued row (rescan, then retry).
    // Stays `Open` (Task 4e): every site sends `{}` (the Effect generator has no form for an
    // empty closed object).
    Entry::open(F, "FILE_CLOUD_ONLY", Conflict),
    Entry::typed::<FileChanged>(F, Conflict),
    // Libraries (5D Decision 51): a library offline or paused, a root that cannot be read, a
    // catalog newer than this build or unusable, and the reasons and warnings a status shows
    // (`library.status`): wait, or the owner acts, then retry.
    Entry::typed::<LibraryOffline>(F, Unavailable),
    Entry::typed::<LibraryPaused>(F, Unavailable),
    Entry::typed::<LibraryRootUnreadable>(F, Unavailable),
    Entry::typed::<CatalogTooNew>(F, Unavailable),
    // Stays `Open` (Task 4e): a library's offline or watch reason (`offlineReason`, `watchReason`),
    // never raised with details.
    Entry::open(F, "CATALOG_UNAVAILABLE", Unavailable),
    Entry::typed::<CatalogNotOpen>(F, Unavailable),
    Entry::typed::<RootUnmounted>(F, Unavailable),
    Entry::typed::<RootVolumeChanged>(F, Unavailable),
    // Stays `Open` (Task 4e): every site sends `{}` (the Effect generator has no form for an
    // empty closed object).
    Entry::open(F, "ROOT_EMPTY_SUSPECT", Unavailable),
    // Stays `Open` (Task 4e): a library's offline or watch reason (`offlineReason`, `watchReason`),
    // never raised with details.
    Entry::open(F, "ROOT_TIMEOUT", Unavailable),
    // Stays `Open` (Task 4e): a library's offline or watch reason (`offlineReason`, `watchReason`),
    // never raised with details.
    Entry::open(F, "ROOT_UNREACHABLE", Unavailable),
    Entry::typed::<DirEmptySuspect>(F, Unavailable),
    // Stays `Open` (Task 4e): every site sends `{}` (the Effect generator has no form for an
    // empty closed object).
    Entry::open(F, "WATCH_DEGRADED", Unavailable),
    // Stays `Open` (Task 4e): a library's offline or watch reason (`offlineReason`, `watchReason`),
    // never raised with details.
    Entry::open(F, "WATCH_OVERFLOW", Unavailable),
    // Stays `Open` (Task 4e): a library's offline or watch reason (`offlineReason`, `watchReason`),
    // never raised with details.
    Entry::open(F, "WATCH_ERROR", Unavailable),
    // Stays `Open` (Task 4e): nothing raises it yet.
    Entry::open(F, "ENUMERATION_FALLBACK", Unavailable),
    // 7G (reserved by Task 1): `asset.update` refused (`details.reason`: `kindChanged`,
    // `fontPinned`, `tooShort`, `slotsMissing`, `sameContent`); a `fin guide` topic the server
    // does not have (`details.topic`, `topics`).
    Entry::typed::<AssetUpdateInvalid>(F, Validation),
    // Raised before the catalogue knew them (#100, #669): rows at the class they had, `internal`
    // (exit 6); another class is a listed break (D39).
    Entry::typed::<CatalogArgsInvalid>(F, Internal),
    Entry::typed::<CatalogArgNotCloneable>(F, Internal),
    Entry::typed::<CatalogExtensionUnknown>(F, Internal),
    Entry::typed::<CatalogOpFailed>(F, Internal),
    Entry::typed::<CatalogOpUnknown>(F, Internal),
    Entry::typed::<CatalogResultNotCloneable>(F, Internal),
    Entry::typed::<CatalogTestFault>(F, Internal),
    Entry::typed::<CatalogThreadExited>(F, Internal),
    Entry::typed::<CatalogThreadFailed>(F, Internal),
    // Stays `Open` (Task 4e): every site sends `{}` (the Effect generator has no form for an
    // empty closed object).
    Entry::open(F, "FILE_NOT_LISTED", Internal),
    Entry::typed::<LibraryBatchInvalid>(F, Internal),
    // Stays `Open` (Task 4e): every site sends `{}` (the Effect generator has no form for an
    // empty closed object).
    Entry::open(F, "LIBRARY_BATCH_REFUSED", Internal),
    // #100: the refusal to accept a root that looks unmounted or empty, and a listing that would
    // mark most of a library missing after an accepted volume (the library goes offline): wait,
    // or the owner confirms the root, as `ROOT_EMPTY_SUSPECT` (exit 5). `WATCH_LIMIT` is a
    // `watchReason`, never sent as an error: the catalog's directories do not fit the kernel's
    // watch limit, so the library falls back to polling until the limit is raised, as the other
    // `WATCH_*` warnings (its sibling reasons `ENOSPC`, `EACCES`, `EMFILE`, `WATCH_ROOT_GONE`
    // are reasons, not codes); it stays `Open` (Task 4e).
    Entry::typed::<LibraryRootSuspect>(F, Unavailable),
    Entry::typed::<RootDropSuspect>(F, Unavailable),
    Entry::open(F, "WATCH_LIMIT", Unavailable),
    // 8J Task 4 review (#877; plugins-first-class §6.3 M5): a library stage whose plugin can send
    // data out runs only while a person who reaches the library turned it on; else it is held,
    // a `library.status` warning, and its jobs fail with this at dispatch (no attempt spent): a
    // person turns the stage on, then it runs.
    Entry::typed::<StageHeld>(F, Unavailable),
];

/// `STAGE_HELD`: the library stage held and why (an open string: `needsPerson` today).
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct StageHeld {
    /// The stage's name.
    pub stage: String,
    /// Why it is held: `needsPerson` (no person who reaches the library turned it on).
    pub reason: String,
}

impl Details for StageHeld {
    const CODE: &'static str = "STAGE_HELD";
}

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
