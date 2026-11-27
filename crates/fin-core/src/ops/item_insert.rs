//! `item.insert`: places an item of any kind on a track.
//!
//! - `ripple`: at a boundary (or in a gap / past the end); later items on the track move by
//!   its duration.
//! - `overwrite` (plan 4C Decision 18): anywhere; the range it covers is carved
//!   ([`crate::ops::util::carve`]: covered items removed, overlapping ones trimmed, an item
//!   strictly containing it `OVERWRITE_SPLITS_ITEM`). Nothing moves and no shift is recorded.
//!   Its inverse is `item.remove` (lift), then the carve's inverses (`strict` trims back, lift
//!   restores), so an undo never carves.
//!
//! Per kind (plan 4C Task 7; policy unless noted):
//! - `clip` on a video or audio track needs a `media` asset with that stream
//!   (`TRACK_KIND_MISMATCH`, structural) and a positive speed (structural);
//! - `image` (an `image`/`svg` asset), `graphic` (a `lottieTemplate` asset) and `adjustment`
//!   go on video tracks; `caption` goes on caption tracks;
//! - a caption's style exists and its overrides are style values (structural; ranges policy),
//!   its words are at least one, ordered and not overlapping (structural), inside the item
//!   (policy, plan 4C Task 19) and at most [`crate::captions::MAX_CAPTION_WORDS`]
//!   (`CAPTION_TOO_LONG`, policy);
//! - `nested` (plan 6D Task 6, 4C Decision 48) goes on video tracks and shows an existing
//!   timeline (`NOT_FOUND`, structural) that neither is nor reaches, through nested items, the
//!   one it goes on, in at most [`crate::eval::MAX_NESTING`] timelines in all (`NESTED_CYCLE`,
//!   structural: [`crate::ops::util::check_nesting`]); its `sourceIn` is not negative and, on
//!   insert only, `sourceIn + duration` ends within the nested timeline (`INVALID_RANGE`,
//!   policy; speed is 1). A restore or move does not re-check the end: the nested timeline's
//!   length changes with its own edits, as the trims and slips of a nested item are bounded
//!   by 0 alone;
//! - `generator` (schema 9, arch D47) goes on video tracks (a client's rule,
//!   `TRACK_KIND_MISMATCH {reason: notYet}`); the assets its params name exist (structural).
//!   A client may not create one until 8H (`INVALID_OP {reason: notYet}`); replay and
//!   internal applies (restores, undo) take it on any track, for symmetry with transitions
//!   (a generator that sounds would be a schema step);
//! - a graphic's slots must be its template's (`SLOT_UNKNOWN`) with values of the slot's kind
//!   (`PARAM_TYPE`), both structural, in range (policy; plan 4C Task 11).

use serde_json::json;

use crate::error::CoreError;
use crate::eval::timeline_of;
use crate::ids::{IdAlloc, IdKind};
use crate::model::{Asset, AssetKind, Item, ItemBody, ParamValue, Project, Track, TrackKind};
use crate::ops::util::kind_params::{MAX_KIND_PARAMS, check_params};
use crate::ops::util::param_check::check_value;
use crate::ops::util::{
    OpDiff, TrackAt, asset, carve, check_caption, check_carve, check_frame, check_kind,
    check_nesting, check_source, check_speed, check_unlocked, check_word_count, clip_containing,
    frame_of, insert_inside, invalid_range, kind_name, normalize_body, place, policy_frame, ripple,
    track_index, wrong_op,
};
use crate::ops::{Bindings, DeleteMode, InsertMode, ItemInsert, ItemRemove, Op};
use crate::rebase::Footprint;
use crate::time::Rational;
use crate::tx::{ChangeKind, Diff};
use crate::view::timeline_end;

fn payload(op: &Op) -> Result<&ItemInsert, CoreError> {
    match op {
        Op::ItemInsert(i) => Ok(i),
        _ => Err(wrong_op(op)),
    }
}

