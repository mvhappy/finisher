//! `transition.set`: creates or updates the transition at the cut between two touching items
//! of a track, centred on the cut (plan 4C Decision 22).
//!
//! - A `$name` id creates one (`TRANSITION_EXISTS` when the cut has one already, policy).
//! - A literal id of a transition on the track updates its kind, duration and curve; its track
//!   and cut stay (`INVALID_OP` otherwise).
//! - A literal id of none restores it (internal only: the inverse of `transition.remove` and
//!   of the post-op prune, [`crate::ops::util::prune`]).
//!
//! Structural: the items are on the track and touch (`NOT_ADJACENT`), the duration is
//! positive, and the parameters (schema 9, arch D47) keep [`params_error`]'s bounds (at most
//! [`MAX_TRANSITION_PARAMS_STRUCTURAL`], name bounds, finite floats; an asset a value names
//! exists). Policy: the lock; from a client, a built-in kind (`INVALID_OP {reason:
//! "notYet"}` for any other until 8H pins packs: there is no spec to check `params` against)
//! with no parameters, and at most [`MAX_TRANSITION_PARAMS`] (`INVALID_OP {reason:
//! "notYet"}`, path `params`), judged after the built-in track fit, the duration fit and the
//! handles (#757: `notYet` comes after every check that needs no spec); a built-in kind fits
//! the track (`dissolve` on video, `crossfade` on audio; `TRACK_KIND_MISMATCH`), while a pack's
//! kind is
//! the client's rule alone (internal applies and replay take one on any track); internal
//! applies and replay take parameters on a built-in, which draws as the built-in and ignores
//! them; the duration is at least one frame
//! and at most the shorter item; and each clip has the handles a centred transition reads (`TRANSITION_NO_HANDLES`:
//! a clip's source past the cut, `duration / 2 × speed` on each side). A restore, and an
//! internal update (an undo's), checks only the lock and one per cut: it puts back what an
//! earlier edit took or set, whatever happened to its items since. Replay applies any kind.
//!
//! The diff records the transition (`added` or `updated`, on its track). The footprint touches
//! `transition.out` on the outgoing item and `transition.in` on the incoming one. The inverse is
//! `transition.remove` (a create or restore) or the set of its old values (an update).

use std::collections::BTreeMap;

use serde_json::json;

use crate::error::CoreError;
use crate::ids::{IdAlloc, IdKind};
use crate::model::{
    ItemBody, MAX_TRANSITION_PARAMS, MAX_TRANSITION_PARAMS_STRUCTURAL, ParamValue, Project, Track,
    TrackKind, Transition, TransitionKind, TransitionKindName,
};
use crate::ops::util::kind_params;
use crate::ops::util::{
    OpDiff, TrackAt, asset, check_unlocked, find_transition, frame_of, invalid_range, kind_name,
    media_duration, sort_transitions, touching, track_index, wrong_op,
};
use crate::ops::{Bindings, Op, TransitionRemove, TransitionSet};
use crate::rebase::{Footprint, Touch};
use crate::time::Rational;
use crate::tx::{ChangeKind, Diff, EntityKind};

/// The parameters a transition sets on its items (plan 4C Decision 20).
pub(crate) const OUT: &str = "transition.out";
pub(crate) const IN: &str = "transition.in";

fn payload(op: &Op) -> Result<&TransitionSet, CoreError> {
    match op {
        Op::TransitionSet(s) => Ok(s),
        _ => Err(wrong_op(op)),
    }
}

/// What the set does once checked: the track, the cut, and the index of the transition it
/// updates (none for a create or restore).
struct Plan {
    track: TrackAt,
    between: [String; 2],
    update: Option<usize>,
    /// The parameters, asset placeholders resolved.
    params: BTreeMap<String, ParamValue>,
}

