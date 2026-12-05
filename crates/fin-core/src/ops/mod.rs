//! Primitive edit operations, one module per op (schema, validate, apply, invert, conflict
//! footprint, positions).
//!
//! Client ops: `asset.add`, `item.insert`, `item.trim`, `item.delete`, `item.slip`,
//! `item.relink`, `item.split`, `item.move`, `item.slide`, `item.link`, `item.unlink`, `transition.set`,
//! `transition.remove`, `track.add|remove|move|set|closeRange`, `timeline.add|set|remove`,
//! `marker.add|set|remove`, `bin.add|move|remove`, `asset.move|remove|reprobe|update|hash`,
//! `param.set`, `effect.add|remove|move`, `keyframe.set|remove`, `style.add|set|remove|setSafeArea`,
//! `font.pin|unpin|repin`, `caption.setText|split|merge|setStyle`, `mask.set|remove|add|update|move|drop`,
//! `project.setContentLanguage` (and the
//! `clip.*` aliases of `item.insert`, `item.trim` and `item.delete`, [`alias`]). Internal ops
//! exist only as inverses (`item.remove`, `item.restore`, `track.restore`,
//! `timeline.restore`, `track.openRange`, `effect.restore`, `keyframe.restore`, `caption.setWords`, and `item.trim` in `strict` mode
//! or `alone`, `item.slide` with `sides`, `item.link` with a literal id); clients sending them
//! get `INVALID_OP`.
//!
//! Every change and shift an op records carries the op's index in its transaction
//! ([`util::OpDiff`]), so a transaction's diff splits into its ops' own diffs
//! ([`crate::rebase::split_diff`]) whatever each op records.

use std::collections::BTreeMap;

use serde_json::json;

use crate::apply::ApplyMode;
use crate::error::CoreError;
use crate::ids::{IdAlloc, IdKind};
use crate::model::Project;

mod alias;
mod asset_add;
mod asset_hash;
mod asset_move;
mod asset_remove;
mod asset_reprobe;
mod asset_update;
mod bin_add;
mod bin_move;
mod bin_remove;
mod caption_merge;
mod caption_set_style;
mod caption_set_text;
mod caption_set_words;
mod caption_split;
mod defs;
mod defs_items;
mod dispatch;
mod effect_add;
mod effect_move;
mod effect_remove;
mod effect_restore;
mod font_pin;
mod font_repin;
mod font_unpin;
mod item_delete;
mod item_insert;
mod item_link;
mod item_move;
mod item_relink;
mod item_remove;
mod item_restore;
mod item_slide;
mod item_slip;
mod item_split;
mod item_trim;
mod item_unlink;
mod keyframe_remove;
mod keyframe_restore;
mod keyframe_set;
mod marker_add;
mod marker_remove;
mod marker_set;
mod mask_add;
mod mask_drop;
mod mask_move;
mod mask_remove;
mod mask_set;
mod mask_update;
mod param_set;
mod project_set_content_language;
#[cfg(any(feature = "test-skew-additive", feature = "test-skew-breaking"))]
mod skew_probe;
mod style_add;
mod style_remove;
mod style_set;
mod style_set_safe_area;
mod timeline_add;
mod timeline_remove;
mod timeline_restore;
mod timeline_set;
mod track_add;
mod track_close_range;
mod track_move;
mod track_open_range;
mod track_remove;
mod track_restore;
mod track_set;
mod transition_remove;
mod transition_set;
pub(crate) mod util;

pub(crate) use dispatch::{apply, footprint, inverse_len, module_apply, prunes};

