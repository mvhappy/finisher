//! Host-API feature ids (arch D39, #300; plugins spec §3.4, first-class §3.14).
//!
//! A feature id names one thing a plugin may rely on: `<area>:<name>`, area `[a-z]+`, name
//! `[a-z][A-Za-z0-9.\[\]]*`, at most [`MAX_FEATURE_ID_BYTES`] bytes. The areas: `kind:` a
//! contribution kind by its `contributes` key, `field:` a field a later step added
//! (`field:<key>[].<path>`), `call:` a host method by its name, `model:` an op or a model
//! member (`model:<op name | type.member>`, the type lowercased as op names are:
//! `model:asset.pins`), `wire:` a protocol behaviour no key names. `kind:` and `call:` ids
//! derive from the key or the method's name, never hand-assigned; an unknown
//! area parses (a newer pack on an older host). Ids are never reused or renamed: a removal is a
//! major.
//!
//! [`HOST_FEATURES`] is the one table of what this host has: the kinds it consumes, the methods
//! it serves (typed but unserved ones wait in [`PENDING_FEATURES`]), the fields and the model
//! step 1.5 was taken for. A batch adds its row's id in the commit that makes it consumable; the
//! host-API version ([`crate::HOST_API`]) no longer moves for additive steps. A manifest with
//! `requires` is checked by ids; one without is a legacy 1.x
//! manifest, checked by [`LEGACY_MINORS`], the frozen minor of each kind and field a 1.x minor
//! added.

use std::collections::BTreeSet;
use std::fmt;

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::contribution::ContributionKind;
use crate::protocol::HostMethod;

/// The longest feature id, in bytes.
pub const MAX_FEATURE_ID_BYTES: usize = 96;

/// A host-API feature id, `<area>:<name>` (`kind:commands`, `call:media.pcm`). It decodes from
/// any string so a manifest's `requires` reports a bad entry at its index
/// (`PLUGIN_MANIFEST_INVALID {path: /requires/<i>, reason: featureId}`); `FeatureId::parse` and
/// `is_valid` check the grammar.
#[derive(
    Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, JsonSchema,
)]
#[serde(transparent)]
pub struct FeatureId(String);

fn grammar(s: &str) -> Result<(), &'static str> {
    if s.len() > MAX_FEATURE_ID_BYTES {
        return Err("a feature id is at most 96 bytes");
    }
    let Some((area, name)) = s.split_once(':') else {
        return Err("a feature id is <area>:<name>");
    };
    if area.is_empty() || !area.bytes().all(|b| b.is_ascii_lowercase()) {
        return Err("an area is [a-z]+");
    }
    let mut bytes = name.bytes();
    let first_ok = bytes.next().is_some_and(|b| b.is_ascii_lowercase());
    if !first_ok || !bytes.all(|b| b.is_ascii_alphanumeric() || b".[]".contains(&b)) {
        return Err("a name is [a-z][A-Za-z0-9.[]]*");
    }
    Ok(())
}

impl FeatureId {
    /// `s` when it is in the grammar; the rule it breaks otherwise.
    pub fn parse(s: &str) -> Result<FeatureId, String> {
        grammar(s).map_err(|e| format!("{s:?}: {e}"))?;
        Ok(FeatureId(s.to_owned()))
    }

    /// Whether the id is in the grammar (one decoded from a manifest may not be).
    pub fn is_valid(&self) -> bool {
        grammar(&self.0).is_ok()
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }

    /// The part before the first `:` (`kind`, `call`, …).
    pub fn area(&self) -> &str {
        self.0.split_once(':').map_or("", |(a, _)| a)
    }

    /// The part after the first `:`.
    pub fn name(&self) -> &str {
        self.0.split_once(':').map_or("", |(_, n)| n)
    }

    /// The id of a host method `name` (served or reserved): `call:<name>`.
    pub fn call(name: &str) -> FeatureId {
        FeatureId(format!("call:{name}"))
    }
}

impl fmt::Display for FeatureId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl PartialEq<str> for FeatureId {
    fn eq(&self, other: &str) -> bool {
        self.0 == other
    }
}

