//! `ui.surfaces.cards` (first-class spec §5.15; plan 8K Task 6): a declarative surface the
//! conversation renders under its command's transaction card, bound to the command's result,
//! whose type is the card's `state` schema. Its buttons run the plugin's own commands as the
//! person (U7 reaches each); the model sees the command's `data`, never the card.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use super::vocab::Element;
use crate::schema_subset::SchemaSubset;

/// One conversation card (`ui.surfaces.cards`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
#[schemars(rename = "UiCard")]
pub struct Card {
    /// The plugin's own command whose result the card renders, by name.
    #[serde(rename = "for")]
    pub command: String,
    /// The tree, in the closed vocabulary; `{state}` bindings read the command's result.
    pub tree: Vec<Element>,
    // The command result's type, in the argument schema subset (a plain comment: a doc comment
    // beside a `$ref` makes the generated TypeScript repeat the type).
    pub state: SchemaSubset,
}