/// Checks an item `body` against the track it goes on (on timeline `host`) and the asset or
/// timeline it names (resolved through `bindings`): the structural checks always, the policy
/// ones unless replaying. Shared with `item.restore`, `item.move` and the track and timeline
/// restores.
pub(crate) fn check_body(
    project: &Project,
    host: &str,
    track: &Track,
    body: &ItemBody,
    duration: Rational,
    frame: Rational,
    bindings: &Bindings,
) -> Result<(), CoreError> {
    let named = |a: &str| -> Result<&Asset, CoreError> { asset(project, &bindings.resolve(a)?) };
    let (want, assets): (TrackKind, &[AssetKind]) = match body {
        ItemBody::Clip {
            asset: a,
            source_in,
            speed,
        } => {
            let a = named(a)?;
            check_kind(track, a)?;
            check_speed(*speed)?;
            if bindings.policy() {
                check_source(frame, a, *source_in, duration, *speed)?;
            }
            return Ok(());
        }
        ItemBody::Nested {
            timeline,
            source_in,
        } => {
            let shown = bindings.resolve(timeline)?;
            // The cycle first: a restored timeline that nests itself is not in the project yet.
            check_nesting(project, host, &shown)?;
            timeline_of(project, &shown)?;
            if bindings.policy() && source_in.is_negative() {
                return Err(invalid_range(
                    "sourceIn must not be negative",
                    json!({ "sourceIn": source_in, "min": Rational::zero() }),
                    "use a sourceIn of 0 or more",
                ));
            }
            (TrackKind::Video, &[])
        }
        ItemBody::Image { asset: a } => {
            named(a)?;
            (TrackKind::Video, &[AssetKind::Image, AssetKind::Svg])
        }
        ItemBody::Graphic {
            asset: a, slots, ..
        } => {
            // Slots are checked against the template's (plan 4C Task 11).
            if let Some(template) = &named(a)?.lottie {
                for (slot, v) in slots {
                    let spec = crate::params::slot_spec(template, a, slot)?;
                    let path = format!("slots.{slot}");
                    check_value(project, spec, &path, &mut v.clone(), bindings)?;
                }
            }
            (TrackKind::Video, &[AssetKind::LottieTemplate])
        }
        ItemBody::Adjustment {} => (TrackKind::Video, &[]),
        // No spec to check `params` against until 8H pins a pack's: only the assets they name
        // must exist and the map keep its structural bounds (`kind_params`), as every id and
        // float an item carries.
        ItemBody::Generator { params, .. } => {
            for a in params.values().filter_map(ParamValue::asset) {
                named(a)?;
            }
            check_params("a generator", "params", params, MAX_KIND_PARAMS)?;
            (TrackKind::Video, &[])
        }
        ItemBody::Caption { block } => {
            check_caption(project, block, None, bindings)?;
            (TrackKind::Caption, &[])
        }
    };
    // Replay stops here. The track kind an item fits (`want`) is policy, not structure, and for
    // a generator the client's alone (`reason: notYet`): one on an audio or caption track
    // replays, and is restored by an undo, as written. That is for symmetry with transitions
    // (a pack kind takes any track in replay and internal applies), not a promise: an audio
    // generator itself (audio effects, `audio.*` params, masks on it) is a schema step, as
    // every model rule outside D47's pack kinds and their params is (sub-project 4 spec,
    // Task 3/5 design note).
    if !bindings.policy() {
        return Ok(());
    }
    check_frame(frame, duration)?;
    let kind = body.kind_name();
    let generator = matches!(body, ItemBody::Generator { .. });
    if track.kind != want && !(generator && bindings.internal()) {
        let mut details =
            json!({ "track": track.id, "trackKind": kind_name(track.kind), "kind": kind });
        if generator {
            details["reason"] = json!("notYet");
        }
        return Err(CoreError::new(
            "TRACK_KIND_MISMATCH",
            format!(
                "a {kind} item cannot go on {} track {}",
                kind_name(track.kind),
                track.id
            ),
        )
        .with_details(details)
        .with_fix(format!("put it on a {} track", kind_name(want))));
    }
    if let Some(a) = body.asset() {
        let a = named(a)?;
        if !assets.contains(&a.kind) {
            return Err(CoreError::new(
                "INVALID_OP",
                format!("asset {} cannot be shown by a {kind} item", a.id),
            )
            .with_details(json!({ "asset": a.id, "assetKind": a.kind, "kind": kind }))
            .with_fix(match body {
                ItemBody::Image { .. } => "use an image or svg asset",
                _ => "use a lottieTemplate asset",
            }));
        }
    }
    Ok(())
}

