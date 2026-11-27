//! An item's masks (arch D47, #314; plan arch-vocabularies Task 6): the legacy single
//! [`Mask`] (schema 7, a `matte` asset) and, beside it (schema 12, an additive step), the list
//! `Common.masks` of [`MaskEntry`]s, each `mk<n>` with a kind-tagged [`MaskSource`]:
//!
//! - `{kind: "matte", matte}`: a `matte` asset, read at the matte time rule of the legacy mask;
//! - `{kind: "shape", shape, center, size, rotation?, radius?}`: a rectangle (corners rounded
//!   by `radius`, 0…1 of the shorter half-side) or an ellipse, `center` and `size`
//!   item-normalised over the item's display box before crop (values outside 0…1 allowed),
//!   `rotation` in degrees;
//! - `{kind: "track", track, channel}`: the composite of another video track of the item's
//!   timeline at the same time, its `alpha` or its `luma`;
//! - any other kind (a later release's, or a free path): [`MaskSource::Other`], kept as its
//!   JSON, so a record or a restore that holds one still applies; it draws nothing.
//!
//! The layer's mask value is folded over the legacy mask, then the enabled entries in list
//! order, by each entry's [`MaskMode`] (sub-project 6 spec §11.3). `feather`, `choke` and the
//! shape's numbers are animatable under `masks.<mk>.<param>`.

use std::borrow::Cow;

use schemars::{JsonSchema, Schema, SchemaGenerator};
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use serde_json::Value;

use crate::model::{is_default, is_false, is_true, is_zero};

/// A matte that masks the item (the legacy slot: the item's first mask, mode `intersect`).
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

/// How a mask combines with the masks before it (`m` the value so far, `c` its coverage):
/// `intersect` `m·c`, `subtract` `m·(1 − c)`, `add` `m + c − m·c`. The fold starts at 0 when
/// the first mask adds, else at 1.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub enum MaskMode {
    Add,
    Subtract,
    #[default]
    Intersect,
}

impl MaskMode {
    /// The wire name.
    pub fn name(self) -> &'static str {
        match self {
            MaskMode::Add => "add",
            MaskMode::Subtract => "subtract",
            MaskMode::Intersect => "intersect",
        }
    }
}

/// A shape mask's outline.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub enum ShapeKind {
    Rect,
    Ellipse,
}

/// Which value of a track matte's composite masks: its alpha, or the Rec. 709 luma of its
/// premultiplied colour.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub enum MatteChannel {
    Alpha,
    Luma,
}

/// A shape mask (module docs); `rotation` and `radius` are omitted at 0.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct ShapeMask {
    pub shape: ShapeKind,
    /// Item-normalised.
    pub center: [f64; 2],
    /// Item-normalised.
    pub size: [f64; 2],
    /// Degrees, clockwise.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub rotation: f64,
    /// A rectangle's corner radius, 0…1 of the shorter half-side.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub radius: f64,
}

/// Where a mask's coverage comes from (module docs); on the wire an object tagged by `kind`.
#[derive(Debug, Clone, PartialEq)]
pub enum MaskSource {
    Matte {
        matte: String,
    },
    Shape(ShapeMask),
    Track {
        track: String,
        channel: MatteChannel,
    },
    /// A kind this build does not know, kept verbatim (an object with a string `kind`).
    Other(Value),
}

