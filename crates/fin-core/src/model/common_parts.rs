//! The parts every item kind may carry beside its body: effects, the mask and the item's own
//! audio (moved out of `item.rs` with schema 9's generator member; no wire change).

use std::collections::BTreeMap;

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::model::item::ParamValue;
use crate::model::{is_false, is_true, is_zero, is_zero_time};
use crate::time::Rational;

/// One effect of an item (`fx<n>`, addressed as `(item, effect)`); `params` is sparse.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct Effect {
    pub id: String,
    pub kind: String,
    #[serde(default = "yes", skip_serializing_if = "is_true")]
    pub enabled: bool,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub params: BTreeMap<String, ParamValue>,
}

fn yes() -> bool {
    true
}

impl Effect {
    /// Every id the effect carries, mutably: its own and the assets its params name.
    pub fn refs_mut(&mut self) -> Vec<&mut String> {
        let mut out = vec![&mut self.id];
        out.extend(self.params.values_mut().filter_map(ParamValue::asset_mut));
        out
    }

    /// The ids [`Effect::refs_mut`] lists.
    pub fn ids(&self) -> Vec<&str> {
        let mut out = vec![self.id.as_str()];
        out.extend(self.params.values().filter_map(ParamValue::asset));
        out
    }
}

/// A matte that masks the item.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct Mask {
    /// A `matte` asset id (schema 7). An older free string that names no asset stays as it is
    /// and renders `MATTE_MISSING` until relinked (plan 6D Decision 2).
    pub matte: String,
    #[serde(default, skip_serializing_if = "is_zero")]
    pub feather: f64,
    #[serde(default, skip_serializing_if = "is_zero")]
    pub choke: f64,
    #[serde(default, skip_serializing_if = "is_false")]
    pub invert: bool,
}

/// The item's own audio: gain in dB, pan in −1…1, fades in seconds. A fade's offset
/// (schema 4) places its window past the item's edge: the fade-in runs over
/// `[start − fadeInOffset, start − fadeInOffset + fadeIn)`, the fade-out over
/// `[end + fadeOutOffset − fadeOut, end + fadeOutOffset)`, and only the part inside the item
/// sounds. A split sets them so each half keeps the original envelope (spec §5.13).
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct AudioParams {
    #[serde(default, skip_serializing_if = "is_zero")]
    pub gain: f64,
    #[serde(default, skip_serializing_if = "is_zero")]
    pub pan: f64,
    #[serde(default, skip_serializing_if = "is_zero_time")]
    pub fade_in: Rational,
    #[serde(default, skip_serializing_if = "is_zero_time")]
    pub fade_out: Rational,
    #[serde(default, skip_serializing_if = "is_zero_time")]
    pub fade_in_offset: Rational,
    #[serde(default, skip_serializing_if = "is_zero_time")]
    pub fade_out_offset: Rational,
}