/// A generator `body`'s refusal for want of a spec (`details.reason: notYet`, client policy:
/// its track kind) from [`check_body`]'s `result`, held back so the caller raises it after the
/// checks that need no spec (owner ruling 2026-11-25, #706, #757). It is the last check
/// `check_body` makes of a generator, so none is skipped. Any other refusal is raised.
pub(crate) fn defer_not_yet(
    body: &ItemBody,
    result: Result<(), CoreError>,
) -> Result<Option<CoreError>, CoreError> {
    match result {
        Err(e)
            if matches!(body, ItemBody::Generator { .. })
                && e.details["reason"] == json!("notYet") =>
        {
            Ok(Some(e))
        }
        r => r.map(|()| None),
    }
}

/// `INVALID_OP {reason: notYet}`: a client may not create a generator item until 8H pins the
/// pack that declares its kind (no `ParamSpec` to check its params against). Replay and
/// internal applies take one (schema 9 holds the member; arch D47, #314).
fn not_yet(generator: &crate::model::KindName) -> CoreError {
    CoreError::new(
        "INVALID_OP",
        format!("generator items cannot be created yet ({generator})"),
    )
    .with_details(json!({ "reason": "notYet", "kind": "generator", "generator": generator }))
    .with_fix("generators arrive with plugin packs; edit an existing generator item instead")
}

/// A new nested item's `sourceIn + duration` ends within the timeline it shows (its last item
/// end; speed is 1), like a clip's source range within its asset (`INVALID_RANGE`, policy).
fn check_nested_end(
    project: &Project,
    shown: &str,
    source_in: Rational,
    duration: Rational,
) -> Result<(), CoreError> {
    let length = timeline_end(timeline_of(project, shown)?)?;
    if source_in.checked_add(duration)? <= length {
        return Ok(());
    }
    let max = length.checked_sub(source_in)?.max(Rational::zero());
    Err(invalid_range(
        format!("sourceIn + duration runs past the end of timeline {shown}"),
        json!({ "sourceIn": source_in, "duration": duration, "timeline": shown,
                "timelineDuration": length, "max": max }),
        if max.is_positive() {
            format!("use a duration of at most {max}s from this sourceIn")
        } else {
            format!("use a sourceIn before {length}s, or nest a timeline with items on it")
        },
    ))
}

/// Resolves the ids a body names through `bindings`.
pub(crate) fn resolve_body(body: &mut ItemBody, bindings: &Bindings) -> Result<(), CoreError> {
    for r in body.refs_mut() {
        *r = bindings.resolve(r)?;
    }
    Ok(())
}

