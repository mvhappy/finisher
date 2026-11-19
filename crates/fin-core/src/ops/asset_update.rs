//! `asset.update` (schema 8, plan 7G Task 9, OD3, Decision 11): replaces an asset's file in
//! place. The asset keeps its id (so every item, effect, mask and pin naming it still does) and
//! takes the new `path`, `fingerprint` and probe fields (those of [`crate::ops::AssetAdd`]);
//! its kind and bin stay. An absent probe field clears that field. `kind` is required, as in
//! `asset.add`: what the new file probed as. The inverse is an `asset.update` carrying the
//! previous values (and the asset's kind), so undo and rebase put the old file back.
//!
//! Refusals are `ASSET_UPDATE_INVALID {asset, reason, …}`, which `fin` reports as they are:
//! - `kindChanged {kind, to?, fields?}` (structural): `kind` is not the asset's (`to`), or the
//!   probe fields are another kind's (`fields`: those the asset's kind does not carry);
//! - `fontPinned {keys, missing}` (structural): a font pin names the asset and the new file
//!   lacks its face (`missing`: `{family, weight, italic}` of each). Otherwise the pins **move**
//!   (owner decision OD11, 2026-11-18): each pin naming the asset on another file is re-pointed
//!   to the face of the new file with its family, weight and slope, read from the new file's
//!   probe fields ([`crate::ops::util::pins`]; the op never reads font bytes), whether or not
//!   styles and captions use it. The diff records each moved `font/<key>`'s `sha256` (as
//!   `font.repin`, so a concurrent repin is `SAME_PARAM`), and the transaction's overflow check
//!   measures the captions using a moved face with its new file: probe fields carry no glyph
//!   metrics, so fin-core cannot say whether they changed, and every user of a moved face is
//!   measured again instead. Met by an internal apply (an undo or revert restoring an earlier
//!   file that lacks a face pinned since) the fix is to undo that pin first;
//! - `slotsMissing {slots, bySlot}` (structural, as `item.insert` checks a graphic's slots
//!   against its template): a template that lacks a slot some graphic showing the asset sets,
//!   as a value or as keyframes (`slots.<id>`), or declares it with another kind (`bySlot`:
//!   `"missing"` or `{expected, got}` per slot);
//! - `sameContent {fingerprint}` (policy): the new file's fingerprint is the asset's. The path
//!   may stay the same (owner decision OD12, 2026-11-18: a file changed on disk at its path is
//!   updated in place; there is no `asset.refresh`);
//! - `streamsMissing {streams}`, `frameRateChanged {from, to}` and `layoutChanged {what, from,
//!   to}` (`what`: `dimensions`, `rotation` or `channelLayout`) (policy, client edits; OD12 as
//!   the owner corrected it on 2026-11-18, [`media_format`]): a media asset or matte keeps the
//!   streams it had, its frame rate, picture size, rotation and channel count, since 6E's
//!   automatic refresh keys on these reasons. The audio rate and the pixel aspect may change.
//!   An internal apply (an undo restoring a file without a stream gained since) is judged per
//!   item instead: an item on a video or audio track keeps the stream its track plays
//!   (`TRACK_KIND_MISMATCH`, structural, as `asset.reprobe`);
//! - `tooShort {needed, got, items, transitions}` (policy, as `item.insert` checks a clip's
//!   source): the longest source range a clip showing the asset reads, `sourceIn + duration ×
//!   speed` plus the handle a centred transition reads past an outgoing clip's end (`duration
//!   / 2 × speed`, as `transition.set` checks it), over every timeline, runs past the **new**
//!   duration (`items`: the clips past it; `transitions`: those leaving them, whose handle they
//!   read). An incoming clip's handle lies before its `sourceIn`, which the file's length does
//!   not move. Met by an internal apply (an undo or revert restoring an older, shorter file) the
//!   fix names the clips to shorten instead. A transition restored without its handles (a
//!   restore skips `transition.set`'s handle check) can make an update refused even at the
//!   file's current length: accepted as policy, the timeline already reads past that file.
//!
//! The asset's own shapes are `asset.add`'s ([`asset_add::check_probe`]: `INVALID_OP`,
//! `INVALID_RANGE`); a missing asset is `NOT_FOUND`; an item on a video or audio track keeps
//! the stream its track plays (`TRACK_KIND_MISMATCH`, as `asset.reprobe`). The diff records
//! the asset's `path`, `fingerprint` and each probe field its kind carries as parameters, and
//! each moved pin's `font/<key>` `sha256`. The inverse is one `asset.update` with the previous
//! file and, in its internal `pins`, the moved pins as they were (a client may not send
//! `pins`, `INVALID_OP`); pins naming the asset that are not in it move as above.