/// Where a mask's coverage comes from, tagged by `kind`: a `matte` asset, a `shape` or a
/// `track` matte. A reader keeps a source of any other kind as it is (it draws nothing).
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(
    tag = "kind",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
enum Known {
    Matte {
        matte: String,
    },
    Shape(ShapeMask),
    Track {
        track: String,
        channel: MatteChannel,
    },
}

/// The source kinds this build knows.
pub const MASK_SOURCE_KINDS: [&str; 3] = ["matte", "shape", "track"];

/// The params of every entry, under `masks.<mk>.`.
pub const MASK_ENTRY_PARAMS: [&str; 5] = ["feather", "choke", "invert", "enabled", "mode"];
/// The params of a shape entry only.
pub const MASK_SHAPE_PARAMS: [&str; 4] = ["center", "size", "rotation", "radius"];

impl MaskSource {
    /// The `kind` tag (an unknown one as written).
    pub fn kind(&self) -> &str {
        match self {
            MaskSource::Matte { .. } => "matte",
            MaskSource::Shape(_) => "shape",
            MaskSource::Track { .. } => "track",
            MaskSource::Other(v) => v.get("kind").and_then(Value::as_str).unwrap_or(""),
        }
    }

    /// The params of an entry with this source (beside [`MASK_ENTRY_PARAMS`]).
    pub fn params(&self) -> &'static [&'static str] {
        match self {
            MaskSource::Shape(_) => &MASK_SHAPE_PARAMS,
            _ => &[],
        }
    }

    /// The ids it names, mutably: a matte's asset, a track matte's track.
    pub fn refs_mut(&mut self) -> Option<&mut String> {
        match self {
            MaskSource::Matte { matte } => Some(matte),
            MaskSource::Track { track, .. } => Some(track),
            MaskSource::Shape(_) | MaskSource::Other(_) => None,
        }
    }

    /// The id [`MaskSource::refs_mut`] gives.
    pub fn id(&self) -> Option<&str> {
        match self {
            MaskSource::Matte { matte } => Some(matte),
            MaskSource::Track { track, .. } => Some(track),
            MaskSource::Shape(_) | MaskSource::Other(_) => None,
        }
    }

    /// The track a track matte reads.
    pub fn track(&self) -> Option<&str> {
        match self {
            MaskSource::Track { track, .. } => Some(track),
            _ => None,
        }
    }
}

impl Serialize for MaskSource {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        let known = match self {
            MaskSource::Matte { matte } => Known::Matte {
                matte: matte.clone(),
            },
            MaskSource::Shape(shape) => Known::Shape(shape.clone()),
            MaskSource::Track { track, channel } => Known::Track {
                track: track.clone(),
                channel: *channel,
            },
            MaskSource::Other(v) => return v.serialize(s),
        };
        known.serialize(s)
    }
}

impl<'de> Deserialize<'de> for MaskSource {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        use serde::de::Error;
        let v = Value::deserialize(d)?;
        let Some(kind) = v.get("kind").and_then(Value::as_str) else {
            return Err(D::Error::custom(
                "a mask source is an object with a string `kind`",
            ));
        };
        if kind.is_empty() {
            return Err(D::Error::custom("a mask source's kind is empty"));
        }
        if !MASK_SOURCE_KINDS.contains(&kind) {
            return Ok(MaskSource::Other(v));
        }
        Ok(match Known::deserialize(v).map_err(D::Error::custom)? {
            Known::Matte { matte } => MaskSource::Matte { matte },
            Known::Shape(shape) => MaskSource::Shape(shape),
            Known::Track { track, channel } => MaskSource::Track { track, channel },
        })
    }
}

impl JsonSchema for MaskSource {
    fn schema_name() -> Cow<'static, str> {
        "MaskSource".into()
    }

    fn json_schema(generator: &mut SchemaGenerator) -> Schema {
        // What this build writes; a reader also keeps any other `kind` (module docs).
        Known::json_schema(generator)
    }
}

fn yes() -> bool {
    true
}

/// One mask of an item's list (`mk<n>`, unique per item; a split copies it with its id).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct MaskEntry {
    pub id: String,
    pub source: MaskSource,
    #[serde(default, skip_serializing_if = "is_default")]
    pub mode: MaskMode,
    /// Timeline px, at least 0.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub feather: f64,
    /// Timeline px, −1000…1000: positive shrinks the edge.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub choke: f64,
    #[serde(default, skip_serializing_if = "is_false")]
    pub invert: bool,
    #[serde(default = "yes", skip_serializing_if = "is_true")]
    pub enabled: bool,
}