fn validate(project: &Project, s: &TransitionSet, bindings: &Bindings) -> Result<Plan, CoreError> {
    let ti = track_index(project, &bindings.resolve(&s.track)?)?;
    let track = ti.get(project);
    let between = [
        bindings.resolve(&s.between[0])?,
        bindings.resolve(&s.between[1])?,
    ];
    let Some((a, b)) = touching(track, &between)? else {
        return Err(CoreError::new(
            "NOT_ADJACENT",
            format!(
                "items {} and {} do not touch on track {}",
                between[0], between[1], track.id
            ),
        )
        .with_details(json!({ "track": track.id, "between": between }))
        .with_fix("set a transition at the cut between an item and the one starting at its end"));
    };
    if let Some(e) = params_error(&s.params) {
        return Err(e);
    }
    let params = resolve_param_assets(project, &s.params, bindings)?;
    if !s.duration.is_positive() {
        return Err(invalid_range(
            "a transition's duration must be positive",
            json!({ "path": "duration", "duration": s.duration, "min": "0", "exclusive": true,
                    "unit": "s" }),
            "use a duration of at least one frame",
        ));
    }
    // A restore puts back what was there: of the policy, only the lock and one per cut.
    let mut restores = false;
    let update = if s.id.starts_with('$') {
        bindings.check_new(project, &s.id, IdKind::Transition)?;
        None
    } else if let Some(i) = track.transitions.iter().position(|t| t.id == s.id) {
        if track.transitions[i].between != between {
            return Err(CoreError::new(
                "INVALID_OP",
                format!("transition {} is at another cut", s.id),
            )
            .with_details(json!({ "transition": s.id, "between": track.transitions[i].between }))
            .with_fix("remove it and set a new transition at this cut"));
        }
        Some(i)
    } else if find_transition(project, &s.id).is_some() {
        return Err(CoreError::new(
            "INVALID_OP",
            format!("transition {} is on another track", s.id),
        )
        .with_details(json!({ "transition": s.id, "track": track.id }))
        .with_fix("remove it and set a new transition on this track"));
    } else {
        bindings.check_new(project, &s.id, IdKind::Transition)?;
        restores = true;
        None
    };
    // An internal update is the inverse of one: it puts back values that fit when they were
    // committed, though a later edit (a carve trimming an item under it) may have shortened the
    // items since, so like a restore it is not judged on fit (4C Tasks 9–10 review).
    let fits = !restores && !(update.is_some() && bindings.internal());
    if bindings.policy() {
        policy(
            project,
            ti,
            s,
            &between,
            (a, b),
            update.is_none(),
            fits,
            bindings,
        )?;
    }
    Ok(Plan {
        track: ti,
        between,
        update,
        params,
    })
}

/// The policy checks of a set at the cut between items `a` and `b` (indexes on the track):
/// the lock, one per cut (`creates`), and, when `fits`, the kind, duration and handles.
#[allow(clippy::too_many_arguments)]
fn policy(
    project: &Project,
    ti: TrackAt,
    s: &TransitionSet,
    between: &[String; 2],
    (a, b): (usize, usize),
    creates: bool,
    fits: bool,
    bindings: &Bindings,
) -> Result<(), CoreError> {
    let track = ti.get(project);
    check_unlocked(track, Some(&between[0]), bindings)?;
    if creates && let Some(t) = track.transitions.iter().find(|t| t.between == *between) {
        return Err(CoreError::new(
            "TRANSITION_EXISTS",
            format!(
                "the cut between {} and {} has transition {}",
                between[0], between[1], t.id
            ),
        )
        .with_details(json!({ "transition": t.id, "between": between }))
        .with_fix(format!("update it with transition.set {}", t.id)));
    }
    if !fits {
        return Ok(());
    }
    // A built-in's track kind is the model's; which tracks a pack's kind fits is its pack's to
    // say (8H): replay and internal applies (a redo, a merge's internal copy) take one on any
    // track.
    if s.kind.builtin().is_some() {
        check_kind(track, &s.kind)?;
    }
    let frame = frame_of(project, ti)?;
    let (ia, ib) = (&track.items[a], &track.items[b]);
    let max = ia.duration.min(ib.duration);
    if s.duration < frame || s.duration > max {
        return Err(invalid_range(
            format!(
                "a {} transition does not fit between {} and {}",
                s.duration, ia.id, ib.id
            ),
            json!({ "path": "duration", "duration": s.duration, "min": frame, "max": max,
                    "unit": "s" }),
            format!("use a duration between {frame} and {max}"),
        ));
    }
    let half = s.duration.checked_div(Rational::from_int(2))?;
    check_handles(project, track, a, half, true)?;
    check_handles(project, track, b, half, false)?;
    // A client's kind and params last (`notYet`: a later step may lift either), after every
    // check that needs no spec (owner ruling 2026-11-25, #706, #757).
    if !bindings.internal() {
        if s.kind.builtin().is_none() {
            return Err(not_yet(&s.kind));
        }
        client_params(&s.kind, &s.params)?;
    }
    Ok(())
}

