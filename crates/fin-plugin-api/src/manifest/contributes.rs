//! `contributes` (spec §4.2). Only the kinds this crate types are parsed; any other key is
//! kept by name so validation can refuse it as `PLUGIN_CONTRIBUTION_UNSUPPORTED` (8A
//! Decision 4) instead of failing the parse, and no unconsumed kind is half-validated.

use std::borrow::Cow;
use std::collections::BTreeMap;

use schemars::{JsonSchema, Schema, SchemaGenerator};
use serde::de::Error as _;
use serde::ser::SerializeMap;
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use serde_json::Value;

use super::analyzers::AnalyzerContribution;
use super::customise::{ProfileContribution, SettingContribution, SuggestionContribution};
use super::file_commands::FileCommandContribution;
use super::id::PluginId;
use super::slots::SlotContribution;
use super::ui::UiContributions;
use super::workflows::{CommandOutput, WorkflowContribution};
use crate::contribution::ContributionKind;
use crate::protocol::{HookEvent, HookOnTimeout};
use crate::schema_subset::SchemaSubset;

/// A font catalog: a JSON file (`fin_fonts::FontCatalog`) in the package whose entries join the
/// server's font catalog by entry id.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct FontCatalogContribution {
    /// The package path of the catalog file.
    pub file: String,
}

/// A caption style: a JSON file (`fin_core::CaptionStyle`) in the package that
/// `fin style add --from @pub/pack:<name>` copies into a project.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct CaptionStyleContribution {
    /// `[a-z0-9][a-z0-9-]{0,63}`, unique in the pack.
    pub name: String,
    /// The package path of the style file.
    pub file: String,
    /// A message key in the `en` catalogue for the style's display name.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
}

/// The most live aliases one command lists (#550); retired ones do not count (#727).
pub const MAX_COMMAND_ALIASES: usize = 16;

/// Whether a command's old name still runs (arch D54 for `plugin:` names, #550), as `fin`'s
/// own registry aliases: `live` stands for the command, `retired` names it for rules that only
/// tighten and lifts nothing.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub enum CommandAliasState {
    Live,
    Retired,
}

/// A command's old name (#550): the registry's alias shape, no dates. A deny or ask written for
/// it holds whatever its state; a remembered allow of it lifts only while it is `live`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct CommandAlias {
    /// The command grammar, owned by no other name or alias of the plugin.
    pub name: String,
    pub state: CommandAliasState,
}

/// The host's closed command categories (fc §3.8; seeded, preview): palettes and menus group
/// commands by these names.
pub const COMMAND_CATEGORIES: &[&str] = &[
    "analysis",
    "audio",
    "captions",
    "color",
    "edit",
    "effects",
    "export",
    "import",
    "media",
    "navigation",
    "project",
    "text",
    "timeline",
    "view",
    "workspace",
];

/// Whether `category` is in [`COMMAND_CATEGORIES`].
pub fn is_command_category(category: &str) -> bool {
    COMMAND_CATEGORIES.contains(&category)
}

/// Where a command is listed (fc §5.15): listing only, never authority.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, JsonSchema,
)]
#[serde(rename_all = "camelCase")]
pub enum CommandAudience {
    Agent,
    Ui,
}

/// What selection context a client may bind into a command's arguments by name (fc §3.8).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub enum CommandInput {
    None,
    Selection,
}

