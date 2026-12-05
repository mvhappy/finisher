//! The customisation model's closed vocabulary (first-class spec §4.3, 8I plan Task 1): the
//! kernel key table ([`keys`]) and the names it uses ([`names`]: key names, alias kinds and
//! their flags, capabilities, `ref` values) and the layer documents and project file ([`doc`],
//! Task 2). Pure data and shape checks; the layers and the
//! resolvers that read them are finisherd's (`src/customise/`).
//!
//! The table reaches TypeScript and the docs through the schema export: fin-store's
//! `export_schema` writes [`export`] as the schema's root `x-customise`, and the mirror emitter
//! `scripts/registries/customise-keys.mjs` writes `packages/contracts/src/generated/
//! customise-keys.ts` and `docs/reference/customise-keys.md` from it (`pnpm regen`).

pub mod doc;
pub mod keys;
pub mod names;

use schemars::JsonSchema;
use serde::Serialize;

pub use doc::{ActiveProfiles, CustomiseDoc, ProjectCustomise, ProjectPlugins};
pub use keys::{
    INLINE_DOCUMENT_MAX_DEPTH, InlineKind, KERNEL_KEYS, KernelKey, KeyDefault, KeyParam,
    KeyValueType, PERSONAL_VALUE_MAX_BYTES, PrecedenceClass, check_alias, check_value, checked,
    kernel_key, key_capability,
};
pub use names::{
    AliasKind, AliasKindRow, CAPABILITY_PATTERNS, Capability, CapabilityPattern, KEY_NAME_REGEX,
    LANGUAGE_TAG_MAX_BYTES, Modality, ValueProblem, alias_kind, check_alias_target, check_model_id,
    check_ref, is_key_name, is_language_tag, is_short_name,
};

/// The version of [`CustomiseExport`]'s shape; the mirror emitter refuses another.
pub const EXPORT_VERSION: u32 = 1;

/// Everything the TypeScript mirror and the reference page are generated from.
#[derive(Debug, Clone, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct CustomiseExport {
    pub version: u32,
    pub key_name_pattern: &'static str,
    pub capabilities: &'static [CapabilityPattern],
    pub modalities: &'static [Modality],
    pub keys: &'static [KernelKey],
    pub alias_kinds: Vec<AliasKindRow>,
}

/// The table as the schema export carries it (`x-customise`).
pub fn export() -> CustomiseExport {
    CustomiseExport {
        version: EXPORT_VERSION,
        key_name_pattern: KEY_NAME_REGEX,
        capabilities: &CAPABILITY_PATTERNS,
        modalities: &Modality::ALL,
        keys: KERNEL_KEYS,
        alias_kinds: AliasKind::ALL.into_iter().map(AliasKind::row).collect(),
    }
}
