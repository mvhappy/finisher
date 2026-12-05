//! The handbook's rows (P0 Task 6; first-class spec §2.4 gate 4): one row per [`HOST_FEATURES`]
//! entry, in table order, with the text read from the Rust types and never written twice. A
//! consumed kind's summary is the doc comment of its contribution item type, a served method's
//! the doc comment of its params type and of its [`HostMethod`] variant (both through
//! `schemars`' `description`), and a field, model or wire row's the sentence beside its constant
//! ([`feature_summary`]). [`render_markdown`] writes the one generated page
//! (`docs/plugins/host-features.md`, by `pnpm regen`); `scripts/check-handbook.mjs` re-renders it
//! and compares. Pure: no I/O.

use schemars::JsonSchema;
use serde_json::Value;

use crate::contribution::ContributionKind;
use crate::definitions::{RoleDefinition, SavedPrompt, Skill};
use crate::features::{Feature, FeatureId, HOST_FEATURES, PENDING_FEATURES, feature_summary};
use crate::manifest::ui::{
    Card, ClipOverlay, Editor, Handle, Inspector, Keybinding, Keymap, LayoutContribution,
    MenuEntry, Panel, RailItem, ThemeContribution, Tool,
};
use crate::manifest::{
    AnalyzerContribution, CaptionStyleContribution, CodecBackendContribution, CommandContribution,
    FileCommandContribution, FontCatalogContribution, FormatTemplateContribution, HookContribution,
    SlotContribution, UiOverlays, UiSurfaces,
};
use crate::protocol::HostMethod;
use crate::protocol::calls::{Log, NetFetch, NetRead, ProjectSnapshot, ProjectView};
use crate::protocol::calls_analysis::{AnalysisFind, AnalysisGet, JobSubmit, MediaPcm};

/// One handbook row.
#[derive(Debug, Clone, PartialEq)]
pub struct HandbookRow {
    /// The feature id (`kind:commands`).
    pub feature: FeatureId,
    /// Its area (`kind`, `field`, `call`, `model`, `wire`).
    pub area: String,
    /// Its name, the part after the area.
    pub name: String,
    /// What it is, in one paragraph; empty when nothing documents it.
    pub summary: String,
    /// The line a manifest adds to use it: `"requires": ["kind:commands"]`.
    pub requires_line: String,
    /// The batch that will serve it, for a feature typed but not yet served
    /// ([`PENDING_FEATURES`]); `None` for a feature this host has.
    pub reserved: Option<String>,
    /// The JSON schema of the item type (a kind) or the params type (a method).
    pub schema: Option<Value>,
}

fn schema_of<T: JsonSchema>() -> Value {
    serde_json::to_value(schemars::schema_for!(T)).unwrap_or(Value::Null)
}

fn kind_schema(k: ContributionKind) -> Option<Value> {
    Some(match k {
        ContributionKind::FontCatalogs => schema_of::<FontCatalogContribution>(),
        ContributionKind::CaptionStyles => schema_of::<CaptionStyleContribution>(),
        ContributionKind::Commands => schema_of::<CommandContribution>(),
        ContributionKind::Hooks => schema_of::<HookContribution>(),
        ContributionKind::FormatTemplates => schema_of::<FormatTemplateContribution>(),
        ContributionKind::Analyzers => schema_of::<AnalyzerContribution>(),
        // The UI kinds (8K): an entry's type, or for `ui.surfaces` and `ui.overlays` the object
        // of their targets.
        ContributionKind::UiSurfaces => schema_of::<UiSurfaces>(),
        ContributionKind::UiInspectors => schema_of::<Inspector>(),
        ContributionKind::UiOverlays => schema_of::<UiOverlays>(),
        ContributionKind::UiRailItems => schema_of::<RailItem>(),
        ContributionKind::UiMenus => schema_of::<MenuEntry>(),
        ContributionKind::UiKeybindings => schema_of::<Keybinding>(),
        ContributionKind::UiKeymaps => schema_of::<Keymap>(),
        ContributionKind::UiThemes => schema_of::<ThemeContribution>(),
        ContributionKind::UiLayouts => schema_of::<LayoutContribution>(),
        ContributionKind::UiHandles => schema_of::<Handle>(),
        ContributionKind::UiTools => schema_of::<Tool>(),
        ContributionKind::UiOverlaysClip => schema_of::<ClipOverlay>(),
        ContributionKind::UiEditors => schema_of::<Editor>(),
        ContributionKind::UiSurfacesCards => schema_of::<Card>(),
        // A `roles` entry is a package path; what it contributes is the role file (8J Task 9).
        ContributionKind::Roles => schema_of::<RoleDefinition>(),
        // A `prompts` entry is a package path; what it contributes is the saved-prompt file (8J Task 10).
        ContributionKind::Prompts => schema_of::<SavedPrompt>(),
        // A `skills` entry is a package path; what it contributes is the skill file (8J Task 11).
        ContributionKind::Skills => schema_of::<Skill>(),
        // 8L Task 7: file commands.
        ContributionKind::FileCommands => schema_of::<FileCommandContribution>(),
        // Typed, not served yet (`PENDING_FEATURES`, 8K Task 17).
        ContributionKind::UiPanels => schema_of::<Panel>(),
        // Typed, not served yet (`PENDING_FEATURES`, 8H Task 13).
        ContributionKind::Slots => schema_of::<SlotContribution>(),
        // Typed, not served yet (`PENDING_FEATURES`, 8H Task 31).
        ContributionKind::CodecBackends => schema_of::<CodecBackendContribution>(),
        _ => return None,
    })
}

