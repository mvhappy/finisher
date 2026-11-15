//! What a render returns.

use fin_core::eval::ItemKind;
use fin_media::Size;
use serde::{Deserialize, Serialize};
use serde_json::Value;

/// A layer (or an effect or mask on a drawn layer) the compositor left out (spec §2.7).
/// `drawn` (6D) says whether the layer itself is in the frame: `true` for every part a drawn
/// layer is drawn without (an effect or mask whose stage has not landed, `LUT_INVALID`,
/// `MATTE_MISSING`, `COLOUR_PROFILE_UNSUPPORTED`, …); `false`, absent in JSON, when the layer
/// is missing from the frame (its one skip).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Skipped {
    pub item: String,
    pub kind: ItemKind,
    pub code: String,
    pub details: Value,
    #[serde(default, skip_serializing_if = "is_false")]
    pub drawn: bool,
}

fn is_false(b: &bool) -> bool {
    !*b
}

/// An 8-bit RGBA frame (alpha 255) and what was left out of it.
#[derive(Debug, Clone, PartialEq)]
pub struct RenderOutput {
    pub size: Size,
    pub rgba8: Vec<u8>,
    pub skipped: Vec<Skipped>,
}
