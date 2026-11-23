//! The analysis cache's wire values (plan 8C Task 14): what `fin-node`'s `AnalysisCache`
//! answers, here so the TypeScript types are generated (`@finisher/core-types`). The cache
//! itself is the host's (`fin-node`); these are plain data.

use std::collections::BTreeMap;

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use super::artifact::ArtifactRef;
use super::kind::ArtifactKind;
use super::recipe::Recipe;

/// One artifact in the host's analysis cache (`<server-data>/cache/analysis/`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct AnalysisEntry {
    pub artifact: ArtifactRef,
    pub kind: ArtifactKind,
    /// The analyzed source's content fingerprint (the recipe's).
    pub fingerprint: String,
    pub recipe: Recipe,
    /// The artifact file's size.
    pub bytes: u64,
    /// BLAKE3 of the artifact file (lower-case hex).
    pub content_blake3: String,
    /// The input's duration the artifact was validated against.
    pub duration_ms: u64,
    /// Unix ms.
    pub created_at: i64,
    /// Unix ms: eviction is least recently used first.
    pub last_use_at: i64,
}

/// A commit's answer: the entry, and whether the ref was cached already (the first commit wins).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct AnalysisCommitted {
    pub entry: AnalysisEntry,
    pub existed: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct AnalysisCacheStatus {
    pub entries: u64,
    pub bytes: u64,
    /// `analysis.cacheMaxGiB` in bytes (default 2 GiB).
    pub cap_bytes: u64,
    /// Entries held by at least one pin.
    pub pinned: u64,
    /// Entries per kind (kinds with none left out).
    pub by_kind: BTreeMap<String, u64>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct AnalysisGcResult {
    pub evicted: u64,
    pub freed_bytes: u64,
    /// What the cache holds after.
    pub bytes: u64,
}
