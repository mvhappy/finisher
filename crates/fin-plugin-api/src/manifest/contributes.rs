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
use crate::contribution::ContributionKind;
use crate::protocol::{HookEvent, HookOnTimeout};
use crate::schema_subset::SchemaSubset;

/// A font catalog file (`fin_fonts::FontCatalog` JSON) whose entries join the server's
/// catalog by entry id (8A Decision 22).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct FontCatalogContribution {
    pub file: String,
}

/// A caption style (`fin_core::CaptionStyle` JSON) that `fin style add --from
/// @pub/pack:<name>` copies into a project.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct CaptionStyleContribution {
    /// `[a-z0-9][a-z0-9-]{0,63}`, unique in the pack.
    pub name: String,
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

/// A plugin command (spec §3.8, 8B Task 2), run as `plugin:<id>/<name>` through a
/// `plugin.command` job.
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
}

/// A hook handler (agent §9; 7F Decision 20), run through a `plugin.hook` v1 job in the
/// hook engine's `plugin` layer. Consumed from host API 1.2; `onTimeout` needs host API 1.3.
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
    unsupported: Vec<String>,
}

impl Contributes {
    /// Keys present in the manifest that this crate has no type for, sorted (a `ui` surface as
    /// `ui.<surface>`).
    pub fn unsupported(&self) -> &[String] {
        &self.unsupported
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
                // One key per UI surface (first-class spec §3.13, §5.3; audit PLUG-6), each its
                // own kind `ui.<surface>`; no host consumes one yet.
                "ui" => {
                    let Value::Object(surfaces) = value else {
                        return Err(D::Error::custom(
                            "contributes.ui: an object of UI surfaces (`panels`, `themes`, …)",
                        ));
                    };
                    c.unsupported
                        .extend(surfaces.keys().map(|surface| format!("ui.{surface}")));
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
// `suggestions` join it in the commit that consumes each (Tasks 12–14), with its feature row:
// the manifest schema lists only what a host accepts (`tests/manifest_freeze.rs`), and their own
// types are exported on their own (`export_schema`).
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
}

impl JsonSchema for Contributes {
    fn schema_name() -> Cow<'static, str> {
        "Contributes".into()
    }

    fn json_schema(g: &mut SchemaGenerator) -> Schema {
        ContributesSchema::json_schema(g)
    }
}
