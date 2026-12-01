//! The closed UI tables as data (plan 8K Global Constraints): fin-store's `export_schema` writes
//! [`export`] into the schema export as its root `x-ui`, and `scripts/registries/ui-tables.mjs`
//! mirrors it into `@finisher/contracts` (`generated/ui-tables.ts`), so the TypeScript twins
//! never copy a table by hand.

use schemars::JsonSchema;
use serde::Serialize;

use super::chords::{
    CHORD_KEYS, CHORD_MODIFIERS, PANEL_ESCAPE_CHORD, RESERVED_CHORDS, TRUST_ACTIONS,
};
use super::context::{CONTEXT_ID_PATHS, CONTEXT_PATHS, LIVE_SOURCES};
use super::expr::{ExprOp, MAX_EXPR_DEPTH, MAX_EXPR_NODES};
use super::keys::{MENU_LOCATIONS, TOOLBAR_ZONES};
use super::vocab::{ELEMENTS, FIELD_KINDS, LIVE_ELEMENTS, RESERVED_ELEMENTS};
use crate::icons::HOST_ICONS;
use crate::manifest::COMMAND_CATEGORIES;

/// The export's version: a mirror of another shape fails to generate.
pub const UI_TABLES_VERSION: u32 = 1;

/// The expression form's table.
#[derive(Debug, Clone, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct UiExprTable {
    pub ops: Vec<ExprOp>,
    pub max_nodes: usize,
    pub max_depth: usize,
}

/// The closed tables of declarative surfaces, menus, chords, and icons.
#[derive(Debug, Clone, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct UiTables {
    pub version: u32,
    pub expr: UiExprTable,
    pub context_paths: Vec<String>,
    pub context_id_paths: Vec<String>,
    pub live_sources: Vec<String>,
    pub elements: Vec<String>,
    pub reserved_elements: Vec<String>,
    pub live_elements: Vec<String>,
    pub field_kinds: Vec<String>,
    pub command_categories: Vec<String>,
    pub icons: Vec<String>,
    pub menu_locations: Vec<String>,
    pub toolbar_zones: Vec<String>,
    pub chord_modifiers: Vec<String>,
    pub chord_keys: Vec<String>,
    pub reserved_chords: Vec<String>,
    pub panel_escape_chord: String,
    pub trust_actions: Vec<String>,
}

/// The tables, in their own order.
pub fn export() -> UiTables {
    let own = |t: &[&str]| t.iter().map(|s| s.to_string()).collect();
    UiTables {
        version: UI_TABLES_VERSION,
        expr: UiExprTable {
            ops: ExprOp::ALL.to_vec(),
            max_nodes: MAX_EXPR_NODES,
            max_depth: MAX_EXPR_DEPTH,
        },
        context_paths: own(CONTEXT_PATHS),
        context_id_paths: own(CONTEXT_ID_PATHS),
        live_sources: own(LIVE_SOURCES),
        elements: own(ELEMENTS),
        reserved_elements: own(RESERVED_ELEMENTS),
        live_elements: own(LIVE_ELEMENTS),
        field_kinds: own(FIELD_KINDS),
        command_categories: own(COMMAND_CATEGORIES),
        icons: own(HOST_ICONS),
        menu_locations: own(MENU_LOCATIONS),
        toolbar_zones: own(TOOLBAR_ZONES),
        chord_modifiers: own(CHORD_MODIFIERS),
        chord_keys: own(CHORD_KEYS),
        reserved_chords: own(RESERVED_CHORDS),
        panel_escape_chord: PANEL_ESCAPE_CHORD.to_string(),
        trust_actions: own(TRUST_ACTIONS),
    }
}