/// Resolves the ids a restored item names through `bindings`: its body's, its effects' and
/// keyframes' asset values, its mask's matte (schema 7; a free string that names no asset
/// is kept as it is) and its mask list's matte assets and tracks (arch D47). Shared by every restore that brings an item back.
pub(crate) fn resolve_item_refs(item: &mut Item, bindings: &Bindings) -> Result<(), CoreError> {
    resolve_body(&mut item.body, bindings)?;
    let common = &mut item.common;
    let effects = common
        .effects
        .iter_mut()
        .flat_map(|e| e.params.values_mut());
    let keys = common
        .keyframes
        .values_mut()
        .flatten()
        .map(|k| &mut k.value);
    let matte = common.mask.as_mut().map(|m| &mut m.matte);
    // A mask list entry's matte asset or matte track (arch D47).
    let sources = common.masks.iter_mut().filter_map(|m| m.source.refs_mut());
    for r in effects
        .chain(keys)
        .filter_map(ParamValue::asset_mut)
        .chain(matte)
        .chain(sources)
    {
        *r = bindings.resolve(r)?;
    }
    Ok(())
}

pub(crate) fn validate(
    project: &Project,
    op: &Op,
    bindings: &Bindings,
) -> Result<TrackAt, CoreError> {
    let i = payload(op)?;
    let ti = track_index(project, &bindings.resolve(&i.track)?)?;
    let track = ti.get(project);
    // The lock first, as `param.set` and `effect.add`: a locked track is the conflict a person
    // resolves, which a generator's `notYet` (an update to wait for) must not mask (#706).
    // Policy only, as the `notYet` is client only: replay runs neither.
    check_unlocked(track, None, bindings)?;
    // A generator's `notYet`s (its kind, its track) wait for every check that needs no spec:
    // the body's, the position's and the carve's (#757).
    let deferred = defer_not_yet(
        &i.body,
        check_body(
            project,
            &project.timelines[ti.timeline].id,
            track,
            &i.body,
            i.duration,
            frame_of(project, ti)?,
            bindings,
        ),
    )?;
    if let ItemBody::Nested {
        timeline,
        source_in,
    } = &i.body
        && bindings.policy()
    {
        check_nested_end(
            project,
            &bindings.resolve(timeline)?,
            *source_in,
            i.duration,
        )?;
    }
    // Words of a new caption lie inside it (policy; later edits may move them out, Decision 13),
    // and are at most `MAX_CAPTION_WORDS`.
    if let ItemBody::Caption { block } = &i.body {
        check_word_count(&i.id, block.words.len(), bindings)?;
        check_caption(project, block, Some(i.duration), bindings)?;
    }
    // Policy (skipped on replay). An insert inside an item also overlaps it, which replay
    // still rejects through the structural track check.
    if bindings.policy() {
        if i.at < Rational::zero() {
            return Err(invalid_range(
                "insert position must not be negative",
                json!({ "at": i.at, "min": Rational::zero() }),
                "insert at 0 or later",
            ));
        }
        if i.mode == InsertMode::Ripple
            && let Some(other) = clip_containing(track, i.at)?
        {
            return Err(insert_inside(other, i.at)?);
        }
    }
    // Structural (the one-frame remainder is policy), and before the id is allocated (an op
    // that fails takes no id).
    if i.mode == InsertMode::Overwrite {
        let frame = policy_frame(project, ti, bindings)?;
        check_carve(track, i.at, i.at.checked_add(i.duration)?, frame)?;
    }
    if let ItemBody::Generator { generator, .. } = &i.body
        && !bindings.internal()
    {
        return Err(not_yet(generator));
    }
    if let Some(e) = deferred {
        return Err(e);
    }
    bindings.check_new(project, &i.id, IdKind::of_item(&i.body))?;
    Ok(ti)
}

