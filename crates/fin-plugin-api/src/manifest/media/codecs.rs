//! The `codecBackends` contribution (pl §10.1; plan 8H Task 27, judge ruling 15): a code
//! plugin's decoders, encoders and demuxers, run as sub-project 6's process codec backend (media
//! §6.5). Checked by `validate` (`validate/codecs.rs`); consumed from the task that advertises
//! `kind:codecBackends` (Task 31). Muxing stays in Rust (arch §12): `mux` is reserved and
//! refused (`muxUnsupported`), never typed into the schema.

use schemars::JsonSchema;
use serde::{Deserialize, Deserializer, Serialize};
use serde_json::Value;

/// The deepest sample a codec entry may declare, in bits.
pub const MAX_BIT_DEPTH: u8 = 16;

/// Chroma subsampling, as the capability report names it (`fin-media` `Chroma`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub enum CodecChroma {
    Mono,
    Yuv420,
    Yuv422,
    Yuv444,
}

/// How far a seek may have to decode, which the `codec` conformance profile holds the backend
/// to (media §13.5).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub enum SeekCost {
    /// Any frame decodes on its own (intra-only codecs).
    Frame,
    /// From the nearest earlier key frame.
    Keyframe,
    /// From the start of the stream.
    Stream,
}

/// What one codec a backend decodes or encodes covers.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct CodecBackendCaps {
    /// The codec, `[a-z][A-Za-z0-9]{0,31}` (`h264`, `vp9`, `proRes`, `opus`).
    pub codec: String,
    /// The codec's profiles it covers, as the codec names them; empty: every profile.
    #[serde(default)]
    pub profiles: Vec<String>,
    /// Bits per sample, 1 to 16, at least one.
    pub bit_depths: Vec<u8>,
    /// At least one.
    pub chroma: Vec<CodecChroma>,
}

/// A codec backend: what it decodes, encodes and demuxes, how it ranks among backends that
/// can do the same, and its own licence. Templates ask for capabilities, never backends
/// (media §9.2).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct CodecBackendContribution {
    /// `[a-z][a-z0-9-]{0,31}`, unique in the plugin.
    pub id: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub decode: Vec<CodecBackendCaps>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub encode: Vec<CodecBackendCaps>,
    /// Containers it demuxes (`mp4`, `webm`), each `[a-z][a-z0-9]{0,15}`; needs `media:file`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub demux: Vec<String>,
    /// Higher first among backends with the same capability.
    #[serde(default)]
    pub priority: i16,
    /// Whether its decoded frames are bit-exact (the conformance profile checks it at T3).
    #[serde(default)]
    pub bit_exact: bool,
    /// Required when it decodes or demuxes.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub seek_cost: Option<SeekCost>,
    /// The backend's own SPDX expression, classed by its worst term: a copyleft or unknown one
    /// needs the copyleft acknowledgement and a registry the owner added.
    pub licence: String,
    /// Reserved (judge ruling 15): present in any form, even `null`, it is refused as
    /// `muxUnsupported`. Never in the schema or serialised.
    #[serde(default, deserialize_with = "present", skip_serializing)]
    #[schemars(skip)]
    pub mux: Option<Value>,
}

/// `Some` whenever the key is present, `null` included.
fn present<'de, D: Deserializer<'de>>(d: D) -> Result<Option<Value>, D::Error> {
    Value::deserialize(d).map(Some)
}
