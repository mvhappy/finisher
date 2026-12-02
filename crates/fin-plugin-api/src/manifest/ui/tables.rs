//! The closed UI tables as data (plan 8K Global Constraints): fin-store's `export_schema` writes
//! [`export`] into the schema export as its root `x-ui`, and `scripts/registries/ui-tables.mjs`
//! mirrors it into `@finisher/contracts` (`generated/ui-tables.ts`), so the TypeScript twins
//! never copy a table by hand.

use std::collections::BTreeMap;

use schemars::JsonSchema;
use serde::Serialize;

use super::chords::{
    CHORD_KEYS, CHORD_MODIFIERS, PANEL_ESCAPE_CHORD, RESERVED_CHORDS, TRUST_ACTIONS,
};
use super::context::{CONTEXT_ID_PATHS, CONTEXT_PATHS, LIVE_SOURCES};
use super::expr::{ExprOp, MAX_EXPR_DEPTH, MAX_EXPR_NODES};
use super::handles::HANDLE_SHAPES;
use super::keys::{MENU_LOCATIONS, TOOLBAR_ZONES};
use super::marks::{CLIP_AS, CLIP_MARKS_MAX, LANE_MARKS_MAX, MARK_SHAPES};
use super::spaces::{GESTURE_OPTIONS, GESTURES, Space};
use super::themes::ThemeBase;
use super::tokens::{LOCKED_TOKENS, LockedToken, TOKEN_ROLES, TokenRole, TokenValue, base_tokens};
use super::vocab::{ELEMENTS, FIELD_KINDS, LIVE_ELEMENTS, RESERVED_ELEMENTS};
use super::zones::DockZone;
use crate::icons::HOST_ICONS;
use crate::manifest::COMMAND_CATEGORIES;

/// The export's version: bumped from 1 to 2 for the additive 8K Task 3 + Task 5 fields; a mirror
/// expecting another version fails to generate.
pub const UI_TABLES_VERSION: u32 = 2;

/// The expression form's table.
#[derive(Debug, Clone, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct UiExprTable {
    pub ops: Vec<ExprOp>,
    pub max_nodes: usize,
    pub max_depth: usize,
}

/// Complete base token maps for the built-in dark and light themes (never holding locked tokens).
#[derive(Debug, Clone, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct BaseThemesTable {
    pub dark: BTreeMap<String, TokenValue>,
    pub light: BTreeMap<String, TokenValue>,
}

/// A coordinate space and where it is drawn (fc §5.12).
#[derive(Debug, Clone, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct UiSpaceRow {
    pub name: String,
    /// `preview` or `timeline`.
    pub on: String,
}

/// The closed tables of declarative surfaces, themes, dock zones, gestures, overlays, menus,
/// chords, and icons.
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
    pub theme_tokens: Vec<TokenRole>,
    pub locked_tokens: Vec<LockedToken>,
    pub dock_zones: Vec<DockZone>,
    pub base_themes: BaseThemesTable,
    pub command_categories: Vec<String>,
    pub icons: Vec<String>,
    pub menu_locations: Vec<String>,
    pub toolbar_zones: Vec<String>,
    pub chord_modifiers: Vec<String>,
    pub chord_keys: Vec<String>,
    pub reserved_chords: Vec<String>,
    pub panel_escape_chord: String,
    pub trust_actions: Vec<String>,
    pub spaces: Vec<UiSpaceRow>,
    pub gestures: Vec<String>,
    pub gesture_options: Vec<String>,
    pub handle_shapes: Vec<String>,
    pub mark_shapes: Vec<String>,
    pub clip_as: Vec<String>,
    pub clip_marks_max: u32,
    pub lane_marks_max: u32,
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
        theme_tokens: TOKEN_ROLES.to_vec(),
        locked_tokens: LOCKED_TOKENS.to_vec(),
        dock_zones: DockZone::ALL.to_vec(),
        base_themes: BaseThemesTable {
            dark: base_tokens(ThemeBase::Dark),
            light: base_tokens(ThemeBase::Light),
        },
        command_categories: own(COMMAND_CATEGORIES),
        icons: own(HOST_ICONS),
        menu_locations: own(MENU_LOCATIONS),
        toolbar_zones: own(TOOLBAR_ZONES),
        chord_modifiers: own(CHORD_MODIFIERS),
        chord_keys: own(CHORD_KEYS),
        reserved_chords: own(RESERVED_CHORDS),
        panel_escape_chord: PANEL_ESCAPE_CHORD.to_string(),
        trust_actions: own(TRUST_ACTIONS),
        spaces: Space::ALL
            .iter()
            .map(|s| UiSpaceRow {
                name: s.as_str().into(),
                on: match s.on() {
                    super::spaces::On::Preview => "preview".into(),
                    super::spaces::On::Timeline => "timeline".into(),
                },
            })
            .collect(),
        gestures: own(GESTURES),
        gesture_options: own(GESTURE_OPTIONS),
        handle_shapes: own(HANDLE_SHAPES),
        mark_shapes: own(MARK_SHAPES),
        clip_as: own(CLIP_AS),
        clip_marks_max: CLIP_MARKS_MAX,
        lane_marks_max: LANE_MARKS_MAX,
    }
}
