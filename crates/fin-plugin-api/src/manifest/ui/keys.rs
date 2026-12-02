//! `ui.menus`, `ui.keybindings`, and `ui.keymaps` (first-class spec §3.8, §5.5; plan 8K Task 5).
//!
//! - A [`MenuEntry`] places one of the plugin's own commands or a shell action in the palette, a
//!   context menu, or a toolbar zone; `args` bind id-only host-context paths to command arguments;
//!   entries carry no label, title, or icon override (`deny_unknown_fields`).
//! - A [`Keybinding`] proposes a chord for a command or shell action (free chords only; no label).
//! - A [`Keymap`] is a named, complete or partial set of [`Keybinding`]s selectable via `ui.keymap`
//!   (may rebind taken chords, never reserved chords; may reference another plugin's command by
//!   qualified id `plugin:<id>/<name>`).

use std::collections::BTreeMap;

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use super::expr::Expr;
use super::vocab::Bind;

/// The fixed menu locations (fc §5.5), beside `toolbar:<zone>` ([`TOOLBAR_ZONES`]).
pub const MENU_LOCATIONS: &[&str] = &[
    "palette",
    "context:item",
    "context:asset",
    "context:track",
    "context:timeline",
    "context:branch",
];

/// The closed toolbar zones for `toolbar:<zone>` menu placements (seeded, preview).
pub const TOOLBAR_ZONES: &[&str] = &["main", "timeline", "preview", "inspector", "transport"];

/// Maximum number of `ui.keymaps` entries per manifest (fc §6.4 per-kind contribution cap).
pub const MAX_KEYMAPS: usize = 256;

/// Maximum `extends` inheritance chain depth within a manifest's `ui.keymaps` (fc §6.4).
pub const MAX_KEYMAP_EXTENDS_DEPTH: usize = 16;

/// Whether `w` is a valid `ui.menus[].where` location.
pub fn is_menu_where(w: &str) -> bool {
    MENU_LOCATIONS.contains(&w)
        || w.strip_prefix("toolbar:")
            .is_some_and(|z| TOOLBAR_ZONES.contains(&z))
}

/// One entry in `contributes.ui.menus` (fc §5.5): places one of the pack's own commands or a
/// shell action, with no label, title, or icon override.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct MenuEntry {
    /// One of the plugin's own commands (bare name or `plugin:<own-id>/<name>`). Exactly one of
    /// `command` and `action`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub command: Option<String>,
    /// A shell action id (`timeline.clip.split`, `transport.play`), never a trust action.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub action: Option<String>,
    /// Where the entry appears: `palette`, `context:<target>`, or `toolbar:<zone>`.
    #[serde(rename = "where")]
    pub location: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub when: Option<Expr>,
    /// Optional visual group name (`[a-z0-9][a-z0-9-]{0,63}`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub group: Option<String>,
    /// Optional sort order within the group.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub order: Option<i32>,
    /// Host-context bindings for command arguments, ids only (valid only with `command`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub args: Option<BTreeMap<String, Bind>>,
}

/// One keybinding in `contributes.ui.keybindings` or inside a `Keymap` (fc §5.5): carries no
/// label, title, or icon (`deny_unknown_fields`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Keybinding {
    /// Platform-neutral chord (`mod+shift+k`, `space`).
    pub chord: String,
    /// Target command (bare own command or `plugin:<id>/<name>`). Exactly one of `command` and
    /// `action`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub command: Option<String>,
    /// Shell action id (never a trust action).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub action: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub when: Option<Expr>,
}

/// A named, complete or partial keymap selectable through `ui.keymap` (fc §5.5).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Keymap {
    /// `[a-z0-9][a-z0-9-]{0,63}`, unique among the pack's keymaps.
    pub name: String,
    /// A message key in the `en` catalogue for the keymap's display name.
    pub title: String,
    /// Optional base keymap reference (`default` or `@publisher/pack:name`) for partial keymaps.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub extends: Option<String>,
    /// The keymap's bindings (may rebind taken chords, never reserved ones).
    pub bindings: Vec<Keybinding>,
}
