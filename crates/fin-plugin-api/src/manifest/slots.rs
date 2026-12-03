//! The `slots` contribution (first-class spec §3.7; plan 8H Task 11): a typed value a plugin
//! keeps on a target of a project (the project, a timeline, a track, an item or an asset), named
//! `@<publisher>/<name>:<slot>`. The manifest declares its target kind, the schema of the value
//! (the argument subset, checked as a command's) and a byte cap; `validate` checks the
//! declarations and UI bindings to the plugin's own slots read them. Consumable once the host
//! announces `kind:slots` (plan 8H Task 13, which adds `slot.set` and `slot.remove`).

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use super::PluginId;
use crate::schema_subset::SchemaSubset;

/// The most bytes one slot value may be capped at.
pub const MAX_SLOT_BYTES: u32 = 16_384;

/// What a slot's value hangs on.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, JsonSchema,
)]
#[serde(rename_all = "camelCase")]
pub enum SlotOn {
    Project,
    Timeline,
    Track,
    Item,
    Asset,
}

/// One slot a plugin declares: its own typed value on a project, timeline, track, item or asset,
/// written only by the plugin (`slot.set`) and read by anyone who can read the project.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct SlotContribution {
    /// `[a-z][A-Za-z0-9]{0,63}`, unique in the plugin; its identity is `@<publisher>/<name>:<slot>`.
    #[schemars(regex(pattern = r"^[a-z][A-Za-z0-9]{0,63}$"))]
    pub name: String,
    /// The kind of target the value hangs on.
    pub on: SlotOn,
    // The value's schema, in the argument subset (a plain comment: a doc comment beside a
    // `$ref` makes the generated TypeScript repeat the type). The top is an object.
    pub schema: SchemaSubset,
    /// The most bytes of the serialised value, 1 to 16384.
    #[schemars(range(min = 1, max = MAX_SLOT_BYTES))]
    pub max_bytes: u32,
}

impl SlotContribution {
    /// The slot's identity, `@<publisher>/<name>:<slot>`.
    pub fn qualified(&self, plugin: &PluginId) -> String {
        format!("{plugin}:{}", self.name)
    }
}
