//! `contributes.ui` (first-class spec §3.13, §5; plan 8K Decision 1): one optional member per
//! surface key, each its own contribution kind `ui.<surface>`, with unknown keys refused
//! (`PLUGIN_MANIFEST_INVALID {path: /contributes/ui/<key>, reason: schema}`). The two sub-kinds
//! sit inside their parent's key: `overlays.clip` is kind `ui.overlays.clip` beside
//! `ui.overlays`' `timeline` and `preview`, and `surfaces.cards` is kind `ui.surfaces.cards`
//! beside `ui.surfaces`' `statusItems`, `badges`, `toasts` and `panes`. A member that is present,
//! even empty, contributes its kind (as `hooks`); an `overlays` or `surfaces` naming no target
//! contributes nothing (as an empty `ui`).
//!
//! Status items, badges, toasts, panes, inspectors and rail items are typed ([`surfaces`], over
//! the closed vocabulary of [`vocab`], host context of [`context`] and the expression form of
//! [`expr`]; plan 8K Task 2), and so are handles, tools and overlays ([`handles`], [`tools`],
//! [`overlays`], over the coordinate spaces of [`spaces`] and the mark shapes of [`marks`]; plan
//! 8K Task 3), themes, layouts, menus and keys (Tasks 4–5), and editors, cards and panels
//! ([`editors`], [`cards`], [`panels`]; Task 6, panels still unconsumed).

pub mod cards;
pub mod chords;
pub mod context;
pub mod editors;
pub mod expr;
pub mod handles;
pub mod keys;
pub mod marks;
pub mod overlays;
pub mod panels;
pub mod selection;
pub mod served;
pub mod spaces;
pub mod state;
pub mod surfaces;
pub mod tables;
pub mod themes;
pub mod tokens;
pub mod tools;
pub mod vocab;
pub mod zones;

use std::collections::BTreeSet;

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::contribution::ContributionKind;
pub use cards::Card;
pub use editors::Editor;
pub use handles::{Handle, HandleShape};
pub use keys::{Keybinding, Keymap, MenuEntry};
pub use overlays::{ClipOverlay, Overlay};
pub use panels::Panel;
pub use surfaces::{
    Badge, BadgeTarget, Inspector, InspectorEntry, Pane, RailBrowser, RailItem, RailTarget,
    StatusItem, Toast, ToastLevel,
};
pub use themes::{ThemeBase, ThemeContribution};
pub use tokens::{LockedCategory, LockedToken, TokenCategory, TokenKind, TokenRole, TokenValue};
pub use tools::{Draft, PickTarget, Tool, ToolCommit};
pub use zones::{DensitySize, DockAssignment, DockZone, LayoutContribution};

/// The keys of `contributes.ui`.
pub const UI_KEYS: &[&str] = &[
    "surfaces",
    "inspectors",
    "overlays",
    "railItems",
    "menus",
    "keybindings",
    "keymaps",
    "themes",
    "layouts",
    "panels",
    "handles",
    "tools",
    "editors",
];

/// The keys of `contributes.ui.surfaces`.
pub const UI_SURFACE_KEYS: &[&str] = &["statusItems", "badges", "toasts", "panes", "cards"];

/// The keys of `contributes.ui.overlays`.
pub const UI_OVERLAY_KEYS: &[&str] = &["timeline", "preview", "clip"];

/// What a member set to `null` fails with: a member is absent or a value, never `null` (read as
/// absent, it would contribute no kind and skip every check).
pub const NULL_MEMBER: &str = "null is not a UI contribution (leave the key out)";

/// A member that, when present, is a value: `Some` of it; `null` is [`NULL_MEMBER`].
pub(crate) fn not_null<'de, D: serde::Deserializer<'de>, T: Deserialize<'de>>(
    d: D,
) -> Result<Option<T>, D::Error> {
    Option::<T>::deserialize(d)?
        .map(Some)
        .ok_or_else(|| serde::de::Error::custom(NULL_MEMBER))
}

