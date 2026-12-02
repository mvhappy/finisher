//! The details of file commands' codes (fc §3.11, §9; plan 8L Task 1): rows of the plugins
//! feature, raised by the `plugin.file` kind from 8L Tasks 4–6.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::Details;

/// `FILE_TYPE_REFUSED` (8L Decision 4): an import's or a publish's input whose extension maps to
/// none of the command's `accepts` (the host's media-type table, `fin-plugin-api::media_types`).
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct FileTypeRefused {
    /// The command's `accepts`, as declared.
    pub accepts: Vec<String>,
    /// Relayed when a job ends with this code (its id, the asset it stood on, the fix).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub job: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub asset: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fix: Option<String>,
}

impl Details for FileTypeRefused {
    const CODE: &'static str = "FILE_TYPE_REFUSED";
}

/// `FILE_INPUT_TOO_LARGE` (8L Decision 4): an input file over the host's limit (2 GiB).
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct FileInputTooLarge {
    /// The limit, in bytes.
    pub max: u64,
}

impl Details for FileInputTooLarge {
    const CODE: &'static str = "FILE_INPUT_TOO_LARGE";
}

/// `FILE_OUTPUT_INVALID` (8L Decision 6): an export's output in `out/` that the host refuses
/// after the plugin exited; nothing of the export is placed.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct FileOutputInvalid {
    /// The output's name as the plugin declared it (a plain name, never a server path), or
    /// `#<index>` (its 0-based place in the answer's `files`) when the name fails the grammar
    /// (reason `name`): such a name is never echoed.
    pub file: String,
    /// Why (Tasks 2, 6): `name` (not `[A-Za-z0-9._-]{1,128}`), `extension` (no declared
    /// `produces` type has it), `missing` (declared but not in `out/`), `link` (a link at any
    /// component, `fin-shm` rule 1), `notRegular` (not a regular file), `linked` (more than one
    /// link), `size` (not the declared bytes), `undeclared` (in `out/` but not declared; a name
    /// that is not plain is `#out`), `changed` (its bytes changed while it was placed), `tooMany` (over 16 files), `tooLarge` (over 1 GiB
    /// together), `duplicate` (declared twice).
    pub reason: String,
    /// Relayed when a job ends with this code (its id, the asset it stood on, the fix).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub job: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub asset: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fix: Option<String>,
}

impl Details for FileOutputInvalid {
    const CODE: &'static str = "FILE_OUTPUT_INVALID";
}
