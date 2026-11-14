//! `media.shaderCache` v1 (sp6 §26.7 answer 8): `finisherd`'s warm-up of the GPU shader cache
//! it shares, read-only, with confined media workers. The worker draws `Compositor::warm`'s
//! synthetic set on a fresh adapter with the driver's cache pointed (by `finisherd`, through
//! Mesa's environment) at its job's `out/`, and ends the adapter before it answers.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use super::GpuAdapter;

/// `media.shaderCache` v1 takes no params.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ShaderCacheParams {}

/// What the warm-up drew on: the pipelines it built and the adapter.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct ShaderCacheResult {
    pub pipelines: u32,
    pub adapter: GpuAdapter,
}
