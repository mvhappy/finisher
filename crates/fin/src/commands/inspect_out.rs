//! The scoped reads' answers (arch D54 outputs, #325 Task 4b): `track ls`, `asset ls`, `bin
//! ls`, `effect ls` and `mask ls`, as [`super::inspect`] pages them: one page of rows under the
//! command's key, the `total`, the page's `offset`, the exact `next` command (`null` on the
//! last page) and the snapshot's `rev`.

use std::collections::BTreeMap;

use fin_core::{AssetKind, Rational};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use super::super::item::out::resolved;

/// A page of `$row`s under `$key`, plus `$extra` fields.
macro_rules! page {
    ($(#[$doc:meta])* $name:ident, $key:ident: $row:ty $(, $(#[$xdoc:meta])* $extra:ident: $xty:ty)?) => {
        resolved! {
            $(#[$doc])*
            $name {
                pub $key: Vec<$row>,
                pub total: usize,
                pub offset: usize,
                #[serde(deserialize_with = "crate::registry_output::nullable")]
                #[schemars(required, transform = crate::registry_output::or_null)]
                pub next: Option<String>,
                pub rev: u64,
                $($(#[$xdoc])* pub $extra: $xty,)?
            }
        }
    };
}

page!(
    /// `fin track ls`.
    TrackLsOutput, tracks: TrackRow
);
page!(
    /// `fin asset ls`.
    AssetLsOutput, assets: AssetRow
);
page!(
    /// `fin bin ls`: `topLevelAssets`, the assets in no bin.
    BinLsOutput, bins: BinRow, top_level_assets: usize
);
page!(
    /// `fin effect ls`.
    EffectLsOutput, effects: EffectRow
);
page!(
    /// `fin mask ls` (arch D47).
    MaskLsOutput, masks: MaskRow
);

resolved! {
    /// One track, in compositing order: its items, end and flags.
    TrackRow {
        pub id: String,
        pub name: String,
        pub kind: String,
        pub timeline: String,
        pub index: usize,
        pub items_total: usize,
        pub end: Rational,
        pub mute: bool,
        pub solo: bool,
        pub lock: bool,
        pub gain: f64,
    }

    /// One asset: its path, `location` (the root and path the record names, schema 9, arch
    /// D40: `fin_core`'s `AssetLocation`), bin and length.
    AssetRow {
        pub id: String,
        pub kind: AssetKind,
        pub path: String,
        #[serde(default)]
        pub location: Option<fin_core::AssetLocation>,
        #[serde(deserialize_with = "crate::registry_output::nullable")]
        #[schemars(required, transform = crate::registry_output::or_null)]
        pub bin: Option<String>,
        #[serde(deserialize_with = "crate::registry_output::nullable")]
        #[schemars(required, transform = crate::registry_output::or_null)]
        pub duration: Option<Rational>,
    }

    /// One bin, in tree order: its `path` of names, depth, and the bins and assets it holds.
    BinRow {
        pub id: String,
        pub name: String,
        #[serde(deserialize_with = "crate::registry_output::nullable")]
        #[schemars(required, transform = crate::registry_output::or_null)]
        pub parent: Option<String>,
        pub path: String,
        pub depth: usize,
        pub bins_total: usize,
        pub assets_total: usize,
    }

    /// One stored effect: `params` are `fin_core`'s `ParamValue`s; `animated`, the params
    /// with keyframes.
    EffectRow {
        pub item: String,
        pub effect: String,
        pub kind: String,
        pub enabled: bool,
        pub index: usize,
        #[schemars(extend("x-stored" = true))]
        pub params: BTreeMap<String, fin_core::ParamValue>,
        pub animated: Vec<String>,
    }

    /// One mask list entry: `source` is `fin_core`'s `MaskSource`, `mode` its `MaskMode`;
    /// `animated`, the params with keyframes.
    MaskRow {
        pub item: String,
        pub id: String,
        pub index: usize,
        #[schemars(extend("x-stored" = true))]
        pub source: fin_core::MaskSource,
        pub mode: fin_core::MaskMode,
        pub feather: f64,
        pub choke: f64,
        pub invert: bool,
        pub enabled: bool,
        pub animated: Vec<String>,
    }
}
