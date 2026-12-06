//! The plugin model's pure half (sub-project 8 spec §4, 8A plan Task 2, 8B plan Task 2): the
//! manifest (`finisher-plugin.json`), closed permissions and the risks people see, permission
//! diffs, licence classes, the contribution kinds this host consumes, the Rust validation of a
//! manifest against the files of its package, the plugin protocol's types ([`protocol`]) and
//! the command argument schema subset ([`schema_subset`], from the leaf crate
//! `fin-schema-subset`), and the customisation model's kernel key table and alias kinds
//! ([`customise`], 8I plan Task 1) with its layer documents and contributions (Task 2).
//!
//! No I/O, clock, environment or randomness: package files come in through
//! [`validate::PackageFiles`], and the checks of contributed content (font catalogs, caption
//! styles) that need other crates come in through [`validate::ContentChecks`], which
//! `fin-node` implements over `fin-fonts`, `fin-core` and `fin-media` (format templates). Of our crates it depends on
//! `fin-core` (for the ops a command returns) and `fin-schema-subset` only, and it builds for
//! `wasm32-unknown-unknown`.

pub mod approval;
pub mod canonical;
pub mod command_history;
pub mod content_ref;
pub mod contribution;
pub mod customise;
pub mod definitions;
pub mod effect_kinds;
pub mod features;
pub mod handbook;
pub mod icons;
pub mod lenient;
pub mod licence;
pub mod manifest;
pub mod media_types;
pub mod model_info;
pub mod panel;
pub mod permission;
pub mod protocol;
pub mod provenance;
pub mod risk;
pub mod schema;
pub mod stage_abi;
/// The argument and slot schema subset, from its leaf crate (audit PLUG-8).
pub use fin_schema_subset as schema_subset;
pub mod validate;
pub mod workflow;

pub use approval::{Approval, Reapproval, reapproval_reasons, requires_reapproval};
pub use canonical::{CanonicalError, canonical_json, canonical_sha256};
pub use contribution::{
    ContributionKind, HOST_API, Stability, behaviour_changing_key, consumable, host_api,
};
pub use customise::{AliasKind, KERNEL_KEYS, KernelKey};
pub use features::{FeatureId, host_features};
pub use lenient::Lenient;
pub use licence::{LicenceClass, classify, classify_worst, codec_needs_copyleft_rules};
pub use manifest::{
    AnalyzerContribution, COMMAND_CATEGORIES, CaptionStyleContribution, CommandAlias,
    CommandAliasState, CommandAudience, CommandContribution, CommandInput, CommandOutput,
    Contributes, FileCommandContribution, FileDirection, FontCatalogContribution,
    FormatTemplateContribution, HookContribution, IdError, LOCAL_SERVER_PACK, LOCAL_USER_PACK,
    MANIFEST_FILE, MAX_COMMAND_ALIASES, Manifest, ModelFile, ModelRef, Platform, PluginFilter,
    PluginId, PluginKind, ProfileContribution, Publisher, Runtime, SettingContribution,
    SettingScope, SettingType, SlotContribution, SlotOn, SuggestionContribution,
    WorkflowContribution, WorkflowFailPolicy, WorkflowStep, WorkflowStepOn, WorkflowTrigger,
    WorkflowTriggerBase, is_command_category,
};
pub use model_info::{ModelChoiceEvent, ModelEvent, ModelInfo, ModelState};
pub use permission::{
    FsAccess, FsScope, Origin, Permission, PermissionDiff, SecretMode, Widening, diff,
};
pub use risk::{Risk, overall, risks};
pub use schema_subset::{ArgProblem, SchemaSubset, validate_args};
pub use validate::compat::{
    Incompatible, NodeExcluded, PlatformExcluded, incompatible, node_excluded, platform_excluded,
    platform_excluded_signed,
};
pub use validate::{
    ContentChecks, Invalid, MAX_MANIFEST_BYTES, MAX_SETTINGS, MAX_SETTINGS_BYTES, PackageFiles,
    SourceClass, StructuralChecks, ValidateCtx, check_manifest, forbidden_char, property_name_ok,
    settings_worst_case, validate,
};
