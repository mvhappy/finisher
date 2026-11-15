//! `media.shaderCache` v1 (sp6 §26.7 answer 8): `finisherd`'s warm-up of the GPU shader cache
//! it shares, read-only, with confined media workers. The worker draws `Compositor::warm`'s
//! synthetic set on a fresh adapter with the driver's cache pointed (by `finisherd`, through
//! Mesa's environment) at its job's `out/`, and ends the adapter before it answers.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use super::GpuAdapter;

/// `media.shaderCache` v1 takes no params, by design: what it writes is native code every
/// confined media worker loads, so nothing a client says may shape it (it is only ever
/// submitted by `finisherd`, as the `system` owner).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ShaderCacheParams {}

/// What the warm-up drew on: the pipelines it built, the adapter (with its driver's identity)
/// and the worker's build. `finisherd` keys the published cache on the adapter, the driver and
/// the build, and warms again only when one of them changes.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct ShaderCacheResult {
    pub pipelines: u32,
    pub adapter: GpuAdapter,
    /// A Mesa driver: it keeps a Fossilize cache, so an empty `out/` is a failure to keep the
    /// current cache over, not a driver without one.
    pub mesa: bool,
    /// The `fin-workers` crate's version.
    pub worker_version: String,
    /// [`RENDER_VERSION`](crate::RENDER_VERSION).
    pub render_version: u32,
    /// The compositor's pipeline set (`fin_compositor::shader_digest`), as `media.capabilities`
    /// reports it in `worker.shaderDigest`.
    pub shader_digest: String,
}
