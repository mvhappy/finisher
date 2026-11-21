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
/// per surface (first-class spec §3.13, §5.3), and are named `ui.<surface>`; `fileCommands`
/// replaced the cut `importers` (§3.11; audit PLUG-6).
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
    AgentProviders,
    Slots,
    FileCommands,
    Embedders,
}

impl ContributionKind {
    pub const ALL: [ContributionKind; 36] = [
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
        ContributionKind::AgentProviders,
        ContributionKind::Slots,
        ContributionKind::FileCommands,
        ContributionKind::Embedders,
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
            ContributionKind::AgentProviders => "agentProviders",
            ContributionKind::Slots => "slots",
            ContributionKind::FileCommands => "fileCommands",
            ContributionKind::Embedders => "embedders",
        }
    }

    pub fn from_key(key: &str) -> Option<ContributionKind> {
        ContributionKind::ALL.into_iter().find(|k| k.key() == key)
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