/// A plugin command: runs as `plugin:<id>/<name>` through a `plugin.command` job, takes
/// arguments checked against its `args` schema, and may return a transaction.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct CommandContribution {
    /// `[a-z0-9][a-z0-9-]{0,63}`, unique in the plugin.
    pub name: String,
    /// A message key in the `en` catalogue.
    pub title: String,
    // The arguments' schema, in the subset of 8B Decision 13 (a plain comment: a doc comment
    // beside a `$ref` makes the generated TypeScript repeat the type).
    pub args: SchemaSubset,
    /// Whether the command returns a transaction (`project.write` for the invoker).
    #[serde(default)]
    pub writes: bool,
    /// Seconds, 1 to 60; 10 when absent.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub timeout_s: Option<u16>,
    /// Old names of the command (#550), at most 16 live ones (#727); host feature `field:commands[].aliases`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub aliases: Vec<CommandAlias>,
    /// Where the command is listed (`[agent, ui]`, default both; fc §5.15). Listing only, never
    /// authority. Host feature `field:commands[].audience`.
    #[serde(
        default,
        deserialize_with = "super::ui::not_null",
        skip_serializing_if = "Option::is_none"
    )]
    #[schemars(with = "Vec<CommandAudience>")]
    pub audience: Option<Vec<CommandAudience>>,
    /// Palette and menu category from the host's closed command categories table (fc §3.8). Host
    /// feature `field:commands[].category`.
    #[serde(
        default,
        deserialize_with = "super::ui::not_null",
        skip_serializing_if = "Option::is_none"
    )]
    #[schemars(with = "String")]
    pub category: Option<String>,
    /// Icon name from the host's closed icon table (fc §3.8). Host feature
    /// `field:commands[].icon`.
    #[serde(
        default,
        deserialize_with = "super::ui::not_null",
        skip_serializing_if = "Option::is_none"
    )]
    #[schemars(with = "String")]
    pub icon: Option<String>,
    /// Selection context a client may bind to arguments by name (`none` or `selection`; fc §3.8).
    /// Defaults to `none`. Host feature `field:commands[].input`.
    #[serde(
        default,
        deserialize_with = "super::ui::not_null",
        skip_serializing_if = "Option::is_none"
    )]
    #[schemars(with = "CommandInput")]
    pub input: Option<CommandInput>,
    /// Typed id outputs read from `data` by JSON pointer for workflow steps (fc §3.9, plan 8L
    /// Decision 10). Host feature `field:commands[].outputs`.
    #[serde(
        default,
        deserialize_with = "super::ui::not_null",
        skip_serializing_if = "Option::is_none"
    )]
    #[schemars(with = "Vec<CommandOutput>")]
    pub outputs: Option<Vec<CommandOutput>>,
}

impl CommandContribution {
    /// The effective audience: `[Agent, Ui]` when `audience` is absent.
    pub fn effective_audience(&self) -> &[CommandAudience] {
        const BOTH: &[CommandAudience] = &[CommandAudience::Agent, CommandAudience::Ui];
        self.audience.as_deref().unwrap_or(BOTH)
    }

    /// Whether `self` is listed for `audience`.
    pub fn has_audience(&self, audience: CommandAudience) -> bool {
        self.effective_audience().contains(&audience)
    }

    /// Whether `self` is listed for `ui` only (not `agent`).
    pub fn is_ui_only(&self) -> bool {
        self.has_audience(CommandAudience::Ui) && !self.has_audience(CommandAudience::Agent)
    }

    /// Whether `self` is listed for `agent` only (not `ui`).
    pub fn is_agent_only(&self) -> bool {
        self.has_audience(CommandAudience::Agent) && !self.has_audience(CommandAudience::Ui)
    }

    /// The effective selection input mode (`None` when `input` is absent).
    pub fn effective_input(&self) -> CommandInput {
        self.input.unwrap_or(CommandInput::None)
    }
}

/// A hook handler: runs through a `plugin.hook` job in the hook engine's `plugin` layer when its
/// `event` fires. `onTimeout` needs the host feature `field:hooks[].onTimeout`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct HookContribution {
    /// Needs `hooks:observe` naming it.
    pub event: HookEvent,
    /// `[a-z][a-z0-9-]{0,63}`: the name the SDK dispatches on (`HookRun.handler`); one plugin
    /// lists each `(event, handler)` once.
    pub handler: String,
    /// Seconds, 1 to 60; 10 when absent.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub timeout_s: Option<u16>,
    /// What a timeout or other failure of the handler answers. Absent: `block` on every
    /// blocking-before event (owner, 2026-11-15: an agent must not get a call through by
    /// crashing a plugin's guard), else `allow`; `allow` marks an advisory handler.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub on_timeout: Option<HookOnTimeout>,
}

/// A format template: the package path of a JSON template file, exactly as the host's own
/// templates are (`fin_media::export::template`), named by its own `name`.
// `Contributes` keeps the entries as plain strings; this type exists so the entry has a doc
// comment for the handbook (`crate::handbook`), and its schema is the string's.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(transparent)]
pub struct FormatTemplateContribution(pub String);

