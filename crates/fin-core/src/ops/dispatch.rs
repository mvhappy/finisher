//! The op dispatch: the table of every op variant and its module, generated per-op
//! functions, and the post-op passes (transitions and link groups) [`apply`] runs.

use crate::error::CoreError;
use crate::ids::IdAlloc;
use crate::model::Project;
use crate::ops::*;
use crate::rebase::Footprint;
use crate::time::Rational;
use crate::tx::Diff;

/// Lists every op variant with its module once, and generates the dispatch from it (an entry's
/// `#[cfg]` applies to everything generated for it). Each module provides `NAME`, `INTERNAL`, `refs_mut`, `ids`, `allocates`,
/// `positions_mut`, `offsets_mut`, `inverse_len`, `apply` and `footprint`.
macro_rules! ops_table {
    ($($(#[$attr:meta])* $variant:ident => $module:ident),* $(,)?) => {
        impl Op {
            /// Every op's wire name, in table order (`events::names::OP_KINDS`).
            pub const NAMES: &'static [&'static str] = &[$($(#[$attr])* $module::NAME),*];

            /// The wire name (`"item.insert"`, ...).
            pub fn name(&self) -> &'static str {
                match self { $($(#[$attr])* Op::$variant { .. } => $module::NAME,)* }
            }

            /// Internal ops are produced as inverses and never accepted from clients.
            pub fn is_internal(&self) -> bool {
                match self { $($(#[$attr])* Op::$variant { .. } => $module::INTERNAL,)* }
            }

            /// Every id reference in the op (new-entity ids, tracks, assets, items, and the ids
            /// nested in a restored item, plan 4C Decision 24), mutably,
            /// so placeholders can be substituted in one place, and ids renamed (a recovered
            /// record re-run under fresh ids, plan 4B Decision 27). The effect ids inside
            /// parameter paths are not fields of their own: [`Op::try_for_each_ref`] reaches
            /// these and those, and is what renames ids.
            pub fn refs_mut(&mut self) -> Vec<&mut String> {
                match self { $($(#[$attr])* Op::$variant { .. } => $module::refs_mut(self),)* }
            }

            /// Every id the op names (new-entity ids, tracks, assets, clips). After
            /// placeholders are resolved these are real ids; replay accepts literal ones,
            /// which the store's id counters must see too. Lists the same fields as
            /// `refs_mut`.
            /// Then the effect ids inside its parameter paths (`effects.<fx>.<param>`, the
            /// keys of the keyframe maps it carries), which [`Op::try_for_each_ref`] rewrites.
            pub fn ids(&self) -> Vec<&str> {
                let mut out = match self { $($(#[$attr])* Op::$variant { .. } => $module::ids(self),)* };
                out.extend(util::paths::path_ids(self));
                out
            }

            /// The placeholder this op binds to a newly allocated id, if any (in op order
            /// these are the order ids are allocated in). `item.restore` binds one when its
            /// item id is a placeholder (spec §4.3).
            pub fn allocates(&self) -> Option<&str> {
                match self { $($(#[$attr])* Op::$variant { .. } => $module::allocates(self),)* }
            }

            /// Every timeline position the op carries, with its track, mutably, so a rebase
            /// can map them (`item.insert` `at`, `item.restore` `item.start`).
            pub(crate) fn positions_mut(&mut self) -> Vec<(String, &mut Rational)> {
                match self { $($(#[$attr])* Op::$variant { .. } => $module::positions_mut(self),)* }
            }

            /// Every item-relative value the op carries (content-anchored, plan 4C Decisions
            /// 13 and 16), with the item it counts from (as the op names it), mutably, so a
            /// rebase can map them through the content offsets of the steps between
            /// (`item.split` `offset`; Task 14 adds keyframe `at`s).
            pub(crate) fn offsets_mut(&mut self) -> Vec<(String, &mut Rational)> {
                match self { $($(#[$attr])* Op::$variant { .. } => $module::offsets_mut(self),)* }
            }
        }

        /// [`apply`] by the op's own module (without the prune pass).
        pub(crate) fn module_apply(
            project: &mut Project,
            op: &Op,
            bindings: &mut Bindings,
            ids: &mut dyn IdAlloc,
            diff: &mut util::OpDiff<'_>,
        ) -> Result<Vec<Op>, CoreError> {
            match op { $($(#[$attr])* Op::$variant { .. } => $module::apply(project, op, bindings, ids, diff),)* }
        }

        /// [`inverse_len`] by the op's own module (without the prune pass).
        fn module_inverse_len(op: &Op, own: &Diff) -> usize {
            match op { $($(#[$attr])* Op::$variant { .. } => $module::inverse_len(op, own),)* }
        }

        /// The conflict footprint of `op` by its own rules, from its own diff (`op_diff`:
        /// what it recorded; [`crate::rebase::footprint`] adds the diff's changes). A
        /// committed op comes with its placeholders resolved; one of ours may keep its
        /// `$name`s.
        pub(crate) fn footprint(op: &Op, op_diff: &Diff) -> Footprint {
            match op { $($(#[$attr])* Op::$variant { .. } => $module::footprint(op, op_diff),)* }
        }
    };
}

impl Op {
    /// Passes every id reference of the op through `f`: the fields [`Op::refs_mut`] lists,
    /// then the effect segment of each parameter path it carries (`effects.<fx>.<param>`, in a
    /// `param.set`/`keyframe.*` path and in the keys of a keyframe map), written back when `f`
    /// changes it (plan 4C Decision 24). Stops at the first error.
    pub fn try_for_each_ref<E>(
        &mut self,
        mut f: impl FnMut(&mut String) -> Result<(), E>,
    ) -> Result<(), E> {
        for r in self.refs_mut() {
            f(r)?;
        }
        for p in util::paths::paths_mut(self) {
            p.try_each(&mut f)?;
        }
        Ok(())
    }

    /// [`Op::try_for_each_ref`] with an `f` that cannot fail.
    pub fn for_each_ref(&mut self, mut f: impl FnMut(&mut String)) {
        let done: Result<(), std::convert::Infallible> = self.try_for_each_ref(|r| {
            f(r);
            Ok(())
        });
        let Ok(()) = done;
    }
}

/// Whether the post-op transition pass runs after `op` (plan 4C Decision 22): after every op
/// but `transition.*`, and an alias's runs as the op it stands for. Track, timeline, marker,
/// bin, asset, `param.set`, `effect.*`, `keyframe.*`, `style.*`, `font.*`,
/// `caption.setText|setWords|setStyle`, `mask.*`, `item.relink` and
/// `project.setContentLanguage` ops never part touching items, so it
/// does not run after them either: a track or timeline removal records its own transitions as
/// removed, and a restore brings them back whole.
pub(crate) fn prunes(op: &Op) -> bool {
    !op.is_alias()
        && !matches!(
            op,
            Op::TransitionSet(_)
                | Op::TransitionRemove(_)
                | Op::TrackAdd(_)
                | Op::TrackRemove(_)
                | Op::TrackRestore(_)
                | Op::TrackMove(_)
                | Op::TrackSet(_)
                | Op::TimelineAdd(_)
                | Op::TimelineSet(_)
                | Op::TimelineRemove(_)
                | Op::TimelineRestore(_)
                | Op::MarkerAdd(_)
                | Op::MarkerSet(_)
                | Op::MarkerRemove(_)
                | Op::BinAdd(_)
                | Op::BinMove(_)
                | Op::BinRemove(_)
                | Op::AssetMove(_)
                | Op::AssetReprobe(_)
                | Op::AssetUpdate(_)
                | Op::AssetHash(_)
                | Op::ParamSet(_)
                | Op::EffectAdd(_)
                | Op::EffectRemove(_)
                | Op::EffectRestore(_)
                | Op::EffectMove(_)
                | Op::KeyframeSet(_)
                | Op::KeyframeRemove(_)
                | Op::KeyframeRestore(_)
                | Op::StyleAdd(_)
                | Op::StyleSet(_)
                | Op::StyleRemove(_)
                | Op::StyleSetSafeArea(_)
                | Op::FontPin(_)
                | Op::FontUnpin(_)
                | Op::FontRepin(_)
                | Op::CaptionSetText(_)
                | Op::CaptionSetWords(_)
                | Op::CaptionSetStyle(_)
                | Op::MaskSet(_)
                | Op::MaskRemove(_)
                | Op::MaskAdd(_)
                | Op::MaskUpdate(_)
                | Op::MaskMove(_)
                | Op::MaskDrop(_)
                | Op::ItemRelink(_)
                | Op::ProjectSetContentLanguage(_)
        )
}

/// Applies one op to `project`, recording into `diff` under the op's index; returns the op's
/// inverse ops (in order). Then the post-op transition pass runs ([`util::prune`]): the
/// transitions whose items no longer touch on the tracks it touched are removed and restored
/// after the op's own inverse, and the ones that inverse would prune on its way are carried
/// (removed before it, restored after it).
pub(crate) fn apply(
    project: &mut Project,
    op: &Op,
    bindings: &mut Bindings,
    ids: &mut dyn IdAlloc,
    diff: &mut util::OpDiff<'_>,
) -> Result<Vec<Op>, CoreError> {
    let mut inverse = module_apply(project, op, bindings, ids, diff)?;
    if dissolves(op) {
        inverse = util::dissolve_alone(project, diff, inverse)?;
    }
    if !prunes(op) {
        return Ok(inverse);
    }
    util::prune(project, diff, inverse)
}

/// Whether the post-op link pass runs after `op` ([`util::dissolve_alone`]): after every op
/// but `item.link`/`item.unlink` (which edit groups themselves), and an alias's runs as the op
/// it stands for.
fn dissolves(op: &Op) -> bool {
    !op.is_alias() && !matches!(op, Op::ItemLink(_) | Op::ItemUnlink(_))
}

/// How many ops the inverse of `op` holds, read off its own diff (`own`: what it recorded):
/// its module's count, plus what the prune pass added (an op that is not `transition.*`
/// records only that pass's `transition` changes): one restore per `removed` transition, a
/// remove and a restore per carried (`updated`) one; plus one `item.link` per group the link
/// pass dissolved. The rebase engine cuts an undo of
/// several steps at these boundaries ([`crate::rebase::steps_from`]);
/// [`crate::apply::Applier`] checks it against every inverse it builds in debug builds.
pub(crate) fn inverse_len(op: &Op, own: &Diff) -> usize {
    // The link pass's changes come first (after the module's): one `item.link` per dissolved
    // group.
    let (dissolved, own) = if dissolves(op) {
        util::split_dissolved(own)
    } else {
        (0, own.clone())
    };
    if !prunes(op) {
        return module_inverse_len(op, &own) + dissolved;
    }
    let (transitions, changes): (Vec<_>, Vec<_>) = own
        .changes
        .iter()
        .cloned()
        .partition(|c| c.kind == crate::tx::EntityKind::Transition);
    let carried = transitions
        .iter()
        .filter(|c| c.change == crate::tx::ChangeKind::Updated)
        .count();
    let rest = Diff {
        changes,
        shifts: own.shifts.clone(),
    };
    module_inverse_len(op, &rest) + transitions.len() + carried + dissolved
}

ops_table! {
    AssetAdd => asset_add,
    ItemInsert => item_insert,
    ItemTrim => item_trim,
    ItemDelete => item_delete,
    ItemSlip => item_slip,
    ItemSplit => item_split,
    ItemMove => item_move,
    ItemSlide => item_slide,
    ItemLink => item_link,
    ItemUnlink => item_unlink,
    TransitionSet => transition_set,
    TransitionRemove => transition_remove,
    TrackAdd => track_add,
    TrackRemove => track_remove,
    TrackMove => track_move,
    TrackSet => track_set,
    TimelineAdd => timeline_add,
    TimelineSet => timeline_set,
    TimelineRemove => timeline_remove,
    MarkerAdd => marker_add,
    MarkerSet => marker_set,
    MarkerRemove => marker_remove,
    BinAdd => bin_add,
    BinMove => bin_move,
    BinRemove => bin_remove,
    AssetMove => asset_move,
    AssetReprobe => asset_reprobe,
    AssetUpdate => asset_update,
    AssetHash => asset_hash,
    TrackRestore => track_restore,
    TimelineRestore => timeline_restore,
    AssetRemove => asset_remove,
    ItemRemove => item_remove,
    ItemRestore => item_restore,
    ParamSet => param_set,
    EffectAdd => effect_add,
    EffectRemove => effect_remove,
    EffectMove => effect_move,
    KeyframeSet => keyframe_set,
    KeyframeRemove => keyframe_remove,
    KeyframeRestore => keyframe_restore,
    EffectRestore => effect_restore,
    StyleAdd => style_add,
    StyleSet => style_set,
    StyleRemove => style_remove,
    StyleSetSafeArea => style_set_safe_area,
    FontPin => font_pin,
    FontUnpin => font_unpin,
    FontRepin => font_repin,
    CaptionSetText => caption_set_text,
    CaptionSetWords => caption_set_words,
    CaptionSplit => caption_split,
    CaptionMerge => caption_merge,
    CaptionSetStyle => caption_set_style,
    MaskSet => mask_set,
    MaskRemove => mask_remove,
    TrackCloseRange => track_close_range,
    TrackOpenRange => track_open_range,
    MaskAdd => mask_add,
    MaskUpdate => mask_update,
    MaskMove => mask_move,
    MaskDrop => mask_drop,
    ItemRelink => item_relink,
    ProjectSetContentLanguage => project_set_content_language,
    ClipInsert => clip_insert,
    ClipTrim => clip_trim,
    ClipDelete => clip_delete,
    #[cfg(any(feature = "test-skew-additive", feature = "test-skew-breaking"))]
    SkewProbe => skew_probe,
}
