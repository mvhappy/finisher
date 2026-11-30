//! The `fileCommands` contribution (fc §3.11; plan 8L Decisions 1–2): a command that brings a
//! file into a project (`import`), writes interchange files out of one (`export`), or sends a
//! finished export through brokered egress (`publish`), run as a cold `plugin.file` job with the
//! file in its `in/` or `out/`. Checked by `validate` (names, directions, media types from the
//! host's table [`crate::media_types`], timeouts, args, permissions); consumable once the host
//! announces `kind:fileCommands` (plan 8L Task 7).

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::schema_subset::SchemaSubset;

/// The most media types one `accepts` or `produces` lists.
pub const MAX_MEDIA_TYPES: usize = 16;
/// The longest a file command's job may run, in seconds (an hour).
pub const MAX_FILE_COMMAND_TIMEOUT_S: u16 = 3_600;
/// A file command's timeout when `timeoutS` is absent, in seconds.
pub const DEFAULT_FILE_COMMAND_TIMEOUT_S: u16 = 600;

/// Which way the file goes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub enum FileDirection {
    /// A chosen file is placed in `in/`; the plugin returns a transaction, committed as a
    /// command's is. Needs `project:read` and `project:write`; lists `accepts`.
    Import,
    /// The plugin reads a snapshot and writes files to `out/`, placed under the shared exports
    /// folder. Needs `project:read`; lists `produces`.
    Export,
    /// A finished export is placed in `in/` and the plugin sends it through brokered egress;
    /// for an agent it always asks. Needs `net`; lists `accepts`.
    Publish,
}

/// One file command, run as `plugin:<id>/<name>` in the namespace of the plugin's `commands`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct FileCommandContribution {
    /// `[a-z0-9][a-z0-9-]{0,63}`, unique in the plugin among file commands and the names and
    /// aliases of its `commands`.
    pub name: String,
    /// A message key in the `en` catalogue.
    pub title: String,
    pub direction: FileDirection,
    /// The input's media types (`import`, `publish`: at least one, at most 16, each once, from the
    /// host's table); refused for `export`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub accepts: Option<Vec<String>>,
    /// The outputs' media types (`export`: at least one, at most 16, each once, from the host's
    /// table); refused for `import` and `publish`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub produces: Option<Vec<String>>,
    // The arguments' schema, in the subset of 8B Decision 13, as a command's (a plain comment: a
    // doc comment beside a `$ref` makes the generated TypeScript repeat the type).
    pub args: SchemaSubset,
    /// Seconds, 1 to 3,600; 600 when absent.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub timeout_s: Option<u16>,
}

impl FileCommandContribution {
    /// The job's timeout in seconds: `timeoutS`, or [`DEFAULT_FILE_COMMAND_TIMEOUT_S`].
    pub fn timeout(&self) -> u16 {
        self.timeout_s.unwrap_or(DEFAULT_FILE_COMMAND_TIMEOUT_S)
    }
}
