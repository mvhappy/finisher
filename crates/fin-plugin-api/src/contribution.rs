//! Contribution kinds (spec §4.2) and which of them this host consumes: a kind is accepted only
//! once a batch consumes it, which adds its `kind:` feature id to the host's table
//! ([`crate::features::HOST_FEATURES`], arch D39).

use std::collections::BTreeSet;

use schemars::JsonSchema;
use semver::Version;
use serde::{Deserialize, Serialize};

use crate::features::{Feature, FeatureId};

/// The host API this build implements, 1.6.0 for the rest of 1.x (arch D39, #300): 1.1 consumed
/// `commands` (8B Decision 14), 1.2 `hooks` (7F Decision 20), 1.3 `formatTemplates` (6E Task
/// 2b), 1.4 `analyzers` (8C Task 15a), 1.5 model schema 8 (`asset.update`, 7G Task 9), 1.6 a
/// format template's `video.encoder` (6E Task 32). From here an additive step adds a feature id
/// ([`crate::features`]), never a minor; a removal is 2.0. The TypeScript host's
/// `PLUGIN_HOST_API` names the same version (a test pins them equal).
pub const HOST_API: (u64, u64, u64) = (1, 6, 0);

pub fn host_api() -> Version {
    Version::new(HOST_API.0, HOST_API.1, HOST_API.2)
}

/// Every key of spec §4.2, consumed or not. The UI kinds sit under `contributes.ui`, one key
/// per surface (first-class spec §3.13, §5.3), and are named `ui.<surface>`; two are sub-kinds
/// inside their parent's key (8K Decision 1): `ui.overlays.clip` is `contributes.ui.overlays.clip`
/// and `ui.surfaces.cards` is `contributes.ui.surfaces.cards`. `fileCommands` replaced the cut
/// `importers` (§3.11; audit PLUG-6).
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, JsonSchema,
)]
#[serde(rename_all = "camelCase")]
pub enum ContributionKind {
    FontCatalogs,
    CaptionStyles,
    Commands,
    Hooks,
    Skills,
    Prompts,
    Roles,
    Rubrics,
    Analyzers,
    Providers,
    CodecBackends,
    MatteProducers,
    AudioProcessors,
    Luts,
    Effects,
    Transitions,
    /// Generator items' shaders (fc §3.3, arch D47; plan 8H Task 2).
    Generators,
    LottieTemplates,
    FormatTemplates,
    ExportPresets,
    QaProfiles,
    DuckingRules,
    EditPresets,
    #[serde(rename = "ui.surfaces")]
    UiSurfaces,
    #[serde(rename = "ui.inspectors")]
    UiInspectors,
    #[serde(rename = "ui.overlays")]
    UiOverlays,
    #[serde(rename = "ui.railItems")]
    UiRailItems,
    #[serde(rename = "ui.menus")]
    UiMenus,
    #[serde(rename = "ui.keybindings")]
    UiKeybindings,
    #[serde(rename = "ui.keymaps")]
    UiKeymaps,
    #[serde(rename = "ui.themes")]
    UiThemes,
    #[serde(rename = "ui.layouts")]
    UiLayouts,
    #[serde(rename = "ui.panels")]
    UiPanels,
    #[serde(rename = "ui.handles")]
    UiHandles,
    #[serde(rename = "ui.tools")]
    UiTools,
    #[serde(rename = "ui.overlays.clip")]
    UiOverlaysClip,
    #[serde(rename = "ui.editors")]
    UiEditors,
    #[serde(rename = "ui.surfaces.cards")]
    UiSurfacesCards,
    AgentProviders,
    Slots,
    FileCommands,
    Embedders,
    /// A plugin's own settings (first-class §3.12, 8I).
    Settings,
    /// Switchable fragments of customisation (§4.7, 8I).
    Profiles,
    /// Values and aliases proposed for a person's `user` layer (§3.5, 8I).
    Suggestions,
    /// Declarative step sequences over server-side commands (fc §3.9, plan 8L).
    Workflows,
}

impl ContributionKind {
    pub const ALL: [ContributionKind; 46] = [
        ContributionKind::FontCatalogs,
        ContributionKind::CaptionStyles,
        ContributionKind::Commands,
        ContributionKind::Hooks,
        ContributionKind::Skills,
        ContributionKind::Prompts,
        ContributionKind::Roles,
        ContributionKind::Rubrics,
        ContributionKind::Analyzers,
        ContributionKind::Providers,
        ContributionKind::CodecBackends,
        ContributionKind::MatteProducers,
        ContributionKind::AudioProcessors,
        ContributionKind::Luts,
        ContributionKind::Effects,
        ContributionKind::Transitions,
        ContributionKind::Generators,
        ContributionKind::LottieTemplates,
        ContributionKind::FormatTemplates,
        ContributionKind::ExportPresets,
        ContributionKind::QaProfiles,
        ContributionKind::DuckingRules,
        ContributionKind::EditPresets,
        ContributionKind::UiSurfaces,
        ContributionKind::UiInspectors,
        ContributionKind::UiOverlays,
        ContributionKind::UiRailItems,
        ContributionKind::UiMenus,
        ContributionKind::UiKeybindings,
        ContributionKind::UiKeymaps,
        ContributionKind::UiThemes,
        ContributionKind::UiLayouts,
        ContributionKind::UiPanels,
        ContributionKind::UiHandles,
        ContributionKind::UiTools,
        ContributionKind::UiOverlaysClip,
        ContributionKind::UiEditors,
        ContributionKind::UiSurfacesCards,
        ContributionKind::AgentProviders,
        ContributionKind::Slots,
        ContributionKind::FileCommands,
        ContributionKind::Embedders,
        ContributionKind::Settings,
        ContributionKind::Profiles,
        ContributionKind::Suggestions,
        ContributionKind::Workflows,
    ];

