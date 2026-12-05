//! A pack LUT (fc §3.3, judge ruling 11): a `.cube` file, parsed at validation through
//! `ContentChecks::lut_cube`, and copied into a project as a `lut` asset when used.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

/// A `luts` entry.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct LutContribution {
    /// `[a-z0-9][a-z0-9-]{0,63}`, unique in the pack.
    pub name: String,
    /// The package path of the `.cube` file.
    pub file: String,
}
