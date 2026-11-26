//! The `fonts` group's answers (arch D54 outputs, #325 Task 4c): `ls` (the catalog, or this
//! branch's pins with `--pinned`), `status` and `fetch` (the server's `fonts.status`,
//! `fin-fonts`' `FontsStatus`, mirrored here: `fin` does not depend on `fin-fonts`), and the pin
//! writes' `resolved` parts (`pin`, `repin`, `unpin`), the same part in a `batch` line. A pin's
//! `fontSource` (#571: `source` is a string elsewhere) is `fin_core`'s `FontSource` and
//! `damaged` its `CoreError`, which take unknown keys: objects, named in the docs.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use super::super::edit::out::{Committed, Planned};
use super::super::item::out::resolved;

/// `fin fonts repin`: the commit, the head it left `unchanged` (the pin already holds the
/// catalog's file: no commit, no record, as `asset reprobe` answers, #712), or with
/// `--dry-run` the plan; `kind` says which.
#[derive(Debug, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum RepinOutput {
    Committed(Committed<FontsRepin>),
    Unchanged(RepinUnchanged),
    Planned(Planned<FontsRepin>),
}

/// `fin fonts ls`: the catalog, or with `--pinned` this branch's pins; `kind` says which.
#[derive(Debug, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "kind", rename_all = "camelCase", deny_unknown_fields)]
pub enum FontsLsOutput {
    Catalog(FontsLsCatalog),
    Pinned(FontsLsPinned),
}

/// `fin fonts fetch`: the server's file states once every requested file is cached.
pub type FontsFetchOutput = FontsStatusOutput;

/// A font file's state in this server's font cache (`fin-fonts`' `FileState`); `kind` says
/// which.
#[derive(Debug, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "kind", rename_all = "camelCase", deny_unknown_fields)]
pub enum FileState {
    Cached {},
    /// Not cached and not queued: never requested, or background fetching is off.
    Missing {},
    Queued {},
    Fetching {
        bytes: u64,
        total: u64,
    },
    #[serde(rename_all = "camelCase")]
    Failed {
        reason: String,
        retry_at: crate::registry_output::UnixMs,
    },
}

resolved! {
    /// `fin fonts ls` (`--catalog`, `--cached`, `--detail`): the catalog's entries, and
    /// `other`, the files open projects pin that the catalog does not list (left out when
    /// none, and with `--catalog`).
    FontsLsCatalog {
        pub catalog_version: String,
        pub entries: Vec<LsEntry>,
        #[serde(default)]
        pub other: Option<Vec<LsOther>>,
    }

    /// One catalog entry; with `--detail`, its licence (an SPDX id) and scripts.
    LsEntry {
        pub entry: String,
        pub family: String,
        pub styles: Vec<LsStyle>,
        #[serde(default)]
        pub licence: Option<String>,
        #[serde(default)]
        pub scripts: Option<Vec<String>>,
    }

    /// One style of an entry (`italic` only when true); with `--detail`, its file's hash and
    /// size, its `cache` state here (`null` when the server does not list it) and its source
    /// URLs.
    LsStyle {
        pub style: String,
        pub weight: u16,
        pub cached: bool,
        pub pinned: bool,
        #[serde(default)]
        pub italic: Option<bool>,
        #[serde(default)]
        pub sha256: Option<String>,
        #[serde(default)]
        pub size: Option<u64>,
        #[serde(default)]
        pub cache: Option<FileState>,
        #[serde(default)]
        pub urls: Option<Vec<String>>,
    }

    /// A pinned file the catalog does not list (a font asset's, another catalog's).
    LsOther {
        pub keys: Vec<String>,
        pub sha256: String,
        pub cache: FileState,
    }

    /// `fin fonts ls --pinned` (`--detail`): the branch's pins and fallback order.
    FontsLsPinned {
        pub rev: u64,
        pub pins: Vec<LsPin>,
        pub fallback_order: Vec<String>,
    }

    /// One pin: `fontSource` `fin_core`'s `FontSource`, `fallback` its place in the order, the
    /// styles and captions using it; `cache` its file's ([`FileState`], `null` offline or when
    /// the server does not list it); with `--detail`, its file's hash, size and scripts.
    LsPin {
        pub key: String,
        pub font_source: fin_core::FontSource,
        #[serde(deserialize_with = "crate::registry_output::nullable")]
        #[schemars(required, transform = crate::registry_output::or_null)]
        pub fallback: Option<usize>,
        pub styles: Vec<String>,
        pub captions: Vec<String>,
        #[serde(deserialize_with = "crate::registry_output::nullable")]
        #[schemars(required, transform = crate::registry_output::or_null)]
        pub cache: Option<FileState>,
        #[serde(default)]
        pub sha256: Option<String>,
        #[serde(default)]
        pub size: Option<u64>,
        #[serde(default)]
        pub scripts: Option<Vec<String>>,
    }

    /// `fin fonts status` (and `fetch`): every catalog file's state here, then the files open
    /// projects pin that it does not list; `damaged` is `FONTS_DAMAGED` (`fin_core`'s
    /// `CoreError`), else `null`.
    FontsStatusOutput {
        pub catalog_version: String,
        pub auto_fetch: bool,
        #[serde(deserialize_with = "crate::registry_output::nullable")]
        #[schemars(required, schema_with = "crate::registry_output::ref_or_null::<fin_core::CoreError>")]
        pub damaged: Option<fin_core::CoreError>,
        pub files: Vec<FontFile>,
    }

    /// One font file (`fin-fonts`' `FontFileStatus`): `entry` and `style` its catalog style's
    /// when listed; `keys` the font keys open projects pin it as.
    FontFile {
        pub sha256: String,
        pub size: u64,
        #[serde(default)]
        pub entry: Option<String>,
        #[serde(default)]
        pub style: Option<String>,
        pub family: String,
        pub weight: u16,
        pub italic: bool,
        pub keys: Vec<String>,
        pub cache: FileState,
    }

    /// `fonts.pin`: the key, its file, `fontSource` (`fin_core`'s `FontSource`) and its place in
    /// the fallback order (`null` when not given); `unchanged` when the face was pinned so
    /// already (the commit changes nothing).
    FontsPin {
        pub key: String,
        pub sha256: String,
        pub font_source: fin_core::FontSource,
        #[serde(deserialize_with = "crate::registry_output::nullable")]
        #[schemars(required, transform = crate::registry_output::or_null)]
        pub fallback: Option<u32>,
        #[serde(default)]
        pub unchanged: Option<bool>,
    }

    /// `fonts.repin`: the key's file and catalog `pinnedBefore` and `pinnedAfter` (#571:
    /// `before` and `after` are a placement's neighbours elsewhere); `pinnedBefore` `null` when
    /// the commit cannot tell (a keyed retry); `unchanged` when both are the same (then nothing
    /// is committed, #712; a `batch` line commits with the others).
    FontsRepin {
        pub key: String,
        #[serde(deserialize_with = "crate::registry_output::nullable")]
        #[schemars(required, transform = crate::registry_output::or_null)]
        pub pinned_before: Option<RepinFile>,
        pub pinned_after: RepinFile,
        #[serde(default)]
        pub unchanged: Option<bool>,
    }

    /// A catalog pin's file and catalog version.
    RepinFile {
        pub sha256: String,
        pub catalog: String,
    }

    /// `fonts.unpin`.
    FontsUnpin {
        pub key: String,
    }

    /// A repin that changes nothing: `rev` the head as read, nothing committed.
    RepinUnchanged {
        pub unchanged: bool,
        pub rev: u64,
        pub resolved: FontsRepin,
    }
}