/// What a feature id names.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Feature {
    /// A contribution kind: `kind:<key>`.
    Kind(ContributionKind),
    /// A field a later step added, `<key>[].<path>`: `field:<it>`.
    Field(&'static str),
    /// A host method: `call:<name>`.
    Call(HostMethod),
    /// An op or model member, `<op name | type.member>` (type lowercased): `model:<it>`.
    Model(&'static str),
    /// A protocol behaviour no manifest key names: `wire:<it>`.
    Wire(&'static str),
}

impl Feature {
    /// Its id.
    pub fn id(self) -> FeatureId {
        FeatureId(match self {
            Feature::Kind(k) => format!("kind:{}", k.key()),
            Feature::Field(f) => format!("field:{f}"),
            Feature::Call(m) => format!("call:{}", m.name()),
            Feature::Model(m) => format!("model:{m}"),
            Feature::Wire(w) => format!("wire:{w}"),
        })
    }

    /// The bare name a legacy `hostApiTooLow` reports (`commands`, `hooks[].onTimeout`).
    pub fn legacy_name(self) -> &'static str {
        match self {
            Feature::Kind(k) => k.key(),
            Feature::Field(f) | Feature::Model(f) | Feature::Wire(f) => f,
            Feature::Call(m) => m.name(),
        }
    }
}

/// A hook's `onTimeout` (6E/7F; host API 1.3).
pub const HOOK_ON_TIMEOUT: Feature = Feature::Field("hooks[].onTimeout");
/// A format template's `video.encoder` (6E Task 32; host API 1.6).
pub const TEMPLATE_ENCODER: Feature = Feature::Field("formatTemplates[].video.encoder");

/// An analyzer's `artifact` or `inputs.artifacts.kinds` naming a pack's publisher-qualified
/// kind (`@pub/name:<kind>`, arch D47, #313). Added after the freeze: no legacy row.
pub const ANALYZER_QUALIFIED_KIND: Feature = Feature::Field("analyzers[].artifact.qualified");
/// An analyzer's `artifactSchema`, the format of the pack kind it makes (#451). Added after the
/// freeze: no legacy row.
pub const ANALYZER_ARTIFACT_SCHEMA: Feature = Feature::Field("analyzers[].artifactSchema");
/// A command's `aliases`, its old names (arch D54 for `plugin:` names, #550): an older host
/// refuses the pack rather than drop them. Added after the freeze: no legacy row.
pub const COMMAND_ALIASES: Feature = Feature::Field("commands[].aliases");

/// A model's `languages` (plan 8C Task 29): the host runs an analysis on the models that serve
/// its language and fetches only the models a person chose. An older host refuses the pack
/// rather than drop the field (owner, 2026-11-28). Added after the freeze: no legacy row.
pub const MODEL_LANGUAGES: Feature = Feature::Field("models[].languages");

/// A manifest's `preview`, the preview kinds it contributes (fc §3.14, plan 8K Task 1): an
/// older host refuses the key rather than ignore it. Added after the freeze: no legacy row.
pub const PREVIEW: Feature = Feature::Field("preview");

/// A command's `audience` (`[agent, ui]`, default both; fc §5.15, plan 8K Task 5). Added after
/// the freeze: no legacy row.
pub const COMMAND_AUDIENCE: Feature = Feature::Field("commands[].audience");
/// A command's `category`, from the host's closed category table (fc §3.8, plan 8K Task 5).
/// Added after the freeze: no legacy row.
pub const COMMAND_CATEGORY: Feature = Feature::Field("commands[].category");
/// A command's `icon`, from the host's closed icon table (fc §3.8, plan 8K Task 5). Added after
/// the freeze: no legacy row.
pub const COMMAND_ICON: Feature = Feature::Field("commands[].icon");
/// A command's `input` (`none | selection`; fc §3.8, plan 8K Task 5). Added after the freeze: no
/// legacy row.
pub const COMMAND_INPUT: Feature = Feature::Field("commands[].input");
/// A pane's or panel's `revealable` flag (`ui.reveal` target; fc §5.15, plan 8K Task 5). Added
/// after the freeze: no legacy row.
pub const UI_SURFACE_REVEALABLE: Feature = Feature::Field("ui.surfaces[].revealable");

/// The host reads a `tx` command result's `minSchemaVersion` (#720, owner ruling option 1): the
/// reader floor beside the plugin's `schemaVersion`, which lets a host one additive model step
/// behind the plugin read its ops strictly and commit them at the host's version. A host built
/// before it refuses the key (`CommandOut` denies unknown fields), so the SDKs send the floor
/// only to a host announcing this. Added after the freeze: no legacy row.
pub const TX_FLOOR: Feature = Feature::Wire("tx.minSchemaVersion");

/// A file command's `direction: publish` (8L Task 7, Decision 2): a publish sends a finished file
/// through brokered egress, which the host serves from Task 10. Typed and validated now, so a
/// manifest that sets it must `require` this id and is `PLUGIN_HOST_API {missing}` on a host that
/// does not announce it (not in [`HOST_FEATURES`] until Task 10). Added after the freeze: no
/// legacy row.
pub const FILE_PUBLISH: Feature = Feature::Field("fileCommands[].direction.publish");

/// A command's `outputs` (fc §3.9, plan 8L Task 12, Decision 10): typed id outputs (`branch |
/// item | asset | job`) read from a plugin command's returned `data` by JSON pointer for workflow
/// steps. Typed and derived now so a manifest setting it must `require` this id and is
/// `PLUGIN_HOST_API {missing}` on a host that does not announce it (not in [`HOST_FEATURES`]
/// until served). Added after the freeze: no legacy row.
pub const COMMAND_OUTPUTS: Feature = Feature::Field("commands[].outputs");

/// The `field:` ids validation derives from a manifest (`featureUndeclared`, `validate::host_api`):
/// a manifest setting one must `require` it. A field id is only enforced from this list, so every
/// `field:` id naming a manifest field or value is here (`tests/manifest_freeze.rs`, #742), and
/// each has its use test in `validate::host_api::uses_field`.
pub const DERIVED_FIELDS: &[Feature] = &[
    HOOK_ON_TIMEOUT,
    TEMPLATE_ENCODER,
    ANALYZER_QUALIFIED_KIND,
    ANALYZER_ARTIFACT_SCHEMA,
    COMMAND_ALIASES,
    MODEL_LANGUAGES,
    PREVIEW,
    FILE_PUBLISH,
    COMMAND_AUDIENCE,
    COMMAND_CATEGORY,
    COMMAND_ICON,
    COMMAND_INPUT,
    COMMAND_OUTPUTS,
    UI_SURFACE_REVEALABLE,
];

/// The handbook's text for the rows whose subject has no schema to read it from (`field:`,
/// `model:` and `wire:` ids; `kind:` and `call:` rows read the doc comments of their types).
/// A doc comment on a constant is not readable at runtime, so the sentence sits here beside the
/// constants; `tests/handbook.rs` `every_field_has_a_summary` fails for a field without one. A
/// row without an entry renders with no text.
pub const FEATURE_SUMMARIES: &[(Feature, &str)] = &[
    (
        HOOK_ON_TIMEOUT,
        "A hook's `onTimeout`: what a timeout or other failure of the handler answers, `allow` or `block`.",
    ),
    (
        TEMPLATE_ENCODER,
        "A format template's `video.encoder`: the encoder the template asks for.",
    ),
    (
        ANALYZER_QUALIFIED_KIND,
        "An analyzer's `artifact`, or its `inputs.artifacts.kinds`, naming a pack's publisher-qualified kind (`@pub/name:<kind>`).",
    ),
    (
        ANALYZER_ARTIFACT_SCHEMA,
        "An analyzer's `artifactSchema`: the format of the pack kind it makes, in the argument schema subset. The host checks every copy it commits against it.",
    ),
    (
        COMMAND_ALIASES,
        "A command's `aliases`, its old names, at most 16 live ones. An older host refuses the pack rather than drop them.",
    ),
    (
        MODEL_LANGUAGES,
        "A model's `languages`: the host runs an analysis on the models that serve its language and fetches only the models a person chose. An older host refuses the pack rather than drop the field.",
    ),
    (
        PREVIEW,
        "A manifest's `preview`: the preview contribution kinds it contributes (every `ui.*` kind), each once. The host may change a preview kind in a minor, and the install plan says so (`previewApi`).",
    ),
    (
        FILE_PUBLISH,
        "A file command's `direction: publish`: it sends a finished export through brokered egress. The host announces this id once it serves a publish; a pack that sets it requires it.",
    ),
    (
        COMMAND_AUDIENCE,
        "A command's `audience` (`[agent, ui]`, default both): listing only, never authority. `ui`-only commands must be read-only with no `net` permission.",
    ),
    (
        COMMAND_CATEGORY,
        "A command's `category`: palette and menu grouping from the host's closed category table.",
    ),
    (
        COMMAND_ICON,
        "A command's `icon`: a name from the host's closed icon table for palettes and menus.",
    ),
    (
        COMMAND_INPUT,
        "A command's `input` (`none` or `selection`): whether clients bind the current selection's ids into its arguments by name.",
    ),
    (
        COMMAND_OUTPUTS,
        "A command's `outputs`: typed id outputs (`branch`, `item`, `asset`, `job`) read from `data` by JSON pointer for workflow steps.",
    ),
    (
        UI_SURFACE_REVEALABLE,
        "A pane's or panel's `revealable` flag: whether commands and agents may ask clients to show the surface via `ui.reveal`.",
    ),
    (
        TX_FLOOR,
        "A `tx` command result's `minSchemaVersion`: the reader floor beside the plugin's `schemaVersion`. Send it only to a host that announces this id.",
    ),
    (
        Feature::Model("asset.update"),
        "The `asset.update` op (model schema 8).",
    ),
    (
        Feature::Model("asset.location"),
        "An asset's `location` (`AssetLocation`, `AssetRoot`) in place of `path` on `asset.add` and `asset.update` (model schema 9).",
    ),
    (
        Feature::Model("asset.contentHash"),
        "An asset's `contentHash` (model schema 9).",
    ),
    (
        Feature::Model("asset.hash"),
        "The `asset.hash` op (model schema 9).",
    ),
    (
        Feature::Model("item.generator"),
        "The `generator` item kind (model schema 9). Creating one is refused until the generator batch lands.",
    ),
    (
        Feature::Model("transition.params"),
        "A transition's `params` (model schema 9). Setting one is refused until the generator batch lands.",
    ),
    (
        Feature::Model("transition.kind.qualified"),
        "A transition's publisher-qualified pack `kind` (model schema 9). Setting one is refused until the generator batch lands.",
    ),
    (
        Feature::Model("captionstyle.safeArea"),
        "A caption style's copied `safeArea` (model schema 10).",
    ),
    (
        Feature::Model("captionstyle.origin"),
        "A caption style's `origin`, also on `style.add` (model schema 10).",
    ),
    (
        Feature::Model("style.setSafeArea"),
        "The `style.setSafeArea` op (model schema 10).",
    ),
    (
        Feature::Model("track.closeRange"),
        "The `track.closeRange` op (model schema 11, breaking); its inverse is internal.",
    ),
    (
        Feature::Model("mask.add"),
        "The `mask.add` op (model schema 12).",
    ),
    (
        Feature::Model("mask.update"),
        "The `mask.update` op (model schema 12).",
    ),
    (
        Feature::Model("mask.move"),
        "The `mask.move` op (model schema 12).",
    ),
    (
        Feature::Model("mask.drop"),
        "The `mask.drop` op (model schema 12).",
    ),
    (
        Feature::Model("common.masks"),
        "An item's mask list, `Common.masks` (model schema 12).",
    ),
    (
        Feature::Model("item.relink"),
        "The `item.relink` op (model schema 14, breaking).",
    ),
    (
        Feature::Model("project.setContentLanguage"),
        "The `project.setContentLanguage` op (model schema 15).",
    ),
    (
        Feature::Model("project.contentLanguage"),
        "A project's content language, `Project.contentLanguage` (model schema 15).",
    ),
];

/// The handbook sentence of a `field:`, `model:` or `wire:` feature ([`FEATURE_SUMMARIES`]).
pub fn feature_summary(f: Feature) -> Option<&'static str> {
    FEATURE_SUMMARIES
        .iter()
        .find(|(g, _)| *g == f)
        .map(|(_, t)| *t)
}