pub(crate) fn apply(
    project: &mut Project,
    op: &Op,
    bindings: &mut Bindings,
    ids: &mut dyn IdAlloc,
    diff: &mut OpDiff<'_>,
) -> Result<Vec<Op>, CoreError> {
    let ti = validate(project, op, bindings)?;
    let i = payload(op)?;
    let mut body = i.body.clone();
    normalize_body(&mut body)?;
    resolve_body(&mut body, bindings)?;
    let id = bindings.create(project, &i.id, IdKind::of_item(&body), ids)?;
    let frame = policy_frame(project, ti, bindings)?;
    let track = ti.get_mut(project);
    let carved = match i.mode {
        InsertMode::Ripple => {
            ripple(track, i.at, i.duration)?;
            Vec::new()
        }
        InsertMode::Overwrite => carve(track, i.at, i.at.checked_add(i.duration)?, frame, diff)?,
    };
    place(track, Item::new(id.clone(), i.at, i.duration, body));
    diff.record_item(&track.id, &id, ChangeKind::Added);
    let mode = match i.mode {
        InsertMode::Ripple => {
            diff.shift(&track.id, i.at, i.duration);
            DeleteMode::Ripple
        }
        InsertMode::Overwrite => DeleteMode::Lift,
    };
    let mut inverse = vec![ItemRemove { id, mode }.into()];
    inverse.extend(carved);
    Ok(inverse)
}

/// Creates the item on its track, using the track and the asset it shows (an overwrite's diff
/// adds the items it removed and the edges it trimmed).
pub(crate) fn footprint(op: &Op, op_diff: &Diff) -> Footprint {
    let Op::ItemInsert(i) = op else {
        return Footprint::on(None, op_diff);
    };
    let mut f = Footprint::on(Some(&i.track), op_diff);
    f.creates.push(i.id.clone());
    f.uses.extend(i.body.asset().map(str::to_string));
    if let ItemBody::Nested { timeline, .. } = &i.body {
        f.uses.push(timeline.clone());
    }
    if let ItemBody::Caption { block } = &i.body
        && !block.style.starts_with(crate::captions::PRESET_PREFIX)
    {
        f.uses.push(block.style.clone());
    }
    if let ItemBody::Graphic { slots: values, .. } | ItemBody::Generator { params: values, .. } =
        &i.body
    {
        f.uses.extend(
            values
                .values()
                .filter_map(ParamValue::asset)
                .map(str::to_string),
        );
    }
    f.uses.push(i.track.clone());
    f
}

/// `at`, on the insert's track.
pub(crate) fn positions_mut(op: &mut Op) -> Vec<(String, &mut Rational)> {
    match op {
        Op::ItemInsert(i) => vec![(i.track.clone(), &mut i.at)],
        _ => Vec::new(),
    }
}

/// No item-relative values.
pub(crate) fn offsets_mut(_op: &mut Op) -> Vec<(String, &mut Rational)> {
    Vec::new()
}

/// A ripple insert inverts to one `item.remove`; an overwrite to that plus one op per item it
/// carved (each records one change, after which the insert records its `added` one).
pub(crate) fn inverse_len(op: &Op, own: &Diff) -> usize {
    match op {
        Op::ItemInsert(i) if i.mode == InsertMode::Overwrite => own.changes.len(),
        _ => 1,
    }
}

/// The wire name.
pub(crate) const NAME: &str = "item.insert";
/// Whether the op is produced only as an inverse and never accepted from clients.
pub(crate) const INTERNAL: bool = false;

/// Every id reference the op carries, mutably: the new id, the track and what the body names.
pub(crate) fn refs_mut(op: &mut Op) -> Vec<&mut String> {
    let Op::ItemInsert(i) = op else {
        return Vec::new();
    };
    let ItemInsert {
        id, track, body, ..
    } = &mut **i;
    let mut out = vec![id, track];
    out.extend(body.refs_mut());
    out
}

/// Every id the op names (the fields [`refs_mut`] lists).
pub(crate) fn ids(op: &Op) -> Vec<&str> {
    let Op::ItemInsert(i) = op else {
        return Vec::new();
    };
    let mut out = vec![i.id.as_str(), i.track.as_str()];
    out.extend(i.body.ids());
    out
}

/// The placeholder the op binds to a newly allocated id, if any.
pub(crate) fn allocates(op: &Op) -> Option<&str> {
    match op {
        Op::ItemInsert(i) => Some(i.id.as_str()).filter(|id| id.starts_with('$')),
        _ => None,
    }
}
