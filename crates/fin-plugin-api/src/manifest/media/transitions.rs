//! A pack transition (pl §10.4 point 4, judge ruling 1): side A, the outgoing composite, and side B,
//! the incoming one, bound by role; every pass `same`, so `mix(side_a, side_b, progress)` is a
//! dissolve.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use super::{AssetInput, PackParam, PinnedRole, ShaderEntry, StagePassContribution, StaticTexture};

/// A `transitions` entry.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct TransitionContribution {
    /// The bare kind, `[a-z][A-Za-z0-9]{0,63}`, not `crossfade` or `dissolve`; unique among the pack's shader kinds.
    pub kind: String,
    /// The package path of the WGSL module, written against `stage_abi_1.wgsl`.
    pub wgsl: String,
    /// Its parameters, one `vec4f` slot each from byte 64 of binding 0, in this order.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub params: Vec<PackParam>,
    /// `1`: stage ABI 1.
    pub stage_abi: u32,
    /// At most 8, every one `same`; one `same` pass at `main` when absent.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub passes: Option<Vec<StagePassContribution>>,
    /// At most 4 PNGs, 4,096² each and 64 MiB decoded in all.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub textures: Vec<StaticTexture>,
    /// At most 4, each naming an `assetRef` parameter.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub inputs: Vec<AssetInput>,
}

impl ShaderEntry for TransitionContribution {
    fn role(&self) -> PinnedRole {
        PinnedRole::Transition
    }
    fn kind(&self) -> &str {
        &self.kind
    }
    fn wgsl(&self) -> &str {
        &self.wgsl
    }
    fn stage_abi(&self) -> u32 {
        self.stage_abi
    }
    fn params(&self) -> &[PackParam] {
        &self.params
    }
    fn passes(&self) -> Option<&[StagePassContribution]> {
        self.passes.as_deref()
    }
    fn textures(&self) -> &[StaticTexture] {
        &self.textures
    }
    fn inputs(&self) -> &[AssetInput] {
        &self.inputs
    }
}