fn params_schema(m: HostMethod) -> Value {
    match m {
        HostMethod::ProjectSnapshot => schema_of::<ProjectSnapshot>(),
        HostMethod::ProjectView => schema_of::<ProjectView>(),
        HostMethod::NetFetch => schema_of::<NetFetch>(),
        HostMethod::NetRead => schema_of::<NetRead>(),
        HostMethod::Log => schema_of::<Log>(),
        HostMethod::MediaPcm => schema_of::<MediaPcm>(),
        HostMethod::AnalysisGet => schema_of::<AnalysisGet>(),
        HostMethod::AnalysisFind => schema_of::<AnalysisFind>(),
        HostMethod::JobSubmit => schema_of::<JobSubmit>(),
        HostMethod::UiStateSet => schema_of::<crate::protocol::UiStateSet>(),
        HostMethod::UiNotify => schema_of::<crate::protocol::UiNotify>(),
        HostMethod::UiReveal => schema_of::<crate::protocol::UiReveal>(),
    }
}

/// A doc comment as one line, its rustdoc links (`` [`X`] ``) as plain code.
fn tidy(text: &str) -> String {
    text.replace("[`", "`")
        .replace("`]", "`")
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

fn description(schema: &Value) -> String {
    schema
        .get("description")
        .and_then(Value::as_str)
        .map(tidy)
        .unwrap_or_default()
}

/// The doc comment of `method`'s [`HostMethod`] variant: schemars gives each documented unit
/// variant its own `oneOf` arm with the wire name as `const`.
fn variant_description(method: HostMethod) -> String {
    let all = schema_of::<HostMethod>();
    let arms = all
        .get("oneOf")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    arms.iter()
        .find(|arm| arm.get("const").and_then(Value::as_str) == Some(method.name()))
        .map(description)
        .unwrap_or_default()
}

fn row(feature: Feature, reserved: Option<&str>) -> HandbookRow {
    let id = feature.id();
    let (summary, schema) = match feature {
        Feature::Kind(k) => {
            let schema = kind_schema(k);
            (schema.as_ref().map(description).unwrap_or_default(), schema)
        }
        Feature::Call(m) => {
            let schema = params_schema(m);
            let (params, variant) = (description(&schema), variant_description(m));
            let summary = match (params.is_empty(), variant.is_empty()) {
                (_, true) => params,
                (true, false) => variant,
                (false, false) => format!("{params} Exchange: {variant}"),
            };
            (summary, Some(schema))
        }
        Feature::Field(_) | Feature::Model(_) | Feature::Wire(_) => {
            (feature_summary(feature).map(tidy).unwrap_or_default(), None)
        }
    };
    HandbookRow {
        area: id.area().to_owned(),
        name: id.name().to_owned(),
        requires_line: format!("\"requires\": [\"{id}\"]"),
        feature: id,
        summary,
        reserved: reserved.map(str::to_owned),
        schema,
    }
}

/// The rows of `features` in order, then one row per `pending` feature, marked with its batch.
pub fn rows_for(features: &[Feature], pending: &[(Feature, &str)]) -> Vec<HandbookRow> {
    let have = features.iter().map(|f| row(*f, None));
    let reserved = pending.iter().map(|(f, batch)| row(*f, Some(batch)));
    have.chain(reserved).collect()
}

/// The rows of this host: [`HOST_FEATURES`] in order, then [`PENDING_FEATURES`] as reserved.
pub fn rows() -> Vec<HandbookRow> {
    rows_for(HOST_FEATURES, PENDING_FEATURES)
}

/// The ids of the rows that must carry text and do not: a kind (the doc comment of its item type
/// is empty), a method or a field. A model or wire row may stay bare.
pub fn missing_summaries(rows: &[HandbookRow]) -> Vec<String> {
    rows.iter()
        .filter(|r| {
            matches!(r.area.as_str(), "kind" | "call" | "field") && r.summary.trim().is_empty()
        })
        .map(|r| r.feature.to_string())
        .collect()
}

const GROUPS: &[(&str, &str, &str)] = &[
    (
        "kind",
        "Contribution kinds",
        "What a manifest's `contributes` may hold. Each entry's shape is below.",
    ),
    (
        "field",
        "Fields",
        "Keys and values a later step added to a kind's entries.",
    ),
    (
        "call",
        "Host methods",
        "What a plugin may ask the host, `call {id, method, params}` over the plugin protocol. Each method's params are below.",
    ),
    (
        "model",
        "Model",
        "Project-model ops and members a command's `tx` result may use.",
    ),
    (
        "wire",
        "Wire behaviours",
        "Protocol behaviour no manifest key names.",
    ),
];

fn properties(schema: &Value, call: bool, out: &mut String) {
    let Some(props) = schema.get("properties").and_then(Value::as_object) else {
        return;
    };
    let required: Vec<&str> = schema
        .get("required")
        .and_then(Value::as_array)
        .map(|a| a.iter().filter_map(Value::as_str).collect())
        .unwrap_or_default();
    out.push_str(if call {
        "\nParams:\n\n"
    } else {
        "\nEntry fields:\n\n"
    });
    for (name, prop) in props {
        out.push_str(&format!("- `{name}`"));
        out.push_str(if required.contains(&name.as_str()) {
            " (required)"
        } else {
            " (optional)"
        });
        let text = description(prop);
        if !text.is_empty() {
            out.push_str(&format!(": {text}"));
        }
        out.push('\n');
    }
}

fn section(r: &HandbookRow, with_schema: bool, out: &mut String) {
    out.push_str(&format!("\n### `{}`\n\n", r.feature));
    if r.summary.is_empty() {
        out.push_str("No description.\n");
    } else {
        out.push_str(&r.summary);
        out.push('\n');
    }
    out.push_str(&format!(
        "\nTo rely on it, add `{}` to the manifest.\n",
        r.requires_line
    ));
    if let (true, Some(schema)) = (with_schema, &r.schema) {
        properties(schema, r.area == "call", out);
    }
}

/// The page `docs/plugins/host-features.md`: rows grouped by area in table order, the reserved
/// ones last. Deterministic.
pub fn render_markdown(rows: &[HandbookRow]) -> String {
    let mut out = String::from(
        "<!-- Generated by `pnpm regen` from HOST_FEATURES and the doc comments of the types it names (crates/fin-plugin-api/src/handbook.rs). Do not edit. -->\n\
         # Host features\n\n\
         Every feature this host has, one row per id of `HOST_FEATURES`. A manifest's `requires` lists the ids it relies on; \
         an older host refuses the pack with `PLUGIN_HOST_API` when it lacks one. The kinds and methods the host does not \
         serve yet are listed by hand in fc §3 of the [first-class design](../specs/2026-11-15-plugins-first-class-design.md); the [index](README.md) says why this page exists.\n",
    );
    let mut areas: Vec<&str> = GROUPS.iter().map(|g| g.0).collect();
    for r in rows {
        if !areas.contains(&r.area.as_str()) {
            areas.push(&r.area);
        }
    }
    for area in areas {
        let group: Vec<&HandbookRow> = rows
            .iter()
            .filter(|r| r.area == area && r.reserved.is_none())
            .collect();
        if group.is_empty() {
            continue;
        }
        let (title, intro) = GROUPS
            .iter()
            .find(|g| g.0 == area)
            .map_or((format!("Other: `{area}`"), ""), |g| (g.1.to_owned(), g.2));
        out.push_str(&format!("\n## {title}\n"));
        if !intro.is_empty() {
            out.push_str(&format!("\n{intro}\n"));
        }
        for r in group {
            section(r, matches!(area, "kind" | "call"), &mut out);
        }
    }
    let reserved: Vec<&HandbookRow> = rows.iter().filter(|r| r.reserved.is_some()).collect();
    if !reserved.is_empty() {
        out.push_str("\n## Reserved\n\nTyped but not served yet: a manifest requiring one is refused with `PLUGIN_HOST_API`, and a call answers `featureMissing`.\n");
        for r in reserved {
            out.push_str(&format!(
                "\n- `{}`: reserved for batch {} (once served: `{}`). {}\n",
                r.feature,
                r.reserved.as_deref().unwrap_or(""),
                r.requires_line,
                r.summary
            ));
        }
    }
    out
}
