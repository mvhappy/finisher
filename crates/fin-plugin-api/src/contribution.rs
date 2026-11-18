//! Contribution kinds (spec §4.2) and which of them this host consumes, per host-API minor
//! (8A Decision 4). A kind is accepted only once a batch consumes it; newly consumable kinds
//! bump the host API's minor (spec §3.4).

use schemars::JsonSchema;
use semver::Version;
use serde::{Deserialize, Serialize};

/// The host API this build implements: 1.1 consumes `commands` (8B Decision 14), 1.2 `hooks`
/// (7F Decision 20), 1.3 `formatTemplates` (6E Task 2b), 1.4 `analyzers` (8C Task 15a). The
/// TypeScript host's `PLUGIN_HOST_API` names the same version (a test pins them equal).
pub const HOST_API: (u64, u64, u64) = (1, 4, 0);

pub fn host_api() -> Version {
    Version::new(HOST_API.0, HOST_API.1, HOST_API.2)
}

/// `(minor, schema)`: host API `1.<minor>` serves fin-core model schema `schema`. The model's
/// vocabulary (its closed enums: asset kinds, item kinds, blend modes, …) is part of the host
/// API (owner decision D5, audit PLUG-1): a model schema bump takes the next minor and a row
/// here in the same commit, a plugin that needs what a bump adds declares that minor, and an
/// SDK built against an older schema reads a newer snapshot tolerantly (`fin-plugin-sdk`'s
/// `snapshot`). Rows start where the rule was made (Batch W part 2); hosts 1.0 to 1.3 served
/// schema 7 or older.
pub const MODEL_SCHEMAS: &[(u64, u32)] = &[(4, 7)];

/// Every key of spec §4.2, consumed or not.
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
    Ui,
    AgentProviders,
    Slots,
    Importers,
    Embedders,
}

impl ContributionKind {
    pub const ALL: [ContributionKind; 27] = [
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
        ContributionKind::Ui,
        ContributionKind::AgentProviders,
        ContributionKind::Slots,
        ContributionKind::Importers,
        ContributionKind::Embedders,
    ];

    /// The key in `contributes`.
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
            ContributionKind::Ui => "ui",
            ContributionKind::AgentProviders => "agentProviders",
            ContributionKind::Slots => "slots",
            ContributionKind::Importers => "importers",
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
/// (6E); 1.4 adds analyzers (8C). A newly consumed kind is listed from the minor that adds it.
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
];
