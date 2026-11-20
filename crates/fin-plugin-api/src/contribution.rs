//! Contribution kinds (spec §4.2) and which of them this host consumes, per host-API minor
//! (8A Decision 4). A kind is accepted only once a batch consumes it; newly consumable kinds
//! bump the host API's minor (spec §3.4).

use schemars::JsonSchema;
use semver::Version;
use serde::{Deserialize, Serialize};

/// The host API this build implements: 1.1 consumes `commands` (8B Decision 14), 1.2 `hooks`
/// (7F Decision 20), 1.3 `formatTemplates` (6E Task 2b), 1.4 `analyzers` (8C Task 15a), 1.5
/// model schema 8 (`asset.update`, 7G Task 9; no new kind), 1.6 a format template's `video.encoder` (6E Task
/// 32). The TypeScript host's
/// `PLUGIN_HOST_API` names the same version (a test pins them equal).
pub const HOST_API: (u64, u64, u64) = (1, 6, 0);

pub fn host_api() -> Version {
    Version::new(HOST_API.0, HOST_API.1, HOST_API.2)
}

/// `(minor, schema)`: from host API `1.<minor>` on, the host serves fin-core model schema
/// `schema`, until the next row. The model's vocabulary (its closed enums: asset kinds, item
/// kinds, blend modes, …) is part of the host API (owner decision D5, audit PLUG-1): a model
/// schema bump takes the next minor and a row here in the same commit, a minor that bumps no
/// schema adds no row, a plugin that needs what a bump adds declares that minor, and an SDK built
/// against an older schema reads a newer snapshot by whole entities (`fin-plugin-sdk`'s
/// `snapshot`). Rows start where the rule was made (Batch W part 2); hosts 1.0 to 1.3 served
/// schema 7 or older.
pub const MODEL_SCHEMAS: &[(u64, u32)] = &[(4, 7), (5, 8)];

/// The model schema host API `1.<minor>` serves by `table` (a [`MODEL_SCHEMAS`]): the schema of
/// the last row at or below `minor`; `None` below the first row.
pub fn model_schema(table: &[(u64, u32)], minor: u64) -> Option<u32> {
    table
        .iter()
        .take_while(|(m, _)| *m <= minor)
        .last()
        .map(|(_, schema)| *schema)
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

/// The kinds a host implementing `host_api` consumes. Host API 1.0: font catalogs and
/// caption styles (8A); 1.1 adds commands (8B); 1.2 adds hooks (7F); 1.3 adds format templates
/// (6E); 1.4 adds analyzers (8C); 1.5 adds none (a model schema bump);
/// 1.6 adds no kind, only a template field (6E Task 32). A newly consumed kind
/// is listed from the minor that adds it.
pub fn consumable(host_api: &Version) -> &'static [ContributionKind] {
    const V1_0: &[ContributionKind] = &[
        ContributionKind::FontCatalogs,
        ContributionKind::CaptionStyles,
    ];
    const V1_1: &[ContributionKind] = &[
        ContributionKind::FontCatalogs,
        ContributionKind::CaptionStyles,
        ContributionKind::Commands,
    ];
    const V1_2: &[ContributionKind] = &[
        ContributionKind::FontCatalogs,
        ContributionKind::CaptionStyles,
        ContributionKind::Commands,
        ContributionKind::Hooks,
    ];
    const V1_3: &[ContributionKind] = &[
        ContributionKind::FontCatalogs,
        ContributionKind::CaptionStyles,
        ContributionKind::Commands,
        ContributionKind::Hooks,
        ContributionKind::FormatTemplates,
    ];
    const V1_4: &[ContributionKind] = &[
        ContributionKind::FontCatalogs,
        ContributionKind::CaptionStyles,
        ContributionKind::Commands,
        ContributionKind::Hooks,
        ContributionKind::FormatTemplates,
        ContributionKind::Analyzers,
    ];
    match (host_api.major, host_api.minor) {
        (1, 0) => V1_0,
        (1, 1) => V1_1,
        (1, 2) => V1_2,
        (1, 3) => V1_3,
        (1, _) => V1_4,
        _ => &[],
    }
}

/// Something a manifest can use that a host-API minor after 1.0 added (audit PLUG-4): a
/// contribution kind, or a field of one (named `kind[].field`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Feature {
    Kind(ContributionKind),
    Field(&'static str),
}

impl Feature {
    pub fn name(self) -> &'static str {
        match self {
            Feature::Kind(k) => k.key(),
            Feature::Field(f) => f,
        }
    }
}

/// `(minor, feature)`: host API `1.<minor>` is the first that serves `feature`. A batch that
/// adds a kind or a field in a minor lists it here in the same commit as [`consumable`]; a
/// manifest using it must declare a `hostApi` that admits no older host (`hostApiTooLow`).
pub const FEATURES: &[(u64, Feature)] = &[
    (1, Feature::Kind(ContributionKind::Commands)),
    (2, Feature::Kind(ContributionKind::Hooks)),
    (3, Feature::Field("hooks[].onTimeout")),
    (3, Feature::Kind(ContributionKind::FormatTemplates)),
    (4, Feature::Kind(ContributionKind::Analyzers)),
    (6, Feature::Field("formatTemplates[].video.encoder")),
];