/// A built-in's track-kind fit is the model's contract, not D47's extension point: it binds
/// internal applies too, and only a schema step changes it (scope rule, sub-project 4 spec,
/// Task 3/5 design note). A pack kind's track is client policy alone (`reason: notYet`).
fn check_kind(track: &Track, kind: &TransitionKindName) -> Result<(), CoreError> {
    let fits = match track.kind {
        TrackKind::Video => kind.builtin() != Some(TransitionKind::Crossfade),
        TrackKind::Audio => kind.builtin() == Some(TransitionKind::Crossfade),
        TrackKind::Caption => false,
    };
    if fits {
        return Ok(());
    }
    Err(CoreError::new(
        "TRACK_KIND_MISMATCH",
        format!(
            "a {kind} transition cannot go on {} track {}",
            kind_name(track.kind),
            track.id
        ),
    )
    .with_details(json!({ "track": track.id, "trackKind": kind_name(track.kind), "kind": kind }))
    .with_fix("use dissolve on video tracks and crossfade on audio tracks"))
}

/// `INVALID_OP {reason: notYet}`: a client may not set a kind this build does not draw until
/// 8H pins the pack that declares it (arch D47, #314). Replay and internal applies take one.
fn not_yet(kind: &TransitionKindName) -> CoreError {
    CoreError::new(
        "INVALID_OP",
        format!("{kind} transitions cannot be set yet"),
    )
    .with_details(json!({ "reason": "notYet", "kind": kind }))
    .with_fix("use dissolve on video tracks and crossfade on audio tracks")
}

/// The structural rule of a transition's parameters, in every mode: at most
/// [`MAX_TRANSITION_PARAMS_STRUCTURAL`], each name 1 to 64 bytes with no `.`, `#` or control
/// character, finite floats (`INVALID_OP`/`INVALID_RANGE`, [`kind_params`]). Built-in kinds
/// and the client cap are policy ([`client_params`]).
pub(crate) fn params_error(params: &BTreeMap<String, ParamValue>) -> Option<CoreError> {
    kind_params::check_params(
        "a transition",
        "params",
        params,
        MAX_TRANSITION_PARAMS_STRUCTURAL,
    )
    .err()
}

/// A client's parameters (policy, until 8H pins packs): none for a built-in kind, at most
/// [`MAX_TRANSITION_PARAMS`] (`INVALID_OP {reason: notYet}`, path `params`).
fn client_params(
    kind: &TransitionKindName,
    params: &BTreeMap<String, ParamValue>,
) -> Result<(), CoreError> {
    let why = if kind.builtin().is_some() && !params.is_empty() {
        format!("a {kind} transition takes no parameters yet")
    } else if params.len() > MAX_TRANSITION_PARAMS {
        format!(
            "a transition holds at most {MAX_TRANSITION_PARAMS} parameters, not {}",
            params.len()
        )
    } else {
        return Ok(());
    };
    Err(CoreError::new("INVALID_OP", why)
        .with_details(json!({
            "reason": "notYet", "path": "params", "kind": kind, "count": params.len(),
            "max": MAX_TRANSITION_PARAMS
        }))
        .with_fix("drop the parameters a built-in kind does not take"))
}

/// The values of `params` canonical (`-0.0` stored as `0.0`, as a restore stores it) and the
/// assets they name existing (structural), placeholders resolved.
fn resolve_param_assets(
    project: &Project,
    params: &BTreeMap<String, ParamValue>,
    bindings: &Bindings,
) -> Result<BTreeMap<String, ParamValue>, CoreError> {
    let mut out = params.clone();
    for (k, v) in &mut out {
        crate::ops::util::normalize_value(&format!("params.{k}"), v)?;
        if let Some(a) = v.asset_mut() {
            *a = bindings.resolve(a)?;
            asset(project, a)?;
        }
    }
    Ok(out)
}

/// The source a centred transition reads past the cut: `half` after the outgoing item's end
/// (`outgoing`), or before the incoming item's start.
fn check_handles(
    project: &Project,
    track: &Track,
    index: usize,
    half: Rational,
    outgoing: bool,
) -> Result<(), CoreError> {
    let it = &track.items[index];
    let (need, have) = match (&it.body, outgoing) {
        (
            ItemBody::Clip {
                source_in,
                speed,
                asset: a,
            },
            true,
        ) => {
            let length = media_duration(asset(project, a)?)?;
            let used = source_in.checked_add(it.duration.checked_mul(*speed)?)?;
            (half.checked_mul(*speed)?, length.checked_sub(used)?)
        }
        (
            ItemBody::Clip {
                source_in, speed, ..
            },
            false,
        ) => (half.checked_mul(*speed)?, *source_in),
        (ItemBody::Nested { source_in, .. }, false) => (half, *source_in),
        _ => return Ok(()),
    };
    if need <= have {
        return Ok(());
    }
    Err(CoreError::new(
        "TRANSITION_NO_HANDLES",
        format!(
            "item {} has {have} s of source past the cut; the transition reads {need} s",
            it.id
        ),
    )
    .with_details(json!({ "item": it.id, "need": need, "have": have,
                          "side": if outgoing { "out" } else { "in" } }))
    .with_fix("trim the items to leave source past the cut, or use a shorter transition"))
}

