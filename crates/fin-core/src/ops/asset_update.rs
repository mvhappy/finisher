//! `asset.update` (schema 8, plan 7G Task 9, OD3, Decision 11): replaces an asset's file in
//! place. The asset keeps its id (so every item, effect, mask and pin naming it still does) and
//! takes the new `path`, `fingerprint` and probe fields (those of [`crate::ops::AssetAdd`]);
//! its kind and bin stay. An absent probe field clears that field. The inverse is an
//! `asset.update` carrying the previous values, so undo and rebase put the old file back.
//!
//! Refusals are `ASSET_UPDATE_INVALID {asset, reason, …}`, which `fin` reports as they are:
//! - `kindChanged {kind, to?, fields?}` (structural): `kind`, when sent, is not the asset's, or
//!   the probe fields are another kind's (`fields`: those the asset's kind does not carry);
//! - `slotsMissing {slots}` (structural, as `item.insert` checks a graphic's slots against
//!   its template): a template that lacks a slot some graphic showing the asset sets, as a
//!   value or as keyframes (`slots.<id>`);
//! - `sameContent {fingerprint}` (policy): the new file's fingerprint is the asset's;
//! - `tooShort {needed, got, items}` (policy, as `item.insert` checks a clip's source): the
//!   longest source range a clip showing the asset uses, `sourceIn + duration × speed` over
//!   every timeline, runs past the **new** duration.
//!
//! The asset's own shapes are `asset.add`'s ([`asset_add::check_probe`]: `INVALID_OP`,
//! `INVALID_RANGE`); a missing asset is `NOT_FOUND`; an item on a video or audio track keeps
//! the stream its track plays (`TRACK_KIND_MISMATCH`, as `asset.reprobe`). The diff records
//! the asset's `path`, `fingerprint` and each probe field its kind carries as parameters.

use std::collections::BTreeSet;

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::error::CoreError;
use crate::ids::IdAlloc;
use crate::model::{
    Asset, AssetKind, AudioInfo, FontFile, ImageInfo, ItemBody, LottieInfo, LutInfo, Project,
    VideoInfo,
};
use crate::ops::asset_add::{check_probe, check_streams, kind_fields, kind_name, present};
use crate::ops::util::{OpDiff, check_kind, items, not_found, wrong_op};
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
    /// What the new file probed as; when sent it must be the asset's kind (`kindChanged`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(with = "AssetKind")]
    pub kind: Option<AssetKind>,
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

/// The longest source range clips showing `id` use (`sourceIn + duration × speed`), with the
/// clips whose range runs past `got`; `None` when no clip shows it.
fn longest_use(
    project: &Project,
    id: &str,
    got: Rational,
) -> Result<Option<(Rational, Vec<String>)>, CoreError> {
    let mut needed: Option<Rational> = None;
    let mut past = Vec::new();
    for item in items(project) {
        if let ItemBody::Clip {
            asset,
            source_in,
            speed,
        } = &item.body
            && asset == id
        {
            let end = source_in.checked_add(item.duration.checked_mul(*speed)?)?;
            if end > got {
                past.push(item.id.clone());
            }
            needed = Some(needed.map_or(end, |n| n.max(end)));
        }
    }
    Ok(needed.map(|n| (n, past)))
}

/// Checks the update of asset `id` against `project`: the checks of the module docs.
fn validate(
    project: &Project,
    u: &AssetUpdate,
    id: &str,
    bindings: &Bindings,
) -> Result<(), CoreError> {
    let asset = project
        .assets
        .get(id)
        .ok_or_else(|| not_found("asset", id))?;
    let kind = kind_name(asset.kind);
    if let Some(to) = u.kind.filter(|k| *k != asset.kind) {
        let to = kind_name(to);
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
    }
    if let Some(template) = &u.lottie {
        let declared: BTreeSet<&str> = template.slots.iter().map(|s| s.id.as_str()).collect();
        let missing: Vec<String> = slots_in_use(project, id)
            .into_iter()
            .filter(|s| !declared.contains(s.as_str()))
            .collect();
        if !missing.is_empty() {
            return Err(refused(
                id,
                "slotsMissing",
                format!(
                    "the new template of asset {id} lacks slots in use: {}",
                    missing.join(", ")
                ),
                "use a template with these slots, or reset them on the graphics first".into(),
                json!({ "slots": missing }),
            ));
        }
    }
    if bindings.policy()
        && let Some(got) = u.duration
        && let Some((needed, past)) = longest_use(project, id, got)?
        && needed > got
    {
        return Err(refused(
            id,
            "tooShort",
            format!("the new file of asset {id} is {got}s long; its clips use {needed}s"),
            format!("use a file at least {needed}s long, or trim the clips first"),
            json!({ "needed": needed, "got": got, "items": past }),
        ));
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
    Ok(())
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
    validate(project, u, &id, bindings)?;
    let asset = project
        .assets
        .get_mut(&id)
        .ok_or_else(|| not_found("asset", &id))?;
    let before = std::mem::replace(asset, updated(asset, u));
    let (_, allows) = kind_fields(before.kind);
    for param in FILE.iter().chain(allows) {
        diff.record_path_of(EntityKind::Asset, &id, None, param);
    }
    Ok(vec![
        AssetUpdate {
            id,
            kind: None,
            path: before.path,
            fingerprint: before.fingerprint,
            duration: before.duration,
            video: before.video,
            audio: before.audio,
            image: before.image,
            lottie: before.lottie,
            font: before.font,
            lut: before.lut,
        }
        .into(),
    ])
}

/// Sets the asset's file parameters (the probe fields its diff records come with it).
pub(crate) fn footprint(op: &Op, op_diff: &Diff) -> Footprint {
    let mut f = Footprint::on(None, op_diff);
    if let Op::AssetUpdate(u) = op {
        let probed = present(&as_add(u, AssetKind::Media));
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

/// Every id reference the op carries, mutably.
pub(crate) fn refs_mut(op: &mut Op) -> Vec<&mut String> {
    match op {
        Op::AssetUpdate(u) => vec![&mut u.id],
        _ => Vec::new(),
    }
}

/// Every id the op names (the fields [`refs_mut`] lists).
pub(crate) fn ids(op: &Op) -> Vec<&str> {
    match op {
        Op::AssetUpdate(u) => vec![u.id.as_str()],
        _ => Vec::new(),
    }
}

/// The placeholder the op binds to a newly allocated id, if any.
pub(crate) fn allocates(_: &Op) -> Option<&str> {
    None
}