/// Every feature this host has (first-class §3's Feature column for its built rows): the seven
/// kinds it consumed before 8K and the fourteen UI kinds 8K Task 7 serves (all but `ui.panels`), the seven fields, the nine methods it serves, the model step of host API
/// 1.5 (`asset.update`, model schema 8, 7G Task 9) and model schema 9's and 10's members. It is the one availability set: what a
/// manifest's `requires` is validated against ([`host_features`]) and what the host announces
/// (`PluginContext.features`, through `fin-node`'s `pluginHostFeatures`). A batch adds its row
/// here in the commit that makes it consumable or serves it.
pub const HOST_FEATURES: &[Feature] = &[
    Feature::Kind(ContributionKind::FontCatalogs),
    Feature::Kind(ContributionKind::CaptionStyles),
    Feature::Kind(ContributionKind::Commands),
    Feature::Kind(ContributionKind::Hooks),
    Feature::Kind(ContributionKind::FormatTemplates),
    Feature::Kind(ContributionKind::Analyzers),
    // 8J Task 9: a pack's roles, started by qualified id (`agent/definitions/roles.ts`).
    Feature::Kind(ContributionKind::Roles),
    // 8J Task 10: saved prompts from packs (`agent/definitions/prompts.ts`).
    Feature::Kind(ContributionKind::Prompts),
    // 8J Task 11: a manifest's `skills`, the pack's `fin guide` topics.
    Feature::Kind(ContributionKind::Skills),
    // 8L Task 7: file commands (import and export; publish waits for Task 10's field id).
    Feature::Kind(ContributionKind::FileCommands),
    HOOK_ON_TIMEOUT,
    TEMPLATE_ENCODER,
    ANALYZER_QUALIFIED_KIND,
    ANALYZER_ARTIFACT_SCHEMA,
    COMMAND_ALIASES,
    MODEL_LANGUAGES,
    // 8K Task 1: a manifest's `preview` list.
    PREVIEW,
    // 8K Task 5: command placement/audience fields and surface `revealable`.
    COMMAND_AUDIENCE,
    COMMAND_CATEGORY,
    COMMAND_ICON,
    COMMAND_INPUT,
    UI_SURFACE_REVEALABLE,
    // 8K Task 7: every `ui.*` kind but `ui.panels` (pending, Task 17), served as data by
    // `plugin.ui.contributions`.
    Feature::Kind(ContributionKind::UiSurfaces),
    Feature::Kind(ContributionKind::UiInspectors),
    Feature::Kind(ContributionKind::UiOverlays),
    Feature::Kind(ContributionKind::UiRailItems),
    Feature::Kind(ContributionKind::UiMenus),
    Feature::Kind(ContributionKind::UiKeybindings),
    Feature::Kind(ContributionKind::UiKeymaps),
    Feature::Kind(ContributionKind::UiThemes),
    Feature::Kind(ContributionKind::UiLayouts),
    Feature::Kind(ContributionKind::UiHandles),
    Feature::Kind(ContributionKind::UiTools),
    Feature::Kind(ContributionKind::UiOverlaysClip),
    Feature::Kind(ContributionKind::UiEditors),
    Feature::Kind(ContributionKind::UiSurfacesCards),
    Feature::Call(HostMethod::ProjectSnapshot),
    Feature::Call(HostMethod::ProjectView),
    Feature::Call(HostMethod::NetFetch),
    Feature::Call(HostMethod::NetRead),
    Feature::Call(HostMethod::Log),
    // 8C Task 16: the analysis host calls.
    Feature::Call(HostMethod::MediaPcm),
    Feature::Call(HostMethod::AnalysisGet),
    Feature::Call(HostMethod::AnalysisFind),
    Feature::Call(HostMethod::JobSubmit),
    // 8K Task 9: the plugin UI host calls.
    Feature::Call(HostMethod::UiStateSet),
    Feature::Call(HostMethod::UiNotify),
    Feature::Call(HostMethod::UiReveal),
    Feature::Model("asset.update"),
    // Model schema 9 (arch D40, D47): an asset's `location` (`AssetLocation`, `AssetRoot`) in
    // place of `path` on `asset.add` and `asset.update`, its `contentHash`, the `asset.hash`
    // op, the `generator` item kind (#314; creating one is refused until 8H), and a
    // transition's `params` and qualified pack `kind` (#314; setting one is refused until 8H).
    Feature::Model("asset.location"),
    Feature::Model("asset.contentHash"),
    Feature::Model("asset.hash"),
    Feature::Model("item.generator"),
    Feature::Model("transition.params"),
    Feature::Model("transition.kind.qualified"),
    // Model schema 10 (arch D48, #316; additive): a caption style's copied `safeArea` and its
    // `origin` (also on `style.add`), and the `style.setSafeArea` op.
    Feature::Model("captionstyle.safeArea"),
    Feature::Model("captionstyle.origin"),
    Feature::Model("style.setSafeArea"),
    // Model schema 11 (#724; breaking): the `track.closeRange` op (its inverse
    // `track.openRange` is internal and has no row).
    Feature::Model("track.closeRange"),
    // #720: a `tx` result's reader floor (`CommandOut::Tx.minSchemaVersion`).
    TX_FLOOR,
    // Model schema 12 (arch D47, #314; additive): an item's mask list (`Common.masks`) and its
    // ops.
    Feature::Model("mask.add"),
    Feature::Model("mask.update"),
    Feature::Model("mask.move"),
    Feature::Model("mask.drop"),
    Feature::Model("common.masks"),
    // Model schema 14 (6E Task 28, OD2d; breaking): the `item.relink` op.
    Feature::Model("item.relink"),
    // Model schema 15 (sub-project 9 O19; additive): a project's content language and its op.
    Feature::Model("project.setContentLanguage"),
    Feature::Model("project.contentLanguage"),
];