use std::collections::{BTreeMap, BTreeSet};

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::error::CoreError;
use crate::ids::IdAlloc;
use crate::model::{
    Asset, AssetKind, AudioInfo, FontFile, FontPin, FontSource, ImageInfo, ItemBody, LottieInfo,
    LutInfo, Project, VideoInfo,
};
use crate::ops::asset_add::{check_probe, check_streams, kind_fields, kind_name, present};
use crate::ops::font_pin::entity;
use crate::ops::util::{
    OpDiff, check_kind, items, media_format, not_found, pins, tracks, wrong_op,
};
use crate::ops::{AssetAdd, Bindings, Op};
use crate::rebase::{Footprint, Touch};
use crate::time::Rational;
use crate::tx::{Diff, EntityKind};

/// The refusal code (`crates/fin/src/output_codes_agent.rs`, exit 3).
const CODE: &str = "ASSET_UPDATE_INVALID";
/// The file parameters every update sets, before the kind's probe fields.
const FILE: [&str; 2] = ["path", "fingerprint"];
/// The keyframe path prefix of a graphic's slots.
const SLOTS: &str = "slots.";

/// `asset.update`: asset `id` now points at `path` with what probing it found.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct AssetUpdate {
    pub id: String,
    /// What the new file probed as; it must be the asset's kind (`kindChanged`).
    pub kind: AssetKind,
    pub path: String,
    pub fingerprint: String,
    // Length in seconds (media, mattes, animated templates).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(with = "Rational")]
    pub duration: Option<Rational>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(with = "VideoInfo")]
    pub video: Option<VideoInfo>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(with = "AudioInfo")]
    pub audio: Option<AudioInfo>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(with = "ImageInfo")]
    pub image: Option<ImageInfo>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(with = "LottieInfo")]
    pub lottie: Option<LottieInfo>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(with = "FontFile")]
    pub font: Option<FontFile>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(with = "LutInfo")]
    pub lut: Option<LutInfo>,
    /// Internal (an inverse's): the font pins to put back as they were, by key.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub pins: BTreeMap<String, FontPin>,
}

impl From<AssetUpdate> for Op {
    fn from(op: AssetUpdate) -> Op {
        Op::AssetUpdate(Box::new(op))
    }
}

fn payload(op: &Op) -> Result<&AssetUpdate, CoreError> {
    match op {
        Op::AssetUpdate(u) => Ok(u),
        _ => Err(wrong_op(op)),
    }
}

/// `ASSET_UPDATE_INVALID` for `asset` with `reason` and the extra `details`.
fn refused(asset: &str, reason: &str, why: String, fix: String, details: Value) -> CoreError {
    let mut d = json!({ "asset": asset, "reason": reason });
    if let (Value::Object(d), Value::Object(extra)) = (&mut d, details) {
        d.extend(extra);
    }
    CoreError::new(CODE, why).with_details(d).with_fix(fix)
}

/// The update as the `asset.add` of `kind` it probed as, for the shared shape checks.
fn as_add(u: &AssetUpdate, kind: AssetKind) -> AssetAdd {
    AssetAdd {
        id: u.id.clone(),
        kind,
        path: u.path.clone(),
        fingerprint: u.fingerprint.clone(),
        duration: u.duration,
        video: u.video.clone(),
        audio: u.audio.clone(),
        image: u.image.clone(),
        lottie: u.lottie.clone(),
        font: u.font.clone(),
        lut: u.lut.clone(),
        bin: None,
    }
}

/// `asset` with the update's file and probe fields (kind, id and bin kept).
fn updated(asset: &Asset, u: &AssetUpdate) -> Asset {
    Asset {
        path: u.path.clone(),
        fingerprint: u.fingerprint.clone(),
        duration: u.duration,
        video: u.video.clone(),
        audio: u.audio.clone(),
        image: u.image.clone(),
        lottie: u.lottie.clone(),
        font: u.font.clone(),
        lut: u.lut.clone(),
        ..asset.clone()
    }
}