/// A mask as `mask.add` gives it: an entry without its id.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct MaskSpec {
    pub source: MaskSource,
    #[serde(default, skip_serializing_if = "is_default")]
    pub mode: MaskMode,
    #[serde(default, skip_serializing_if = "is_zero")]
    pub feather: f64,
    #[serde(default, skip_serializing_if = "is_zero")]
    pub choke: f64,
    #[serde(default, skip_serializing_if = "is_false")]
    pub invert: bool,
    #[serde(default = "yes", skip_serializing_if = "is_true")]
    pub enabled: bool,
}

impl MaskSpec {
    /// The entry `id` of this spec.
    pub fn entry(self, id: String) -> MaskEntry {
        MaskEntry {
            id,
            source: self.source,
            mode: self.mode,
            feather: self.feather,
            choke: self.choke,
            invert: self.invert,
            enabled: self.enabled,
        }
    }
}

impl MaskEntry {
    /// The entry without its id.
    pub fn spec(self) -> MaskSpec {
        MaskSpec {
            source: self.source,
            mode: self.mode,
            feather: self.feather,
            choke: self.choke,
            invert: self.invert,
            enabled: self.enabled,
        }
    }

    /// Every id the entry carries, mutably: its own and its source's.
    pub fn refs_mut(&mut self) -> Vec<&mut String> {
        let mut out = vec![&mut self.id];
        out.extend(self.source.refs_mut());
        out
    }

    /// The ids [`MaskEntry::refs_mut`] lists.
    pub fn ids(&self) -> Vec<&str> {
        let mut out = vec![self.id.as_str()];
        out.extend(self.source.id());
        out
    }

    /// Whether `param` (of `masks.<mk>.<param>`) is one of this entry's.
    pub fn has_param(&self, param: &str) -> bool {
        MASK_ENTRY_PARAMS.contains(&param) || self.source.params().contains(&param)
    }
}

/// The entry and param an item path `masks.<mk>.<param>` names.
pub fn mask_path(path: &str) -> Option<(&str, &str)> {
    path.strip_prefix("masks.")?.split_once('.')
}

/// The keyframe path prefix of entry `mk` (`masks.<mk>.`).
pub fn mask_prefix(mk: &str) -> String {
    format!("masks.{mk}.")
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn known_and_other_sources_round_trip() {
        for v in [
            json!({ "kind": "matte", "matte": "a1" }),
            json!({ "kind": "shape", "shape": "rect", "center": [0.5, 0.5], "size": [1.0, 1.0] }),
            json!({ "kind": "track", "track": "t3", "channel": "alpha" }),
            json!({ "kind": "bezier", "points": [[0, 0]] }),
        ] {
            let s: MaskSource = serde_json::from_value(v.clone()).unwrap();
            assert_eq!(serde_json::to_value(&s).unwrap(), v);
        }
        let other: MaskSource = serde_json::from_value(json!({ "kind": "x", "n": 1 })).unwrap();
        assert_eq!(other.kind(), "x");
        for bad in [
            json!({ "matte": "a1" }),
            json!({ "kind": "" }),
            json!("matte"),
            json!({ "kind": "track", "track": "t3" }),
        ] {
            assert!(serde_json::from_value::<MaskSource>(bad).is_err());
        }
    }

    #[test]
    fn entry_defaults_are_omitted() {
        let e: MaskEntry = serde_json::from_value(
            json!({ "id": "mk1", "source": { "kind": "matte", "matte": "a" } }),
        )
        .unwrap();
        assert!(e.enabled);
        assert_eq!(e.mode, MaskMode::Intersect);
        assert_eq!(
            serde_json::to_value(&e).unwrap(),
            json!({ "id": "mk1", "source": { "kind": "matte", "matte": "a" } })
        );
        assert_eq!(mask_path("masks.mk1.feather"), Some(("mk1", "feather")));
        assert_eq!(mask_path("mask.feather"), None);
    }
}
