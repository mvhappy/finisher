//! The structural edits' `resolved` parts (arch D54 outputs, #325 Task 4b): `asset`, `clip`,
//! `image`, `graphic`, `item`, `transition`, `track`, `timeline`, `marker` and `bin`, as their
//! `plan` functions build them, each the step's part of the shared write answer
//! ([`crate::commands::edit::out::WriteOutput`]). A value the commit cannot tell is `null`
//! (`echo.rs`): such fields are nullable. Values of the project model are `fin_core`'s types; a
//! `ParamValue` (a set's value, a slot's) is a stored type (#740).

use std::collections::BTreeMap;

use fin_core::{AssetKind, Edge, Rational};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

/// One structural edit's `resolved` part.
macro_rules! resolved {
    ($($(#[$doc:meta])* $name:ident { $($body:tt)* })*) => {$(
        $(#[$doc])*
        #[derive(Debug, Serialize, Deserialize, JsonSchema)]
        #[serde(rename_all = "camelCase", deny_unknown_fields)]
        pub struct $name { $($body)* }
    )*};
}
pub(crate) use resolved;

resolved! {
    /// A split an insert or `item split` made: the item cut, where (`cutOffset`, from its
    /// start) and the right part's id.
    Split {
        pub item: String,
        pub cut_offset: Rational,
        pub id: String,
    }

    /// A clip's linked audio leg.
    AudioLeg {
        pub track: String,
        pub id: String,
    }

    /// `asset.add`: the probe's path, kind and length, `location` (the root and path the record
    /// names, schema 9, arch D40) and `placed` (a workspace file the server copied into
    /// `assets/`).
    AssetAdd {
        pub path: String,
        pub kind: AssetKind,
        #[serde(default)]
        pub location: Option<fin_core::AssetLocation>,
        #[serde(default)]
        pub duration: Option<Rational>,
        #[serde(default)]
        pub placed: Option<Placed>,
    }

    /// `asset.update`: `asset.add`'s part for the new file, the asset, and `fontsMoved` when
    /// the update re-pointed font pins.
    AssetUpdate {
        pub asset: String,
        pub path: String,
        pub kind: AssetKind,
        #[serde(default)]
        pub location: Option<fin_core::AssetLocation>,
        #[serde(default)]
        pub duration: Option<Rational>,
        #[serde(default)]
        pub placed: Option<Placed>,
        #[serde(default)]
        pub fonts_moved: Option<FontsMoved>,
    }

    /// What `asset.probe` placed (`crate::probed::Placed`).
    Placed {
        pub path: String,
        pub blake3: String,
        pub copied: bool,
    }

    /// The pins an `asset.update` re-pointed, and whether their glyph metrics changed.
    FontsMoved {
        pub keys: Vec<String>,
        pub metrics: String,
        pub note: String,
    }

    /// `asset.move`.
    AssetMove {
        pub asset: String,
        #[serde(deserialize_with = "crate::registry_output::nullable")]
        #[schemars(required, transform = crate::registry_output::or_null)]
        pub bin: Option<String>,
    }

    /// `asset.remove`.
    AssetRemove {
        pub asset: String,
    }

    /// `clip.insert`: where it went, its source range, the splits an overwrite made first and
    /// the linked audio leg.
    ClipInsert {
        pub track: String,
        #[serde(deserialize_with = "crate::registry_output::nullable")]
        #[schemars(required, transform = crate::registry_output::or_null)]
        pub at: Option<Rational>,
        pub asset: String,
        #[serde(rename = "in")]
        #[serde(deserialize_with = "crate::registry_output::nullable")]
        #[schemars(required, transform = crate::registry_output::or_null)]
        pub source_in: Option<Rational>,
        #[serde(deserialize_with = "crate::registry_output::nullable")]
        #[schemars(required, transform = crate::registry_output::or_null)]
        pub duration: Option<Rational>,
        #[serde(deserialize_with = "crate::registry_output::nullable")]
        #[schemars(required, transform = crate::registry_output::or_null)]
        pub out: Option<Rational>,
        pub mode: String,
        #[serde(default)]
        pub split: Option<Split>,
        #[serde(default)]
        pub splits: Option<Vec<Split>>,
        #[serde(default)]
        pub audio: Option<AudioLeg>,
        #[serde(default)]
        pub link: Option<String>,
    }

    /// `clip.trim`: the edge moved and where it is now.
    ClipTrim {
        pub clip: String,
        pub edge: Edge,
        pub delta: Rational,
        pub mode: String,
        #[serde(deserialize_with = "crate::registry_output::nullable")]
        #[schemars(required, transform = crate::registry_output::or_null)]
        pub edge_position: Option<Rational>,
    }

    /// `clip.delete`.
    ClipDelete {
        pub clip: String,
        pub mode: String,
    }

    /// `image.insert`.
    ImageInsert {
        pub track: String,
        #[serde(deserialize_with = "crate::registry_output::nullable")]
        #[schemars(required, transform = crate::registry_output::or_null)]
        pub at: Option<Rational>,
        pub asset: String,
        #[serde(deserialize_with = "crate::registry_output::nullable")]
        #[schemars(required, transform = crate::registry_output::or_null)]
        pub duration: Option<Rational>,
        pub mode: String,
        #[serde(default)]
        pub split: Option<Split>,
    }

    /// `graphic.insert`: `slots` are the template's values set (`fin_core`'s `ParamValue`).
    GraphicInsert {
        pub track: String,
        #[serde(deserialize_with = "crate::registry_output::nullable")]
        #[schemars(required, transform = crate::registry_output::or_null)]
        pub at: Option<Rational>,
        pub template: String,
        #[serde(deserialize_with = "crate::registry_output::nullable")]
        #[schemars(required, transform = crate::registry_output::or_null)]
        pub duration: Option<Rational>,
        #[serde(default)]
        #[schemars(extend("x-stored" = true))]
        pub slots: Option<BTreeMap<String, fin_core::ParamValue>>,
        pub mode: String,
        #[serde(default)]
        pub split: Option<Split>,
    }

    /// `item.insert` (a nested timeline).
    ItemInsert {
        pub track: String,
        #[serde(deserialize_with = "crate::registry_output::nullable")]
        #[schemars(required, transform = crate::registry_output::or_null)]
        pub at: Option<Rational>,
        pub nested: String,
        #[serde(deserialize_with = "crate::registry_output::nullable")]
        #[schemars(required, transform = crate::registry_output::or_null)]
        pub source_in: Option<Rational>,
        #[serde(deserialize_with = "crate::registry_output::nullable")]
        #[schemars(required, transform = crate::registry_output::or_null)]
        pub duration: Option<Rational>,
        pub mode: String,
        #[serde(default)]
        pub split: Option<Split>,
    }

    /// `item.move`: `items`, the link group moved with it.
    ItemMove {
        pub item: String,
        pub track: String,
        pub at: Rational,
        pub mode: String,
        #[serde(deserialize_with = "crate::registry_output::nullable")]
        #[schemars(required, transform = crate::registry_output::or_null)]
        pub items: Option<Vec<String>>,
    }

    /// `item.split`: the time cut, the cuts made (linked items too) and their link.
    ItemSplit {
        pub item: String,
        #[serde(deserialize_with = "crate::registry_output::nullable")]
        #[schemars(required, transform = crate::registry_output::or_null)]
        pub at: Option<Rational>,
        #[serde(default)]
        pub splits: Option<Vec<Split>>,
        #[serde(default)]
        pub link: Option<String>,
    }

    /// `item.delete`: `items`, the link group deleted with it.
    ItemDelete {
        pub item: String,
        pub mode: String,
        #[serde(deserialize_with = "crate::registry_output::nullable")]
        #[schemars(required, transform = crate::registry_output::or_null)]
        pub items: Option<Vec<String>>,
    }

    /// `item.trim`.
    ItemTrim {
        pub item: String,
        pub edge: Edge,
        pub delta: Rational,
        pub mode: String,
        #[serde(deserialize_with = "crate::registry_output::nullable")]
        #[schemars(required, transform = crate::registry_output::or_null)]
        pub edge_position: Option<Rational>,
        #[serde(deserialize_with = "crate::registry_output::nullable")]
        #[schemars(required, transform = crate::registry_output::or_null)]
        pub items: Option<Vec<String>>,
    }

    /// `item.slip`.
    ItemSlip {
        pub item: String,
        pub delta: Rational,
        #[serde(deserialize_with = "crate::registry_output::nullable")]
        #[schemars(required, transform = crate::registry_output::or_null)]
        pub source_in: Option<Rational>,
    }

    /// `item.slide`.
    ItemSlide {
        pub item: String,
        pub delta: Rational,
        #[serde(deserialize_with = "crate::registry_output::nullable")]
        #[schemars(required, transform = crate::registry_output::or_null)]
        pub start: Option<Rational>,
    }

    /// `item.link`: the link group made.
    ItemLink {
        pub items: Vec<String>,
        pub link: String,
    }

    /// `item.unlink`: the group dissolved and its items.
    ItemUnlink {
        #[serde(deserialize_with = "crate::registry_output::nullable")]
        #[schemars(required, transform = crate::registry_output::or_null)]
        pub group: Option<String>,
        #[serde(deserialize_with = "crate::registry_output::nullable")]
        #[schemars(required, transform = crate::registry_output::or_null)]
        pub items: Option<Vec<String>>,
    }

    /// `transition.set`: the transitions set (the cut's and its linked cuts') and the linked
    /// cuts skipped (not touching).
    TransitionSet {
        pub between: Vec<String>,
        pub kind: String,
        pub duration: Rational,
        pub curve: String,
        #[serde(default)]
        pub transitions: Option<Vec<TransitionMade>>,
        #[serde(default)]
        pub skipped: Option<Vec<TransitionSkipped>>,
    }

    /// One transition `transition.set` made; `updated` when the cut had one already.
    TransitionMade {
        pub id: String,
        pub track: String,
        pub between: Vec<String>,
        #[serde(default)]
        pub updated: Option<bool>,
    }

    /// A linked cut `transition.set` skipped; `reason: "keeps"` when its cut already has a
    /// transition this build cannot replace (a pack's, or one holding params; arch D47).
    TransitionSkipped {
        pub track: String,
        pub between: Vec<String>,
        #[serde(default)]
        pub reason: Option<String>,
    }

    /// `transition.remove`.
    TransitionRemove {
        pub transition: String,
    }

    /// `track.add`: the timeline, and the track's index and name.
    TrackAdd {
        pub timeline: String,
        pub kind: String,
        #[serde(deserialize_with = "crate::registry_output::nullable")]
        #[schemars(required, transform = crate::registry_output::or_null)]
        pub index: Option<usize>,
        #[serde(deserialize_with = "crate::registry_output::nullable")]
        #[schemars(required, transform = crate::registry_output::or_null)]
        pub name: Option<String>,
    }

    /// `track.remove`: `itemsTotal`, how many items went with it.
    TrackRemove {
        pub track: String,
        pub with_items: bool,
        #[serde(deserialize_with = "crate::registry_output::nullable")]
        #[schemars(required, transform = crate::registry_output::or_null)]
        pub items_total: Option<usize>,
    }

    /// `track.move`.
    TrackMove {
        pub track: String,
        pub index: u32,
    }

    /// `track.set`: `value` is `fin_core`'s `ParamValue` (`null` for `--reset`).
    TrackSet {
        pub track: String,
        pub path: String,
        #[serde(deserialize_with = "crate::registry_output::nullable")]
        #[schemars(required, schema_with = "crate::registry_output::stored_or_null::<fin_core::ParamValue>")]
        pub value: Option<fin_core::ParamValue>,
    }

    /// `timeline.add`.
    TimelineAdd {
        pub name: String,
        pub rate: Rational,
        pub resolution: Size,
    }

    /// A frame size in pixels.
    Size {
        pub width: u32,
        pub height: u32,
    }

    /// `timeline.set`: `value` as `track.set`'s.
    TimelineSet {
        pub timeline: String,
        pub path: String,
        #[serde(deserialize_with = "crate::registry_output::nullable")]
        #[schemars(required, schema_with = "crate::registry_output::stored_or_null::<fin_core::ParamValue>")]
        pub value: Option<fin_core::ParamValue>,
    }

    /// `project.set`: `value` as given (`null` for `--reset`).
    ProjectSet {
        pub path: String,
        #[serde(deserialize_with = "crate::registry_output::nullable")]
        #[schemars(required, transform = crate::registry_output::or_null)]
        pub value: Option<String>,
    }

    /// `timeline.remove`.
    TimelineRemove {
        pub timeline: String,
    }

    /// `marker.add`.
    MarkerAdd {
        pub timeline: String,
        pub at: Rational,
        #[serde(deserialize_with = "crate::registry_output::nullable")]
        #[schemars(required, transform = crate::registry_output::or_null)]
        pub duration: Option<Rational>,
        pub label: String,
        #[serde(deserialize_with = "crate::registry_output::nullable")]
        #[schemars(required, transform = crate::registry_output::or_null)]
        pub color: Option<String>,
    }

    /// `marker.set`: `value` as `track.set`'s.
    MarkerSet {
        pub marker: String,
        pub path: String,
        #[serde(deserialize_with = "crate::registry_output::nullable")]
        #[schemars(required, schema_with = "crate::registry_output::stored_or_null::<fin_core::ParamValue>")]
        pub value: Option<fin_core::ParamValue>,
    }

    /// `marker.remove`.
    MarkerRemove {
        pub marker: String,
    }

    /// `bin.add`.
    BinAdd {
        pub name: String,
        #[serde(deserialize_with = "crate::registry_output::nullable")]
        #[schemars(required, transform = crate::registry_output::or_null)]
        pub parent: Option<String>,
    }

    /// `bin.move`.
    BinMove {
        pub bin: String,
        #[serde(deserialize_with = "crate::registry_output::nullable")]
        #[schemars(required, transform = crate::registry_output::or_null)]
        pub parent: Option<String>,
    }

    /// `bin.remove`.
    BinRemove {
        pub bin: String,
    }
}