/// `contributes.ui`: the UI contributions by surface.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct UiContributions {
    /// Status items, badges, toasts and panes (kind `ui.surfaces`), and conversation cards
    /// (kind `ui.surfaces.cards`).
    #[serde(
        default,
        deserialize_with = "not_null",
        skip_serializing_if = "Option::is_none"
    )]
    #[schemars(with = "UiSurfaces")]
    pub surfaces: Option<UiSurfaces>,
    /// Kind `ui.inspectors`.
    #[serde(
        default,
        deserialize_with = "not_null",
        skip_serializing_if = "Option::is_none"
    )]
    #[schemars(with = "Vec<Inspector>")]
    pub inspectors: Option<Vec<Inspector>>,
    /// Timeline and preview overlays (kind `ui.overlays`), and clip overlays (kind
    /// `ui.overlays.clip`).
    #[serde(
        default,
        deserialize_with = "not_null",
        skip_serializing_if = "Option::is_none"
    )]
    #[schemars(with = "UiOverlays")]
    pub overlays: Option<UiOverlays>,
    /// Kind `ui.railItems`.
    #[serde(
        default,
        deserialize_with = "not_null",
        skip_serializing_if = "Option::is_none"
    )]
    #[schemars(with = "Vec<RailItem>")]
    pub rail_items: Option<Vec<RailItem>>,
    /// Kind `ui.menus`.
    #[serde(
        default,
        deserialize_with = "not_null",
        skip_serializing_if = "Option::is_none"
    )]
    #[schemars(with = "Vec<MenuEntry>")]
    pub menus: Option<Vec<MenuEntry>>,
    /// Kind `ui.keybindings`.
    #[serde(
        default,
        deserialize_with = "not_null",
        skip_serializing_if = "Option::is_none"
    )]
    #[schemars(with = "Vec<Keybinding>")]
    pub keybindings: Option<Vec<Keybinding>>,
    /// Kind `ui.keymaps`.
    #[serde(
        default,
        deserialize_with = "not_null",
        skip_serializing_if = "Option::is_none"
    )]
    #[schemars(with = "Vec<Keymap>")]
    pub keymaps: Option<Vec<Keymap>>,
    /// Kind `ui.themes`.
    #[serde(
        default,
        deserialize_with = "not_null",
        skip_serializing_if = "Option::is_none"
    )]
    #[schemars(with = "Vec<ThemeContribution>")]
    pub themes: Option<Vec<ThemeContribution>>,
    /// Kind `ui.layouts`.
    #[serde(
        default,
        deserialize_with = "not_null",
        skip_serializing_if = "Option::is_none"
    )]
    #[schemars(with = "Vec<LayoutContribution>")]
    pub layouts: Option<Vec<LayoutContribution>>,
    /// Kind `ui.panels`.
    #[serde(
        default,
        deserialize_with = "not_null",
        skip_serializing_if = "Option::is_none"
    )]
    #[schemars(with = "Vec<Panel>")]
    pub panels: Option<Vec<Panel>>,
    /// Kind `ui.handles`.
    #[serde(
        default,
        deserialize_with = "not_null",
        skip_serializing_if = "Option::is_none"
    )]
    #[schemars(with = "Vec<Handle>")]
    pub handles: Option<Vec<Handle>>,
    /// Kind `ui.tools`.
    #[serde(
        default,
        deserialize_with = "not_null",
        skip_serializing_if = "Option::is_none"
    )]
    #[schemars(with = "Vec<Tool>")]
    pub tools: Option<Vec<Tool>>,
    /// Kind `ui.editors`.
    #[serde(
        default,
        deserialize_with = "not_null",
        skip_serializing_if = "Option::is_none"
    )]
    #[schemars(with = "Vec<Editor>")]
    pub editors: Option<Vec<Editor>>,
}

/// `contributes.ui.surfaces`: status items, badges, toasts and panes (kind `ui.surfaces`), and
/// conversation cards (`cards`, kind `ui.surfaces.cards`).
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct UiSurfaces {
    #[serde(
        default,
        deserialize_with = "not_null",
        skip_serializing_if = "Option::is_none"
    )]
    #[schemars(with = "Vec<StatusItem>")]
    pub status_items: Option<Vec<StatusItem>>,
    #[serde(
        default,
        deserialize_with = "not_null",
        skip_serializing_if = "Option::is_none"
    )]
    #[schemars(with = "Vec<Badge>")]
    pub badges: Option<Vec<Badge>>,
    #[serde(
        default,
        deserialize_with = "not_null",
        skip_serializing_if = "Option::is_none"
    )]
    #[schemars(with = "Vec<Toast>")]
    pub toasts: Option<Vec<Toast>>,
    #[serde(
        default,
        deserialize_with = "not_null",
        skip_serializing_if = "Option::is_none"
    )]
    #[schemars(with = "Vec<Pane>")]
    pub panes: Option<Vec<Pane>>,
    /// Kind `ui.surfaces.cards`.
    #[serde(
        default,
        deserialize_with = "not_null",
        skip_serializing_if = "Option::is_none"
    )]
    #[schemars(with = "Vec<Card>")]
    pub cards: Option<Vec<Card>>,
}

