//! `ui.editors` (first-class spec §5.14; plan 8K Task 6).
//!
//! An [`Editor`] is offered when the selection matches its `for` (`slot:<qualified slot>`,
//! `item:<kind>` or `artifact:<kind>`; `asset:<kind>` is reserved, fc §5.17) and shows its
//! bound document in one of the plugin's panes or panels (`surface`), in `zones`. It writes, if
//! at all, by `doc.edit`: an ordinary path-level `slot.set` on the plugin's own slot, so it never
//! breaches U7; an `artifact:` editor has no write path.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use super::zones::DockZone;

/// One editor.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
#[schemars(rename = "UiEditor")]
pub struct Editor {
    /// A surface id, unique among the plugin's surfaces.
    pub id: String,
    /// A message key.
    pub title: String,
    /// `slot:<qualified slot>`, `item:<kind>` or `artifact:<kind>`.
    #[serde(rename = "for")]
    pub target: String,
    /// The id of one of the plugin's panes or panels.
    pub surface: String,
    /// The dock zones it may occupy, at least one.
    pub zones: Vec<DockZone>,
}