/// The slots graphics showing `id` set (as values or keyframes) that `template` lacks
/// (`"missing"`) or declares with another kind than the asset's current template
/// (`{expected, got}`).
fn slots_refused(
    project: &Project,
    asset: &Asset,
    template: &LottieInfo,
) -> BTreeMap<String, Value> {
    let kinds = |t: &LottieInfo| -> BTreeMap<String, String> {
        t.slots
            .iter()
            .map(|s| (s.id.clone(), s.kind.clone()))
            .collect()
    };
    let old = asset.lottie.as_ref().map(kinds).unwrap_or_default();
    let new = kinds(template);
    let mut out = BTreeMap::new();
    for slot in slots_in_use(project, &asset.id) {
        let why = match (new.get(&slot), old.get(&slot)) {
            (None, _) => json!("missing"),
            (Some(got), Some(expected)) if got != expected => {
                json!({ "expected": expected, "got": got })
            }
            _ => continue,
        };
        out.insert(slot, why);
    }
    out
}

/// The slot ids graphics showing `id` set, as values or keyframes.
fn slots_in_use(project: &Project, id: &str) -> BTreeSet<String> {
    let mut out = BTreeSet::new();
    for item in items(project) {
        if let ItemBody::Graphic { asset, slots, .. } = &item.body
            && asset == id
        {
            out.extend(slots.keys().cloned());
            let keyed = item.common.keyframes.keys();
            out.extend(keyed.filter_map(|p| p.strip_prefix(SLOTS).map(str::to_string)));
        }
    }
    out
}

/// What clips showing an asset read of it: the longest source range, the clips past the new
/// file's end and the transitions leaving those clips.
struct Use {
    needed: Rational,
    items: Vec<String>,
    transitions: Vec<String>,
}

/// The longest source range clips showing `id` read (`sourceIn + duration × speed`, plus
/// `duration / 2 × speed` past the end of a clip a transition leaves), with the clips whose
/// range runs past `got` and their transitions; `None` when no clip shows it.
fn longest_use(project: &Project, id: &str, got: Rational) -> Result<Option<Use>, CoreError> {
    let mut needed: Option<Rational> = None;
    let mut past = Vec::new();
    let mut handles = Vec::new();
    for track in tracks(project) {
        for item in &track.items {
            let ItemBody::Clip {
                asset,
                source_in,
                speed,
            } = &item.body
            else {
                continue;
            };
            if asset != id {
                continue;
            }
            let mut end = source_in.checked_add(item.duration.checked_mul(*speed)?)?;
            let out = track.transitions.iter().find(|t| t.between[0] == item.id);
            if let Some(t) = out {
                let half = t.duration.checked_div(Rational::from_int(2))?;
                end = end.checked_add(half.checked_mul(*speed)?)?;
            }
            if end > got {
                past.push(item.id.clone());
                handles.extend(out.map(|t| t.id.clone()));
            }
            needed = Some(needed.map_or(end, |n| n.max(end)));
        }
    }
    Ok(needed.map(|needed| Use {
        needed,
        items: past,
        transitions: handles,
    }))
}

/// `tooShort`: a client is told to pick a longer file; an internal apply (an undo or revert
/// restoring an older file) to shorten the clips first.
fn too_short(id: &str, got: Rational, used: Use, internal: bool) -> CoreError {
    let Use {
        needed,
        items: past,
        transitions,
    } = used;
    let names = past.join(", ");
    let handles = if transitions.is_empty() {
        String::new()
    } else {
        format!(
            "; or shorten or remove the transitions they read past their end: {}",
            transitions.join(", ")
        )
    };
    let (why, mut fix) = if internal {
        (
            format!(
                "restoring the earlier file of asset {id} ({got}s long) would cut clips that \
                 now read {needed}s of it: {names}"
            ),
            format!(
                "shorten {names} to read at most {got}s of the source (fin trim), then undo or \
                 revert again"
            ),
        )
    } else {
        (
            format!("the new file of asset {id} is {got}s long; its clips use {needed}s"),
            format!("use a file at least {needed}s long, or trim the clips first ({names})"),
        )
    };
    fix.push_str(&handles);
    refused(
        id,
        "tooShort",
        why,
        fix,
        json!({ "needed": needed, "got": got, "items": past, "transitions": transitions }),
    )
}