pub use alias::normalize;
use alias::{clip_delete, clip_insert, clip_trim};
pub use bin_add::BinAdd;
pub use bin_move::BinMove;
pub use bin_remove::BinRemove;
pub use caption_merge::CaptionMerge;
pub use caption_set_style::CaptionSetStyle;
pub use caption_set_text::CaptionSetText;
pub use caption_set_words::CaptionSetWords;
pub use caption_split::CaptionSplit;
pub use defs::{
    AssetAdd, DeleteMode, Edge, InsertMode, ItemDelete, ItemInsert, ItemLink, ItemMove, ItemRelink,
    ItemRemove, ItemRestore, ItemSlide, ItemSlip, ItemSplit, ItemTrim, ItemUnlink, Op, SlideSides,
    TransitionRemove, TransitionSet, TrimMode,
};
pub use effect_add::EffectAdd;
pub use effect_move::EffectMove;
pub use effect_remove::EffectRemove;
pub use effect_restore::EffectRestore;
pub use font_pin::FontPinOp;
pub use font_repin::FontRepin;
pub use font_unpin::FontUnpin;
pub use keyframe_remove::KeyframeRemove;
pub use keyframe_restore::KeyframeRestore;
pub use keyframe_set::KeyframeSet;
pub use mask_add::MaskAdd;
pub use mask_drop::MaskDrop;
pub use mask_move::MaskMove;
pub use mask_remove::MaskRemove;
pub use mask_set::MaskSet;
pub use mask_update::MaskUpdate;
pub use param_set::ParamSet;
pub use project_set_content_language::{MAX_CONTENT_LANGUAGE_BYTES, ProjectSetContentLanguage};
#[cfg(any(feature = "test-skew-additive", feature = "test-skew-breaking"))]
pub use skew_probe::SkewProbeOp;
pub use style_set_safe_area::StyleSetSafeArea;
pub use timeline_add::TimelineAdd;
pub use timeline_remove::TimelineRemove;
pub use timeline_restore::TimelineRestore;
pub use timeline_set::TimelineSet;
pub use track_add::TrackAdd;
pub use track_close_range::TrackCloseRange;
pub use track_move::TrackMove;
pub use track_open_range::TrackOpenRange;
pub use track_remove::TrackRemove;
pub use track_restore::TrackRestore;
pub use track_set::TrackSet;
pub use {asset_hash::AssetHash, asset_move::AssetMove};
pub use {asset_reprobe::AssetReprobe, asset_update::AssetUpdate};
pub use {marker_add::MarkerAdd, marker_remove::MarkerRemove, marker_set::MarkerSet};
pub use {style_add::StyleAdd, style_remove::StyleRemove, style_set::StyleSet};

/// `$name` placeholders bound during one transaction, in op order.
#[derive(Clone)]
pub(crate) struct Bindings {
    pub(crate) map: BTreeMap<String, String>,
    /// Literal ids may name new entities (internal and replay).
    internal: bool,
    /// Policy checks run (everything but replay).
    policy: bool,
    /// A client edit stored at an older schema, re-run ([`ApplyMode::ClientSchema8`], named for
    /// its first use, the schema-8 files of arch D40; it covers any older schema).
    stored_edit: bool,
    /// Every placeholder the transaction names: a generated one avoids them (`util::keys`).
    pub(crate) reserved: std::collections::BTreeSet<String>,
}

impl Bindings {
    pub(crate) fn new(mode: ApplyMode) -> Self {
        Bindings {
            map: BTreeMap::new(),
            internal: !mode.is_client(),
            policy: mode != ApplyMode::Replay,
            stored_edit: mode == ApplyMode::ClientSchema8,
            reserved: Default::default(),
        }
    }

    /// Whether literal ids may name new entities and internal ops and modes are allowed
    /// (internal and replay applies).
    pub(crate) fn internal(&self) -> bool {
        self.internal
    }

    /// Whether an asset op may name a schema-8 file (a `legacy` location, an `fp1:`
    /// fingerprint) although the apply is a client's: a re-run of an edit stored at schema 8
    /// or earlier ([`ApplyMode::ClientSchema8`]).
    pub(crate) fn schema8_files(&self) -> bool {
        self.stored_edit
    }

    /// Whether the apply re-runs a client edit stored at an older schema
    /// ([`ApplyMode::ClientSchema8`]): what it holds is not new input, so an older shape a client
    /// may no longer send is accepted (a `caption.merge`'s `keepSource`, stored before 13).
    pub(crate) fn stored_edit(&self) -> bool {
        self.stored_edit
    }

    /// Whether policy checks run. Replay ([`ApplyMode::Replay`]) checks structure only: what
    /// was committed under the rules of its day is not re-judged.
    pub(crate) fn policy(&self) -> bool {
        self.policy
    }

    /// A reference: `$name` resolves through the bindings, anything else is a literal id.
    pub(crate) fn resolve(&self, reference: &str) -> Result<String, CoreError> {
        if !reference.starts_with('$') {
            return Ok(reference.to_string());
        }
        self.map.get(reference).cloned().ok_or_else(|| {
            CoreError::new(
                "UNBOUND_PLACEHOLDER",
                format!("placeholder {reference} is not bound by an earlier op"),
            )
            .with_details(json!({ "placeholder": reference }))
            .with_fix("create the entity earlier in the same transaction, or use an existing id")
        })
    }