/// The typed contributions, plus the names of keys this crate does not type.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Contributes {
    pub font_catalogs: Vec<FontCatalogContribution>,
    pub caption_styles: Vec<CaptionStyleContribution>,
    pub commands: Vec<CommandContribution>,
    /// `Some` whenever the key is present, even empty: an unconsumable kind is refused by
    /// its presence.
    pub hooks: Option<Vec<HookContribution>>,
    /// Analyzers (pl §4.2, plan 8C): typed and checked; consumable from the minor 8C Task 15a
    /// takes.
    pub analyzers: Vec<AnalyzerContribution>,
    /// Whether the `analyzers` key is present, even empty: a host that does not consume the
    /// kind refuses it by presence (as `hooks`).
    analyzers_present: bool,
    /// Format template files (6E Task 2b, host API 1.3): package paths, each exactly a
    /// first-party template (`fin_media::export::template::parse`), named by its own `name`.
    /// `Some` whenever the key is present, as `hooks`.
    pub format_templates: Option<Vec<String>>,
    /// 8I's customisation kinds (Task 2): typed and checked, each `Some` whenever its key is
    /// present, as `hooks`; refused until the task that consumes each adds its feature row.
    pub settings: Option<Vec<SettingContribution>>,
    pub profiles: Option<Vec<ProfileContribution>>,
    pub suggestions: Option<Vec<SuggestionContribution>>,
    /// `contributes.ui` (plan 8K Decision 1): typed by surface, each surface its own kind
    /// ([`UiContributions::kinds`]); an unknown surface key is a schema error.
    pub ui: Option<UiContributions>,
    /// File commands (fc §3.11, plan 8L): `Some` whenever the key is present, as `hooks`.
    pub file_commands: Option<Vec<FileCommandContribution>>,
    /// Role files (8J Task 8, plugins-first-class §3.2): package paths of role schema v1 JSON
    /// files, named by their own `name`. `Some` whenever the key is present, as `hooks`.
    pub roles: Option<Vec<String>>,
    /// Saved-prompt files (8J Task 8): package paths of saved-prompt JSON files, named by their
    /// own `name`. `Some` whenever the key is present.
    pub prompts: Option<Vec<String>>,
    /// Skill files (8J Task 8): package paths of `fin guide` Markdown files, named by their own
    /// `slug`. `Some` whenever the key is present.
    pub skills: Option<Vec<String>>,
    /// The plugin's own slots (fc §3.7, plan 8H Task 11): `Some` whenever the key is present, as
    /// `hooks`; refused until the host announces `kind:slots` (8H Task 13).
    pub slots: Option<Vec<SlotContribution>>,
    /// Declarative workflows (fc §3.9, plan 8L Task 11): `Some` whenever the key is present;
    /// refused until the host announces `kind:workflows` (8L Task 14).
    pub workflows: Option<Vec<WorkflowContribution>>,
    unsupported: Vec<String>,
}

impl Contributes {
    /// Keys present in the manifest that this crate has no type for, sorted.
    pub fn unsupported(&self) -> &[String] {
        &self.unsupported
    }

    /// The qualified identities of the plugin's own slots, in declaration order.
    pub fn slot_ids(&self, plugin: &PluginId) -> Vec<String> {
        self.slots
            .iter()
            .flatten()
            .map(|s| s.qualified(plugin))
            .collect()
    }

    /// The typed kinds with at least one entry.
    pub fn kinds(&self) -> Vec<ContributionKind> {
        let mut v = Vec::new();
        if !self.font_catalogs.is_empty() {
            v.push(ContributionKind::FontCatalogs);
        }
        if !self.caption_styles.is_empty() {
            v.push(ContributionKind::CaptionStyles);
        }
        if !self.commands.is_empty() {
            v.push(ContributionKind::Commands);
        }
        if self.hooks.is_some() {
            v.push(ContributionKind::Hooks);
        }
        if self.skills.is_some() {
            v.push(ContributionKind::Skills);
        }
        if self.prompts.is_some() {
            v.push(ContributionKind::Prompts);
        }
        if self.roles.is_some() {
            v.push(ContributionKind::Roles);
        }
        if self.analyzers_present || !self.analyzers.is_empty() {
            v.push(ContributionKind::Analyzers);
        }
        if self.format_templates.is_some() {
            v.push(ContributionKind::FormatTemplates);
        }
        if self.settings.is_some() {
            v.push(ContributionKind::Settings);
        }
        if self.profiles.is_some() {
            v.push(ContributionKind::Profiles);
        }
        if self.suggestions.is_some() {
            v.push(ContributionKind::Suggestions);
        }
        if self.file_commands.is_some() {
            v.push(ContributionKind::FileCommands);
        }
        if self.slots.is_some() {
            v.push(ContributionKind::Slots);
        }
        if self.workflows.is_some() {
            v.push(ContributionKind::Workflows);
        }
        if let Some(ui) = &self.ui {
            v.extend(ui.kinds());
        }
        v
    }