/// `fontPinned`: the new file lacks the faces of pins `keys`. A client is told to pick a file
/// with them or move the pins first; an internal apply (an undo or revert restoring an earlier
/// file) to undo the later pins first.
fn font_pinned(project: &Project, id: &str, keys: Vec<String>, internal: bool) -> CoreError {
    let list = keys.join(", ");
    let missing: Vec<Value> = keys
        .iter()
        .filter_map(|k| project.fonts.pins.get(k))
        .map(|p| json!({ "family": p.family, "weight": p.weight, "italic": p.italic }))
        .collect();
    let (why, fix) = if internal {
        (
            format!("the earlier file of asset {id} lacks faces pinned to it since: {list}"),
            format!(
                "undo the later pin of {list} first (fin undo), or repin it to another file \
                 (fin fonts repin), then undo or revert again"
            ),
        )
    } else {
        (
            format!("the new file of asset {id} lacks faces pinned to it: {list}"),
            "use a file with these faces, or repin them to another file first (fin fonts \
             repin; fin fonts unpin if no style or caption uses them)"
                .to_string(),
        )
    };
    let details = json!({ "keys": keys, "missing": missing });
    refused(id, "fontPinned", why, fix, details)
}

/// The format change of a media asset or matte a client may not make (`streamsMissing`,
/// `frameRateChanged`, `layoutChanged`, [`media_format`]).
fn format_changed(id: &str, asset: &Asset, u: &AssetUpdate) -> Result<(), CoreError> {
    if !matches!(asset.kind, AssetKind::Media | AssetKind::Matte) {
        return Ok(());
    }
    let before = (asset.video.as_ref(), asset.audio.as_ref());
    let Some(c) = media_format::changed(before, (u.video.as_ref(), u.audio.as_ref())) else {
        return Ok(());
    };
    Err(refused(
        id,
        c.reason,
        format!("the new file of asset {id} {}", c.what),
        "add the file as a new asset (fin asset add) and use it where you want it, or keep \
         the old file"
            .into(),
        c.details,
    ))
}

/// Checks the update of asset `id` against `project`: the checks of the module docs. Returns
/// the pins that move, with their new values.
fn validate(
    project: &Project,
    u: &AssetUpdate,
    id: &str,
    bindings: &Bindings,
) -> Result<Vec<(String, FontPin)>, CoreError> {
    if !bindings.internal() && !u.pins.is_empty() {
        return Err(
            CoreError::new("INVALID_OP", "only an inverse carries `pins`")
                .with_details(json!({ "op": NAME, "field": "pins" }))
                .with_fix(
                    "send the update without `pins`: the pins naming the asset move on their own",
                ),
        );
    }
    let asset = project
        .assets
        .get(id)
        .ok_or_else(|| not_found("asset", id))?;
    let kind = kind_name(asset.kind);
    if u.kind != asset.kind {
        let to = kind_name(u.kind);
        return Err(refused(
            id,
            "kindChanged",
            format!("asset {id} is a {kind} asset; the new file is a {to}"),
            format!(
                "replace it with a {kind} file, or add the file as a new asset (fin asset add)"
            ),
            json!({ "kind": kind, "to": to }),
        ));
    }
    let add = as_add(u, asset.kind);
    let (_, allows) = kind_fields(asset.kind);
    let foreign: Vec<&str> = present(&add)
        .into_iter()
        .filter(|f| !allows.contains(f))
        .collect();
    if !foreign.is_empty() {
        return Err(refused(
            id,
            "kindChanged",
            format!(
                "asset {id} is a {kind} asset; the new file carries {}",
                foreign.join(", ")
            ),
            format!(
                "replace it with a {kind} file, or add the file as a new asset (fin asset add)"
            ),
            json!({ "kind": kind, "fields": foreign }),
        ));
    }
    check_probe(&add)?;
    let moves = match pins::follow(project, id, u.font.as_ref(), &u.pins)? {
        Ok(moves) => moves,
        Err(keys) => return Err(font_pinned(project, id, keys, bindings.internal())),
    };
    if bindings.policy() {
        check_streams(&add)?;
        if u.fingerprint == asset.fingerprint {
            return Err(refused(
                id,
                "sameContent",
                format!("the new file of asset {id} has the content it already has"),
                "nothing to update: the asset already shows this file".into(),
                json!({ "fingerprint": u.fingerprint }),
            ));
        }
        if !bindings.internal() {
            format_changed(id, asset, u)?;
        }
    }
    if let Some(template) = &u.lottie {
        let by_slot = slots_refused(project, asset, template);
        if !by_slot.is_empty() {
            let slots: Vec<&String> = by_slot.keys().collect();
            let list: Vec<&str> = slots.iter().map(|s| s.as_str()).collect();
            return Err(refused(
                id,
                "slotsMissing",
                format!(
                    "the new template of asset {id} lacks slots in use, or declares them with \
                     another kind: {}",
                    list.join(", ")
                ),
                "use a template with these slots and kinds, or reset them on the graphics first"
                    .into(),
                json!({ "slots": slots, "bySlot": by_slot }),
            ));
        }
    }
    if bindings.policy()
        && let Some(got) = u.duration
        && let Some(used) = longest_use(project, id, got)?
        && used.needed > got
    {
        return Err(too_short(id, got, used, bindings.internal()));
    }
    let after = updated(asset, u);
    for timeline in &project.timelines {
        for track in &timeline.tracks {
            let shows = track.items.iter().any(|i| match &i.body {
                ItemBody::Clip { asset, .. } => asset == id,
                _ => false,
            });
            if shows {
                check_kind(track, &after)?;
            }
        }
    }
    Ok(moves)
}