pub(crate) fn apply(
    project: &mut Project,
    op: &Op,
    bindings: &mut Bindings,
    ids: &mut dyn IdAlloc,
    diff: &mut OpDiff<'_>,
) -> Result<Vec<Op>, CoreError> {
    let s = payload(op)?;
    let plan = validate(project, s, bindings)?;
    let id = match plan.update {
        Some(_) => s.id.clone(),
        None => bindings.create(project, &s.id, IdKind::Transition, ids)?,
    };
    let track = plan.track.get_mut(project);
    let track_id = track.id.clone();
    let new = Transition {
        id: id.clone(),
        between: plan.between,
        kind: s.kind.clone(),
        duration: s.duration,
        curve: s.curve,
        params: plan.params,
    };
    let inverse: Op = match plan.update {
        Some(i) => {
            let old = std::mem::replace(&mut track.transitions[i], new);
            diff.record_on(&track_id, EntityKind::Transition, &id, ChangeKind::Updated);
            restore(old, &track_id).into()
        }
        None => {
            track.transitions.push(new);
            sort_transitions(track);
            diff.record_on(&track_id, EntityKind::Transition, &id, ChangeKind::Added);
            TransitionRemove { transition: id }.into()
        }
    };
    Ok(vec![inverse])
}

/// The internal set that puts transition `t` back on `track` as it was.
pub(crate) fn restore(t: Transition, track: &str) -> TransitionSet {
    TransitionSet {
        id: t.id,
        track: track.to_string(),
        between: t.between,
        kind: t.kind,
        duration: t.duration,
        curve: t.curve,
        params: t.params,
    }
}

/// Sets `transition.out` on the outgoing item and `transition.in` on the incoming one, on the
/// track it uses; creates the transition (a `$name` id; a create or restore with a literal id
/// comes from the diff, an update touches it).
pub(crate) fn footprint(op: &Op, op_diff: &Diff) -> Footprint {
    let Op::TransitionSet(s) = op else {
        return Footprint::on(None, op_diff);
    };
    let mut f = Footprint::on(Some(&s.track), op_diff);
    f.touches
        .push((s.between[0].clone(), Touch::Param(OUT.to_string())));
    f.touches
        .push((s.between[1].clone(), Touch::Param(IN.to_string())));
    if s.id.starts_with('$') {
        f.creates.push(s.id.clone());
    }
    f.uses.push(s.track.clone());
    f.uses.extend(
        s.params
            .values()
            .filter_map(ParamValue::asset)
            .map(str::to_string),
    );
    f
}

/// No timeline positions.
pub(crate) fn positions_mut(_op: &mut Op) -> Vec<(String, &mut Rational)> {
    Vec::new()
}

/// No item-relative values.
pub(crate) fn offsets_mut(_op: &mut Op) -> Vec<(String, &mut Rational)> {
    Vec::new()
}

/// The inverse is one op.
pub(crate) fn inverse_len(_op: &Op, _own: &Diff) -> usize {
    1
}

/// The wire name.
pub(crate) const NAME: &str = "transition.set";
/// Whether the op is produced only as an inverse and never accepted from clients (a restore,
/// a literal id naming no transition, is internal).
pub(crate) const INTERNAL: bool = false;

/// Every id reference the op carries, mutably: its id, the track, the two items and the assets
/// its parameters name.
pub(crate) fn refs_mut(op: &mut Op) -> Vec<&mut String> {
    match op {
        Op::TransitionSet(s) => {
            let TransitionSet {
                id,
                track,
                between,
                params,
                ..
            } = s;
            let [a, b] = between;
            let mut out = vec![id, track, a, b];
            out.extend(params.values_mut().filter_map(ParamValue::asset_mut));
            out
        }
        _ => Vec::new(),
    }
}

/// Every id the op names (the fields [`refs_mut`] lists).
pub(crate) fn ids(op: &Op) -> Vec<&str> {
    match op {
        Op::TransitionSet(s) => {
            let mut out = vec![s.id.as_str(), &s.track, &s.between[0], &s.between[1]];
            out.extend(s.params.values().filter_map(ParamValue::asset));
            out
        }
        _ => Vec::new(),
    }
}

/// The placeholder the op binds to a newly allocated id, if any.
pub(crate) fn allocates(op: &Op) -> Option<&str> {
    match op {
        Op::TransitionSet(s) => Some(s.id.as_str()).filter(|id| id.starts_with('$')),
        _ => None,
    }
}