    pub fn is_empty(&self) -> bool {
        self.kinds().is_empty() && self.unsupported.is_empty()
    }
}

impl Serialize for Contributes {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        let mut m = s.serialize_map(None)?;
        if !self.font_catalogs.is_empty() {
            m.serialize_entry(ContributionKind::FontCatalogs.key(), &self.font_catalogs)?;
        }
        if !self.caption_styles.is_empty() {
            m.serialize_entry(ContributionKind::CaptionStyles.key(), &self.caption_styles)?;
        }
        if !self.commands.is_empty() {
            m.serialize_entry(ContributionKind::Commands.key(), &self.commands)?;
        }
        if let Some(hooks) = &self.hooks {
            m.serialize_entry(ContributionKind::Hooks.key(), hooks)?;
        }
        if let Some(x) = &self.skills {
            m.serialize_entry(ContributionKind::Skills.key(), x)?;
        }
        if let Some(x) = &self.prompts {
            m.serialize_entry(ContributionKind::Prompts.key(), x)?;
        }
        if let Some(x) = &self.roles {
            m.serialize_entry(ContributionKind::Roles.key(), x)?;
        }
        if self.analyzers_present || !self.analyzers.is_empty() {
            m.serialize_entry(ContributionKind::Analyzers.key(), &self.analyzers)?;
        }
        if let Some(t) = &self.format_templates {
            m.serialize_entry(ContributionKind::FormatTemplates.key(), t)?;
        }
        if let Some(s) = &self.settings {
            m.serialize_entry(ContributionKind::Settings.key(), s)?;
        }
        if let Some(p) = &self.profiles {
            m.serialize_entry(ContributionKind::Profiles.key(), p)?;
        }
        if let Some(s) = &self.suggestions {
            m.serialize_entry(ContributionKind::Suggestions.key(), s)?;
        }
        if let Some(f) = &self.file_commands {
            m.serialize_entry(ContributionKind::FileCommands.key(), f)?;
        }
        if let Some(x) = &self.slots {
            m.serialize_entry(ContributionKind::Slots.key(), x)?;
        }
        if let Some(x) = &self.workflows {
            m.serialize_entry(ContributionKind::Workflows.key(), x)?;
        }
        if let Some(ui) = &self.ui {
            m.serialize_entry("ui", ui)?;
        }
        m.end()
    }
}

impl<'de> Deserialize<'de> for Contributes {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        let map = BTreeMap::<String, Value>::deserialize(d)?;
        let mut c = Contributes::default();
        for (key, value) in map {
            let typed = |what: &str| format!("contributes.{what}: ");
            match key.as_str() {
                "fontCatalogs" => {
                    c.font_catalogs = serde_json::from_value(value)
                        .map_err(|e| D::Error::custom(format!("{}{e}", typed(&key))))?;
                }
                "captionStyles" => {
                    c.caption_styles = serde_json::from_value(value)
                        .map_err(|e| D::Error::custom(format!("{}{e}", typed(&key))))?;
                }
                "commands" => {
                    c.commands = serde_json::from_value(value)
                        .map_err(|e| D::Error::custom(format!("{}{e}", typed(&key))))?;
                }
                "hooks" => {
                    c.hooks = Some(
                        serde_json::from_value(value)
                            .map_err(|e| D::Error::custom(format!("{}{e}", typed(&key))))?,
                    );
                }
                "skills" => {
                    c.skills = Some(
                        serde_json::from_value(value)
                            .map_err(|e| D::Error::custom(format!("{}{e}", typed(&key))))?,
                    );
                }
                "prompts" => {
                    c.prompts = Some(
                        serde_json::from_value(value)
                            .map_err(|e| D::Error::custom(format!("{}{e}", typed(&key))))?,
                    );
                }
                "roles" => {
                    c.roles = Some(
                        serde_json::from_value(value)
                            .map_err(|e| D::Error::custom(format!("{}{e}", typed(&key))))?,
                    );
                }
                "analyzers" => {
                    c.analyzers = serde_json::from_value(value)
                        .map_err(|e| D::Error::custom(format!("{}{e}", typed(&key))))?;
                    c.analyzers_present = true;
                }
                "formatTemplates" => {
                    c.format_templates = Some(
                        serde_json::from_value(value)
                            .map_err(|e| D::Error::custom(format!("{}{e}", typed(&key))))?,
                    );
                }
                "settings" => {
                    c.settings = Some(
                        serde_json::from_value(value)
                            .map_err(|e| D::Error::custom(format!("{}{e}", typed(&key))))?,
                    );
                }
                "fileCommands" => {
                    c.file_commands = Some(
                        serde_json::from_value(value)
                            .map_err(|e| D::Error::custom(format!("{}{e}", typed(&key))))?,
                    );
                }
                "slots" => {
                    c.slots = Some(
                        serde_json::from_value(value)
                            .map_err(|e| D::Error::custom(format!("{}{e}", typed(&key))))?,
                    );
                }
                "workflows" => {
                    c.workflows = Some(
                        serde_json::from_value(value)
                            .map_err(|e| D::Error::custom(format!("{}{e}", typed(&key))))?,
                    );
                }
                "profiles" => {
                    c.profiles = Some(
                        serde_json::from_value(value)
                            .map_err(|e| D::Error::custom(format!("{}{e}", typed(&key))))?,
                    );
                }
                "suggestions" => {
                    c.suggestions = Some(
                        serde_json::from_value(value)
                            .map_err(|e| D::Error::custom(format!("{}{e}", typed(&key))))?,
                    );
                }
                // One key per UI surface (first-class spec §3.13, §5.3; plan 8K Decision 1), each
                // its own kind; an unknown key is a schema error (its pointer from
                // `manifest::ui::unknown_key`).
                "ui" => {
                    if !value.is_object() {
                        return Err(D::Error::custom(
                            "contributes.ui: an object of UI surfaces (`panels`, `themes`, …)",
                        ));
                    }
                    c.ui = Some(
                        serde_json::from_value(value)
                            .map_err(|e| D::Error::custom(format!("{}{e}", typed(&key))))?,
                    );
                }
                _ => c.unsupported.push(key),
            }
        }
        Ok(c)
    }
}