    /// The key in `contributes`; a UI kind's is `ui.<surface>`, its key in `contributes.ui`.
    pub fn key(self) -> &'static str {
        match self {
            ContributionKind::FontCatalogs => "fontCatalogs",
            ContributionKind::CaptionStyles => "captionStyles",
            ContributionKind::Commands => "commands",
            ContributionKind::Hooks => "hooks",
            ContributionKind::Skills => "skills",
            ContributionKind::Prompts => "prompts",
            ContributionKind::Roles => "roles",
            ContributionKind::Rubrics => "rubrics",
            ContributionKind::Analyzers => "analyzers",
            ContributionKind::Providers => "providers",
            ContributionKind::CodecBackends => "codecBackends",
            ContributionKind::MatteProducers => "matteProducers",
            ContributionKind::AudioProcessors => "audioProcessors",
            ContributionKind::Luts => "luts",
            ContributionKind::Effects => "effects",
            ContributionKind::Transitions => "transitions",
            ContributionKind::Generators => "generators",
            ContributionKind::LottieTemplates => "lottieTemplates",
            ContributionKind::FormatTemplates => "formatTemplates",
            ContributionKind::ExportPresets => "exportPresets",
            ContributionKind::QaProfiles => "qaProfiles",
            ContributionKind::DuckingRules => "duckingRules",
            ContributionKind::EditPresets => "editPresets",
            ContributionKind::UiSurfaces => "ui.surfaces",
            ContributionKind::UiInspectors => "ui.inspectors",
            ContributionKind::UiOverlays => "ui.overlays",
            ContributionKind::UiRailItems => "ui.railItems",
            ContributionKind::UiMenus => "ui.menus",
            ContributionKind::UiKeybindings => "ui.keybindings",
            ContributionKind::UiKeymaps => "ui.keymaps",
            ContributionKind::UiThemes => "ui.themes",
            ContributionKind::UiLayouts => "ui.layouts",
            ContributionKind::UiPanels => "ui.panels",
            ContributionKind::UiHandles => "ui.handles",
            ContributionKind::UiTools => "ui.tools",
            ContributionKind::UiOverlaysClip => "ui.overlays.clip",
            ContributionKind::UiEditors => "ui.editors",
            ContributionKind::UiSurfacesCards => "ui.surfaces.cards",
            ContributionKind::AgentProviders => "agentProviders",
            ContributionKind::Slots => "slots",
            ContributionKind::FileCommands => "fileCommands",
            ContributionKind::Embedders => "embedders",
            ContributionKind::Settings => "settings",
            ContributionKind::Profiles => "profiles",
            ContributionKind::Suggestions => "suggestions",
            ContributionKind::Workflows => "workflows",
        }
    }

    pub fn from_key(key: &str) -> Option<ContributionKind> {
        ContributionKind::ALL.into_iter().find(|k| k.key() == key)
    }

    /// Whether the host may change the kind in a minor (fc §3.14's stability marks). Every
    /// `ui.*` kind is [`Stability::Preview`] (owner decision 2026-11-28, fc §14.0 Q6) for the
    /// first year after the first stable SDK; promoting one needs a recorded decision.
    pub fn stability(self) -> Stability {
        if self.key().starts_with("ui.") {
            Stability::Preview
        } else {
            Stability::Stable
        }
    }

    /// Content that steers agents: medium risk, never auto-updated, and any change to it is
    /// a widening (spec §4.2, §4.3, §5.3).
    pub fn agent_facing(self) -> bool {
        matches!(
            self,
            ContributionKind::Skills
                | ContributionKind::Prompts
                | ContributionKind::Roles
                | ContributionKind::Rubrics
        )
    }

    /// Content that changes what a person's switch or a policy does (first-class §4.7 rule 1):
    /// an update that adds or changes it is a widening and never automatic, as for
    /// [`Self::agent_facing`] content.
    pub fn behaviour_changing(self) -> bool {
        matches!(
            self,
            ContributionKind::Profiles
                | ContributionKind::Suggestions
                | ContributionKind::UiKeymaps
                | ContributionKind::QaProfiles
                | ContributionKind::Workflows
        )
    }
}

/// Whether the `contributes` key `key` is behaviour-changing content.
pub fn behaviour_changing_key(key: &str) -> bool {
    ContributionKind::from_key(key).is_some_and(ContributionKind::behaviour_changing)
}

/// A contribution kind's stability mark (fc §3.14): a manifest contributing a `preview` kind
/// lists it in its `preview` key, and its install plan warns `previewApi {kinds}`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub enum Stability {
    /// Covered by the one-major-back promise (fc §7.5).
    Stable,
    /// May change in a minor.
    Preview,
}

/// The kinds a host announcing `features` consumes: those whose `kind:` id it has, in
/// [`ContributionKind::ALL`]'s order (an older host is modelled by
/// [`crate::features::legacy_features`]).
pub fn consumable(features: &BTreeSet<FeatureId>) -> Vec<ContributionKind> {
    ContributionKind::ALL
        .into_iter()
        .filter(|k| features.contains(&Feature::Kind(*k).id()))
        .collect()
}