/// `(feature, batch)`: features `fin-plugin-api` already types that the host does not serve
/// yet, with the batch that serves them. They are in neither [`host_features`] nor the
/// announcement, so a manifest requiring one is `PLUGIN_HOST_API {missing}` and a call answers
/// `featureMissing`; the batch moves its rows into [`HOST_FEATURES`] in one commit. A pending
/// kind is typed and validated where a host consumes it, and refused here as
/// `PLUGIN_CONTRIBUTION_UNSUPPORTED`; its row is the id that covers its manifest fields
/// (`tests/manifest_freeze.rs`). No method has been pending since 8C Task 16 served the analysis
/// calls.
pub const PENDING_FEATURES: &[(Feature, &str)] = &[
    // Slots (8H Task 11 types them; Task 13 serves `slot.set` and `slot.remove` and consumes them).
    (Feature::Kind(ContributionKind::Slots), "8H Task 13"),
    // Codec backends (8H Task 27 types and checks them; Task 31 lists them in the capability
    // report and consumes them).
    (Feature::Kind(ContributionKind::CodecBackends), "8H Task 31"),
    // Panels (8K Task 6 types them; Task 17 serves panel instances and consumes them).
    (Feature::Kind(ContributionKind::UiPanels), "8K Task 17"),
];

/// A codec backend's `mux` (judge ruling 15): reserved, with no consumer. Muxing is in Rust
/// (arch §12), media §6.5 defines no `mux.*` protocol and the built-in muxers cover every v1
/// template, so validation refuses the field as `muxUnsupported` and the id is in neither
/// [`HOST_FEATURES`] nor [`PENDING_FEATURES`]: a manifest requiring it is `PLUGIN_HOST_API
/// {missing}` on every host until a batch gives it a consumer.
pub const CODEC_MUX: Feature = Feature::Field("codecBackends[].mux");