/// Contributions by kind (spec §4.2): the kinds this host consumes. Validation refuses any
/// other key as `PLUGIN_CONTRIBUTION_UNSUPPORTED`.
// The schema of `Contributes`, which serialises by hand. 8I's `settings`, `profiles` and
// `suggestions` join it in the commit that consumes each (Tasks 12–14), with its feature row,
// and 8J's `roles`, `prompts` and `skills` with the commit that consumes each (Tasks 9 to 11):
// the manifest schema lists only what a host accepts (`tests/manifest_freeze.rs`), and their own
// types are exported on their own (`export_schema`). `ui` joins it with the first `ui.*`
// kind the host consumes, never before: `tests/manifest_freeze.rs` needs a `kind:ui.*` id in
// `HOST_FEATURES` (consumed) or a `PENDING_FEATURES` row to cover its fields, and
// `tests/ui_manifest.rs` (`contributes_schema_gains_ui_with_its_first_consumed_kind`) fails the
// commit that consumes one without adding `ui` here. Until then `UiContributions` is exported on
// its own (`crate::schema`).
#[derive(JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
#[allow(dead_code)]
struct ContributesSchema {
    #[serde(default)]
    font_catalogs: Vec<FontCatalogContribution>,
    #[serde(default)]
    caption_styles: Vec<CaptionStyleContribution>,
    #[serde(default)]
    commands: Vec<CommandContribution>,
    #[serde(default)]
    hooks: Vec<HookContribution>,
    #[serde(default)]
    analyzers: Vec<AnalyzerContribution>,
    /// Format template files (package paths), from host API 1.3.
    #[serde(default)]
    format_templates: Vec<String>,
    /// File commands, once the host announces `kind:fileCommands`.
    #[serde(default)]
    file_commands: Vec<FileCommandContribution>,
    /// The plugin's own slots, once the host announces `kind:slots`.
    #[serde(default)]
    slots: Vec<SlotContribution>,
    /// Role files (package paths), once the host announces `kind:roles` (8J Task 9).
    #[serde(default)]
    roles: Vec<String>,
    /// Saved-prompt files (package paths), once the host announces `kind:prompts` (8J Task 10).
    #[serde(default)]
    prompts: Vec<String>,
    /// Skill files (package paths, `<slug>.md`), once the host announces `kind:skills` (8J Task 11).
    #[serde(default)]
    skills: Vec<String>,
}

impl JsonSchema for Contributes {
    fn schema_name() -> Cow<'static, str> {
        "Contributes".into()
    }

    fn json_schema(g: &mut SchemaGenerator) -> Schema {
        ContributesSchema::json_schema(g)
    }
}