pub(crate) fn apply(
    project: &mut Project,
    op: &Op,
    bindings: &mut Bindings,
    _ids: &mut dyn IdAlloc,
    diff: &mut OpDiff<'_>,
) -> Result<Vec<Op>, CoreError> {
    let u = payload(op)?;
    let id = bindings.resolve(&u.id)?;
    let moves = validate(project, u, &id, bindings)?;
    let asset = project
        .assets
        .get_mut(&id)
        .ok_or_else(|| not_found("asset", &id))?;
    let before = std::mem::replace(asset, updated(asset, u));
    let (_, allows) = kind_fields(before.kind);
    for param in FILE.iter().chain(allows) {
        diff.record_path_of(EntityKind::Asset, &id, None, param);
    }
    let mut old_pins = BTreeMap::new();
    for (key, pin) in moves {
        if let Some(held) = project.fonts.pins.get_mut(&key) {
            old_pins.insert(key.clone(), std::mem::replace(held, pin));
            diff.record_path_of(EntityKind::Font, &entity(&key), None, "sha256");
        }
    }
    Ok(vec![
        AssetUpdate {
            id,
            kind: before.kind,
            path: before.path,
            fingerprint: before.fingerprint,
            duration: before.duration,
            video: before.video,
            audio: before.audio,
            image: before.image,
            lottie: before.lottie,
            font: before.font,
            lut: before.lut,
            pins: old_pins,
        }
        .into(),
    ])
}

/// Sets the asset's file parameters (the probe fields its diff records come with it; so do the
/// moved pins' `font/<key>` `sha256`).
pub(crate) fn footprint(op: &Op, op_diff: &Diff) -> Footprint {
    let mut f = Footprint::on(None, op_diff);
    // The pins it moved follow the file: an unpin of one since is no conflict.
    let moved = op_diff
        .changes
        .iter()
        .filter(|c| c.kind == EntityKind::Font);
    f.follows.extend(moved.map(|c| c.id.clone()));
    if let Op::AssetUpdate(u) = op {
        let probed = present(&as_add(u, u.kind));
        for param in FILE.into_iter().chain(probed) {
            f.touches.push((u.id.clone(), Touch::Param(param.into())));
        }
    }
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

/// The inverse is one `asset.update`.
pub(crate) fn inverse_len(_op: &Op, _own: &Diff) -> usize {
    1
}

/// The wire name.
pub(crate) const NAME: &str = "asset.update";
/// Whether the op is produced only as an inverse and never accepted from clients.
pub(crate) const INTERNAL: bool = false;

/// Every id reference the op carries, mutably: the asset, and the asset each carried pin
/// names.
pub(crate) fn refs_mut(op: &mut Op) -> Vec<&mut String> {
    let Op::AssetUpdate(u) = op else {
        return Vec::new();
    };
    let mut out = vec![&mut u.id];
    for pin in u.pins.values_mut() {
        if let FontSource::Asset { asset } = &mut pin.source {
            out.push(asset);
        }
    }
    out
}

/// Every id the op names (the fields [`refs_mut`] lists).
pub(crate) fn ids(op: &Op) -> Vec<&str> {
    let Op::AssetUpdate(u) = op else {
        return Vec::new();
    };
    let mut out = vec![u.id.as_str()];
    for pin in u.pins.values() {
        if let FontSource::Asset { asset } = &pin.source {
            out.push(asset.as_str());
        }
    }
    out
}

/// The placeholder the op binds to a newly allocated id, if any.
pub(crate) fn allocates(_: &Op) -> Option<&str> {
    None
}
