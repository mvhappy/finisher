//! A pack effect (pl §10.4): a stage in a layer's chain, reading the stage's input (`input`) and the
//! chain's input (`chain`).

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use super::{AssetInput, PackParam, PinnedRole, ShaderEntry, StagePassContribution, StaticTexture};

/// An `effects` entry.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct EffectContribution {
    /// The bare kind, `[a-z][A-Za-z0-9]{0,63}`, not a built-in reserved at the lowest host the pack admits; unique among the pack's shader kinds.
    pub kind: String,
    /// The package path of the WGSL module, written against `stage_abi_1.wgsl`.
    pub wgsl: String,
    /// Its parameters, one `vec4f` slot each from byte 64 of binding 0, in this order.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub params: Vec<PackParam>,
    /// `1`: stage ABI 1.
    pub stage_abi: u32,
    /// At most 8, each `same` or `{"level": k}`; one `same` pass at `main` when absent.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub passes: Option<Vec<StagePassContribution>>,
    /// Output larger than the layer: a fixed pad, or the `number` parameter that gives it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bounds: Option<EffectBounds>,
    /// At most 4 PNGs, 4,096² each and 64 MiB decoded in all.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub textures: Vec<StaticTexture>,
    /// At most 4, each naming an `assetRef` parameter.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub inputs: Vec<AssetInput>,
}

impl ShaderEntry for EffectContribution {
    fn role(&self) -> PinnedRole {
        PinnedRole::Effect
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

/// How far an effect draws past its layer, in timeline pixels per side (pl §10.4): `pad`, or
/// `padParam`, a `number` parameter whose value is the pad. At most 512 either way.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct EffectBounds {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pad: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pad_param: Option<String>,
}