/// `(feature, why)`: ids held back from every table so no one takes them for something else,
/// and never advertised while they have no consumer.
pub const RESERVED_FEATURES: &[(Feature, &str)] = &[(CODEC_MUX, "judge ruling 15: no consumer")];

/// Whether `m` is a typed method the host does not serve yet ([`PENDING_FEATURES`]).
pub fn pending_method(m: HostMethod) -> bool {
    PENDING_FEATURES.iter().any(|(f, _)| *f == Feature::Call(m))
}

/// The ids of [`HOST_FEATURES`]: what this host announces (`PluginContext.features`) and
/// validates `requires` against.
pub fn host_features() -> BTreeSet<FeatureId> {
    HOST_FEATURES.iter().map(|f| f.id()).collect()
}

/// `(minor, feature)`: host API `1.<minor>` was the first to serve the kind or field (audit
/// PLUG-4). Frozen at host API 1.6.0 (arch D39): it decides `hostApiTooLow` for manifests
/// without `requires`, and no row is added again. It has no call or model rows.
pub const LEGACY_MINORS: &[(u64, Feature)] = &[
    (0, Feature::Kind(ContributionKind::FontCatalogs)),
    (0, Feature::Kind(ContributionKind::CaptionStyles)),
    (1, Feature::Kind(ContributionKind::Commands)),
    (2, Feature::Kind(ContributionKind::Hooks)),
    (3, HOOK_ON_TIMEOUT),
    (3, Feature::Kind(ContributionKind::FormatTemplates)),
    (4, Feature::Kind(ContributionKind::Analyzers)),
    (6, TEMPLATE_ENCODER),
];

/// The kind and field ids a legacy host `1.<minor>` had (its rows of [`LEGACY_MINORS`]): what an
/// older host is modelled as in tests and tools.
pub fn legacy_features(minor: u64) -> BTreeSet<FeatureId> {
    LEGACY_MINORS
        .iter()
        .filter(|(m, _)| *m <= minor)
        .map(|(_, f)| f.id())
        .collect()
}