/// `contributes.ui.overlays`: timeline and preview overlays (kind `ui.overlays`), and clip
/// overlays (`clip`, kind `ui.overlays.clip`).
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct UiOverlays {
    #[serde(
        default,
        deserialize_with = "not_null",
        skip_serializing_if = "Option::is_none"
    )]
    #[schemars(with = "Vec<Overlay>")]
    pub timeline: Option<Vec<Overlay>>,
    #[serde(
        default,
        deserialize_with = "not_null",
        skip_serializing_if = "Option::is_none"
    )]
    #[schemars(with = "Vec<Overlay>")]
    pub preview: Option<Vec<Overlay>>,
    /// Kind `ui.overlays.clip`.
    #[serde(
        default,
        deserialize_with = "not_null",
        skip_serializing_if = "Option::is_none"
    )]
    #[schemars(with = "Vec<ClipOverlay>")]
    pub clip: Option<Vec<ClipOverlay>>,
}

impl UiContributions {
    /// The kinds present, in [`ContributionKind::ALL`]'s order.
    pub fn kinds(&self) -> Vec<ContributionKind> {
        use ContributionKind as K;
        let mut set = BTreeSet::new();
        let mut add = |present: bool, k: K| {
            if present {
                set.insert(k);
            }
        };
        if let Some(s) = &self.surfaces {
            add(
                s.status_items.is_some()
                    || s.badges.is_some()
                    || s.toasts.is_some()
                    || s.panes.is_some(),
                K::UiSurfaces,
            );
            add(s.cards.is_some(), K::UiSurfacesCards);
        }
        if let Some(o) = &self.overlays {
            add(o.timeline.is_some() || o.preview.is_some(), K::UiOverlays);
            add(o.clip.is_some(), K::UiOverlaysClip);
        }
        add(self.inspectors.is_some(), K::UiInspectors);
        add(self.rail_items.is_some(), K::UiRailItems);
        add(self.menus.is_some(), K::UiMenus);
        add(self.keybindings.is_some(), K::UiKeybindings);
        add(self.keymaps.is_some(), K::UiKeymaps);
        add(self.themes.is_some(), K::UiThemes);
        add(self.layouts.is_some(), K::UiLayouts);
        add(self.panels.is_some(), K::UiPanels);
        add(self.handles.is_some(), K::UiHandles);
        add(self.tools.is_some(), K::UiTools);
        add(self.editors.is_some(), K::UiEditors);
        K::ALL.into_iter().filter(|k| set.contains(k)).collect()
    }
}

/// The JSON pointer of the first key of `ui` (a manifest's `contributes.ui`) that
/// [`UiContributions`] does not have: `/contributes/ui/<key>`, or one level down for
/// `overlays` and `surfaces`. `None` when every key is known (or `ui` is not an object).
pub fn unknown_key(ui: &Value) -> Option<String> {
    first_key(ui, |known, _| !known)
}

/// The JSON pointer of the first member of `ui` set to `null` (refused, [`NULL_MEMBER`]), at
/// either level.
pub fn null_member(ui: &Value) -> Option<String> {
    first_key(ui, |known, v| known && v.is_null())
}

/// The first `(key, value)` of `ui` or of its `overlays` and `surfaces` that `hit(known, value)`
/// picks, as a pointer.
fn first_key(ui: &Value, hit: impl Fn(bool, &Value) -> bool) -> Option<String> {
    let ui = ui.as_object()?;
    let esc = |k: &str| k.replace('~', "~0").replace('/', "~1");
    for (key, value) in ui {
        if hit(UI_KEYS.contains(&key.as_str()), value) {
            return Some(format!("/contributes/ui/{}", esc(key)));
        }
        let inner = match key.as_str() {
            "surfaces" => UI_SURFACE_KEYS,
            "overlays" => UI_OVERLAY_KEYS,
            _ => continue,
        };
        if let Some(sub) = value.as_object().and_then(|o| {
            o.iter()
                .find(|(k, v)| hit(inner.contains(&k.as_str()), v))
                .map(|(k, _)| k)
        }) {
            return Some(format!("/contributes/ui/{key}/{}", esc(sub)));
        }
    }
    None
}
