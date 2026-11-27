//! The plan of an item's mask list (arch D47, #314; plan arch-vocabularies Task 6 point 6):
//! each enabled entry resolved at the plan's time, in list order, folded by the compositor
//! after the legacy `mask` (sub-project 6 spec §11.3).

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::model::{MaskMode, MatteChannel, ShapeKind};
use crate::time::Rational;

/// One enabled mask list entry at the plan's time.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct MaskLayerPlan {
    pub id: String,
    pub mode: MaskMode,
    /// Timeline px, at least 0 (as [`super::MaskPlan::feather`]).
    pub feather: f64,
    /// Timeline px, −1000…1000 (as [`super::MaskPlan::choke`]).
    pub choke: f64,
    pub invert: bool,
    pub source: MaskSourcePlan,
}

/// Where an entry's coverage comes from, resolved.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(
    tag = "kind",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum MaskSourcePlan {
    /// A `matte` asset read at `time`, by the matte time rule of [`super::MaskPlan::time`].
    Matte { matte: String, time: Rational },
    /// A rectangle or ellipse: `center` and `size` item-normalised over the display box before
    /// crop, `rotation` degrees clockwise, `radius` 0…1 of the shorter half-side.
    Shape {
        shape: ShapeKind,
        center: [f64; 2],
        size: [f64; 2],
        rotation: f64,
        radius: f64,
    },
    /// The composite of `track` in the same timeline instance: its layers are the plan's
    /// `mattes[track]` (the frame's, or the nested instance's).
    Track {
        track: String,
        channel: MatteChannel,
    },
    /// A source kind this build does not know (`name`): it draws nothing, with a layer issue.
    Unknown { name: String },
}
