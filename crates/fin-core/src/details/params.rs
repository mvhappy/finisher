//! The details of the parameter refusals (`params`, `ops::param_set`, `ops::keyframe_set`). An
//! item's parameter check names the item (`ops::util::param_check::about_item`), and a refusal
//! for want of a spec is marked `specOnly` (`params::spec_only`); each takes the op and job
//! relays (module docs of [`super`]).

use crate::Rational;
use crate::details_type;

details_type! {
    /// `PARAM_UNKNOWN`: a path with no spec in its scope (`scope`, or the `item` and its `kind`;
    /// an effect kind the model lacks names it as `kind`, with `reason: notYet`), with the closest
    /// paths or kinds (`alternatives`) and, for an effect param, the item's `effects`.
    "PARAM_UNKNOWN" ParamUnknown {
        path: String,
    } ? {
        alternatives: Vec<String>,
        item: String,
        scope: String,
        kind: String,
        effects: Vec<String>,
        reason: String,
        spec_only: bool,
        op_index: u64, base_rev: u64, tx_id: String, line: u64, seq: u64, segment: String,
        job: String, asset: String, fix: String,
    }
}

details_type! {
    /// `PARAM_TYPE`: a value of the wrong shape for `path`: what it takes (`expected`) and what it
    /// got (`got`, the value's kind, or the asset's kind for an asset ref of the wrong `kinds`);
    /// `fin` names the `input` it could not read instead.
    "PARAM_TYPE" ParamWrongType {
        path: String,
        expected: String,
    } ? {
        got: String,
        input: String,
        asset: String,
        kinds: Vec<String>,
        item: String,
        spec_only: bool,
        op_index: u64, base_rev: u64, tx_id: String, line: u64, seq: u64, segment: String,
        job: String, fix: String,
    }
}

details_type! {
    /// `PARAM_ANIMATED` (`param.set`): a static set of a path `keyframes` keys animate.
    "PARAM_ANIMATED" ParamAnimated {
        item: String,
        path: String,
        keyframes: u64,
    } ? {
        op_index: u64, base_rev: u64, tx_id: String, line: u64, seq: u64, segment: String,
        job: String, asset: String, fix: String,
    }
}

details_type! {
    /// `PARAM_NOT_ANIMATABLE` (`keyframe.set`): a keyframe on a path that cannot be animated.
    "PARAM_NOT_ANIMATABLE" ParamNotAnimatable {
        item: String,
        path: String,
    } ? {
        op_index: u64, base_rev: u64, tx_id: String, line: u64, seq: u64, segment: String,
        job: String, asset: String, fix: String,
    }
}

details_type! {
    /// `SLOT_UNKNOWN` (`params::item`): a graphic slot template `asset` lacks, or one of a `kind`
    /// that cannot be set; `slots` the template's.
    "SLOT_UNKNOWN" SlotUnknown {
        asset: String,
        slot: String,
        slots: Vec<String>,
    } ? {
        kind: String, item: String, op_index: u64, base_rev: u64, tx_id: String, line: u64,
        seq: u64, segment: String, job: String, fix: String,
    }
}

details_type! {
    /// `KEYFRAME_EXISTS` (`ops::util::keys`): key `existing` of `path` holds `at` already, where
    /// `key` would go.
    "KEYFRAME_EXISTS" KeyframeExists {
        item: String,
        path: String,
        key: String,
        at: Rational,
        existing: String,
    } ? {
        op_index: u64, base_rev: u64, tx_id: String, line: u64, seq: u64, segment: String,
        job: String, asset: String, fix: String,
    }
}