    /// Checks that `id` can name a new entity without allocating anything.
    pub(crate) fn check_new(
        &self,
        project: &Project,
        id: &str,
        kind: IdKind,
    ) -> Result<(), CoreError> {
        if let Some(name) = id.strip_prefix('$') {
            if name.is_empty() && self.policy {
                return Err(
                    CoreError::new("INVALID_OP", "placeholder needs a name after `$`")
                        .with_details(json!({ "id": id }))
                        .with_fix("use a placeholder like $clip1"),
                );
            }
            if self.map.contains_key(id) {
                return Err(CoreError::new(
                    "DUPLICATE_PLACEHOLDER",
                    format!("placeholder {id} is bound twice"),
                )
                .with_details(json!({ "placeholder": id }))
                .with_fix("give every new entity in the transaction its own placeholder"));
            }
            return Ok(());
        }
        if !self.internal {
            return Err(CoreError::new(
                "INVALID_OP",
                "new entities are named with `$name` placeholders",
            )
            .with_details(json!({ "id": id }))
            .with_fix(format!(
                "use a placeholder such as ${id}; the server allocates the id"
            )));
        }
        if !self.policy {
            check_literal(id, kind)?;
        }
        if util::exists(project, kind, id) {
            return Err(
                CoreError::new("DUPLICATE_ID", format!("id {id} already exists"))
                    .with_details(json!({ "id": id })),
            );
        }
        Ok(())
    }

    /// Names a new entity: binds a placeholder to a freshly allocated id, or keeps a literal id
    /// (internal mode only). Call `check_new` first; this is the only allocating step.
    pub(crate) fn create(
        &mut self,
        project: &Project,
        id: &str,
        kind: IdKind,
        ids: &mut dyn IdAlloc,
    ) -> Result<String, CoreError> {
        self.check_new(project, id, kind)?;
        if !id.starts_with('$') {
            return Ok(id.to_string());
        }
        let new = ids.next(kind);
        if util::exists(project, kind, &new) {
            return Err(CoreError::new(
                "DUPLICATE_ID",
                format!("allocated id {new} already exists"),
            )
            .with_details(json!({ "id": new })));
        }
        self.map.insert(id.to_string(), new.clone());
        Ok(new)
    }
}

/// Replay: a literal id for a new entity must be `<kind prefix><digits>`, so ids read off disk
/// cannot break the id counters (`INVALID_ID`).
pub(crate) fn check_literal(id: &str, kind: IdKind) -> Result<(), CoreError> {
    if crate::ids::suffix(id, kind.prefix()).is_some() {
        return Ok(());
    }
    Err(
        CoreError::new("INVALID_ID", format!("{id} is not a {} id", kind.prefix()))
            .with_details(json!({ "id": id, "prefix": kind.prefix() })),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{Item, ItemBody};
    use crate::time::Rational;

    #[test]
    fn positions_mut_lists_placements() {
        let r = Rational::from_int;
        let mut insert: Op = ItemInsert {
            id: "$c".into(),
            track: "t2".into(),
            at: r(3),
            duration: r(1),
            mode: InsertMode::Ripple,
            body: ItemBody::Adjustment {},
        }
        .into();
        for (track, pos) in insert.positions_mut() {
            assert_eq!(track, "t2");
            *pos = r(7);
        }
        assert!(matches!(&insert, Op::ItemInsert(i) if i.at == r(7)));
        let mut restore: Op = ItemRestore {
            item: Item::clip("c1", "a1", r(4), r(0), r(1)),
            track: "t1".into(),
            mode: DeleteMode::Ripple,
        }
        .into();
        let got: Vec<(String, Rational)> = restore
            .positions_mut()
            .into_iter()
            .map(|(t, p)| (t, *p))
            .collect();
        assert_eq!(got, vec![("t1".to_string(), r(4))]);
        let mut alias = Op::ClipInsert {
            id: "$c".into(),
            track: "t1".into(),
            at: r(2),
            asset: "a1".into(),
            source_in: r(0),
            duration: r(1),
        };
        assert_eq!(alias.positions_mut().len(), 1);
        let mut trim: Op = ItemTrim {
            item: "c1".into(),
            edge: Edge::End,
            delta: r(1),
            mode: TrimMode::Ripple,
            alone: false,
        }
        .into();
        assert!(trim.positions_mut().is_empty());
    }
}
