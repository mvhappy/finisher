//! The cli feature's error codes (#323): seeded from the old exit tables, with the comments
//! they stood under there; details `Open` until typed (errors plan Task 4).

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::Class::*;
use crate::{Details, Entry};

const F: &str = "cli";

pub const CODES: &[Entry] = &[
    Entry::open(F, "CONSOLE_NEEDS_TTY", Denied),
    Entry::open(F, "CONFIRMATION_REQUIRED", Denied),
    Entry::open(F, "USAGE", Usage),
    Entry::open(F, "WAIT_TIMEOUT", Unavailable),
    Entry::open(F, "GUIDE_TOPIC_UNKNOWN", Validation),
    Entry::typed::<CommandRetired>(F, Usage),
    // Raised before the catalogue knew them (#100, #669): rows at the class they had, `internal`
    // (exit 6), details `Open`; another class is a listed break (D39).
    Entry::open(F, "PROTOCOL_ERROR", Internal),
];

/// `COMMAND_RETIRED` (arch D54, #325): a retired command alias, on the command line, in a
/// `batch` line or in an `apply` edit (there inside `APPLY_INVALID`), or a retired alias of a
/// plugin command in `plugin.command.run` (#727; `command` and `use` its full
/// `plugin:<id>/<command>` names).
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct CommandRetired {
    /// The retired alias as written.
    pub command: String,
    /// The command's current name.
    #[serde(rename = "use")]
    pub use_name: String,
    /// The `batch` line that named it (1-based). In `apply` the error sits inside
    /// `APPLY_INVALID` as `{command, use}`, the edit at `APPLY_INVALID.details.index`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub line: Option<u64>,
}

impl Details for CommandRetired {
    const CODE: &'static str = "COMMAND_RETIRED";
}
