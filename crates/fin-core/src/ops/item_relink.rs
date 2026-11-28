//! `item.relink` (plan 6E Task 28, owner decision OD2d): points item `item` at asset `asset`
//! in place of the one it shows, and changes nothing else about it: its id, place, source
//! range, speed, effects, masks, keyframes and link group stay. The inverse is an
//! `item.relink` back to the old asset.
//!
//! Item kinds: a clip (a span of a media asset) and an image item (a still or SVG). A graphic
//! is refused: its slot values are bound to its template's slots, and a changed template is
//! `asset.update`'s (with its `slotsMissing` check). A nested item shows a timeline, not an
//! asset; the other kinds show none (`INVALID_OP`, every apply mode).
//!
//! Checks (structural unless noted; policy is skipped on replay):
//! - the item and the asset exist (`NOT_FOUND`);
//! - a clip's new asset is a `media` asset with the stream its track plays
//!   (`TRACK_KIND_MISMATCH`, as `item.insert` and `asset.update`);
//! - (policy) the new asset is of a kind the item shows (`INVALID_OP {reason: kindChanged}`):
//!   media for a clip; an image or an svg for an image item, which shows either (as
//!   `item.insert` lets it);
//! - (policy) the new asset is not the one the item shows (`INVALID_OP {reason: sameAsset}`);
//! - (policy) the track is not locked (`TRACK_LOCKED`);
//! - (policy) a clip's source range fits the new asset: `sourceIn + duration × speed`, plus
//!   the handle a centred transition reads past the end of an outgoing clip (`duration / 2 ×
//!   speed`, as `transition.set` and `asset.update`'s `tooShort` read it), ends within the new
//!   asset's duration (`INVALID_RANGE`). An incoming clip's handle lies before its `sourceIn`,
//!   which the asset's length does not move. This is policy, as every source range within an
//!   asset is (sub-project 4 spec: "assets can be relinked"): what was committed replays as
//!   written, and a clip that ends up past its asset's end (a record replayed, an asset
//!   shortened by a stored edit) is eval's `SOURCE_OUT_OF_RANGE` warning, not an error.
//!
//! The op relinks the item alone, not its link group: the caller names every item to repoint
//! (6E Task 28 repoints every item on the branch that shows the old asset). The diff records
//! the item's `asset` parameter; the footprint touches it (`SAME_PARAM` with a concurrent
//! relink of the item) and uses the new asset (`REMOVED` when it was removed since). A
//! concurrent trim, slip or move of the item composes with it; one that leaves the clip past
//! the new asset's end is refused by the source-range check when it re-runs at the head, and a
//! move onto a track locked since by `TRACK_LOCKED`. A concurrent `item.split` of the item is
//! `SAME_PARAM`: the split copies the item's `asset` to its right part (its footprint touches
//! that parameter), and a relink that composed with it would leave the right part on the old
//! asset, which 6E Task 28 must not (every item that shows it is repointed).

use serde_json::json;

use crate::error::CoreError;
use crate::ids::IdAlloc;
use crate::model::{Asset, AssetKind, ItemBody, Project, Track};
use crate::ops::util::{
    OpDiff, asset, check_kind, check_unlocked, invalid_range, item_index, media_duration, wrong_op,
};
use crate::ops::{Bindings, ItemRelink, Op};
use crate::rebase::{Footprint, Touch};
use crate::time::Rational;
use crate::tx::Diff;

/// The parameter a relink sets.
const ASSET: &str = "asset";

fn payload(op: &Op) -> Result<&ItemRelink, CoreError> {
    match op {
        Op::ItemRelink(r) => Ok(r),
        _ => Err(wrong_op(op)),
    }
}

/// `INVALID_OP` naming the item and why.
fn refused(
    item: &str,
    reason: &str,
    message: String,
    fix: &str,
    details: serde_json::Value,
) -> CoreError {
    let mut d = json!({ "item": item, "reason": reason });
    if let (Some(d), Some(extra)) = (d.as_object_mut(), details.as_object()) {
        d.extend(extra.clone());
    }
    CoreError::new("INVALID_OP", message)
        .with_details(d)
        .with_fix(fix)
}

/// The asset id a clip or image `body` shows; `INVALID_OP` for any other kind.
fn shown<'a>(id: &str, body: &'a ItemBody) -> Result<&'a str, CoreError> {
    match body {
        ItemBody::Clip { asset, .. } | ItemBody::Image { asset } => Ok(asset),
        other => {
            let kind = other.kind_name();
            let why = match other {
                ItemBody::Graphic { .. } => {
                    "a graphic's slots belong to its template; update the template asset in place"
                }
                ItemBody::Nested { .. } => "a nested item shows a timeline, not an asset",
                _ => "it shows no asset",
            };
            Err(CoreError::new(
                "INVALID_OP",
                format!("a {kind} item cannot be relinked: {why}"),
            )
            .with_details(json!({ "item": id, "kind": kind }))
            .with_fix("relink a clip or an image item"))
        }
    }
}

/// The end of the source range clip `ci` of `track` reads: `sourceIn + duration × speed`,
/// plus the handle an outgoing transition reads past it.
fn source_end(
    track: &Track,
    ci: usize,
    source_in: Rational,
    speed: Rational,
) -> Result<(Rational, Option<String>), CoreError> {
    let it = &track.items[ci];
    let mut end = source_in.checked_add(it.duration.checked_mul(speed)?)?;
    let out = track.transitions.iter().find(|t| t.between[0] == it.id);
    if let Some(t) = out {
        let half = t.duration.checked_div(Rational::from_int(2))?;
        end = end.checked_add(half.checked_mul(speed)?)?;
    }
    Ok((end, out.map(|t| t.id.clone())))
}

/// Checks the relink of item `id` to asset `to`: the checks of the module docs.
fn validate(project: &Project, id: &str, to: &str, bindings: &Bindings) -> Result<(), CoreError> {
    let (ti, ci) = item_index(project, id)?;
    let track = ti.get(project);
    let it = &track.items[ci];
    let from = shown(id, &it.body)?;
    let new: &Asset = asset(project, to)?;
    if let ItemBody::Clip { .. } = it.body {
        check_kind(track, new)?;
    }
    if !bindings.policy() {
        return Ok(());
    }
    check_unlocked(track, Some(id), bindings)?;
    if from == to {
        return Err(refused(
            id,
            "sameAsset",
            format!("item {id} already shows asset {to}"),
            "name another asset: the item already shows this one",
            json!({ "asset": to }),
        ));
    }
    let old = asset(project, from)?;
    if family(old.kind) != family(new.kind) {
        return Err(refused(
            id,
            "kindChanged",
            format!(
                "item {id} shows {} asset {from}; asset {to} is {}",
                kind_label(old),
                kind_label(new)
            ),
            "relink it to an asset of the same kind, or insert a new item for this asset",
            json!({ "asset": to, "from": from, "kind": old.kind, "to": new.kind }),
        ));
    }
    let ItemBody::Clip {
        source_in, speed, ..
    } = it.body
    else {
        return Ok(());
    };
    let length = media_duration(new)?;
    let (end, transition) = source_end(track, ci, source_in, speed)?;
    if end > length {
        let handle = transition.as_ref().map_or(String::new(), |t| {
            format!(" (with the handle transition {t} reads)")
        });
        return Err(invalid_range(
            format!("item {id} reads its source to {end}s{handle}; asset {to} is {length}s long"),
            json!({ "item": id, "asset": to, "sourceIn": source_in, "duration": it.duration,
                    "speed": speed, "needed": end, "assetDuration": length,
                    "transition": transition }),
            format!(
                "use an asset at least {end}s long, or trim or slip item {id} to read at most \
                 {length}s of it first"
            ),
        ));
    }
    Ok(())
}

/// The kinds an item may show in each other's place: an image item shows an image or an svg
/// (`item.insert`'s set); every other kind only itself.
fn family(kind: AssetKind) -> AssetKind {
    match kind {
        AssetKind::Svg => AssetKind::Image,
        k => k,
    }
}

/// `a media asset`, `an image asset`, … for messages.
fn kind_label(a: &Asset) -> String {
    let name = serde_json::to_value(a.kind)
        .ok()
        .and_then(|v| v.as_str().map(str::to_string))
        .unwrap_or_else(|| "other".into());
    let article = if name.starts_with(['a', 'e', 'i', 'o', 'u']) {
        "an"
    } else {
        "a"
    };
    format!("{article} {name}")
}

pub(crate) fn apply(
    project: &mut Project,
    op: &Op,
    bindings: &mut Bindings,
    _ids: &mut dyn IdAlloc,
    diff: &mut OpDiff<'_>,
) -> Result<Vec<Op>, CoreError> {
    let r = payload(op)?;
    let id = bindings.resolve(&r.item)?;
    let to = bindings.resolve(&r.asset)?;
    validate(project, &id, &to, bindings)?;
    let (ti, ci) = item_index(project, &id)?;
    let track = ti.get_mut(project);
    let track_id = track.id.clone();
    let old = match &mut track.items[ci].body {
        ItemBody::Clip { asset, .. } | ItemBody::Image { asset } => std::mem::replace(asset, to),
        _ => return Err(wrong_op(op)),
    };
    diff.record_path(&track_id, &id, ASSET);
    Ok(vec![
        ItemRelink {
            item: id,
            asset: old,
        }
        .into(),
    ])
}

/// Sets the item's `asset` parameter and uses the new asset.
pub(crate) fn footprint(op: &Op, op_diff: &Diff) -> Footprint {
    let mut f = Footprint::on(None, op_diff);
    if let Op::ItemRelink(r) = op {
        f.touches
            .push((r.item.clone(), Touch::Param(ASSET.to_string())));
        f.uses.push(r.asset.clone());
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

/// The inverse is one `item.relink`.
pub(crate) fn inverse_len(_op: &Op, _own: &Diff) -> usize {
    1
}

/// The wire name.
pub(crate) const NAME: &str = "item.relink";
/// Whether the op is produced only as an inverse and never accepted from clients.
pub(crate) const INTERNAL: bool = false;

/// Every id reference the op carries, mutably.
pub(crate) fn refs_mut(op: &mut Op) -> Vec<&mut String> {
    match op {
        Op::ItemRelink(r) => vec![&mut r.item, &mut r.asset],
        _ => Vec::new(),
    }
}

/// Every id the op names (the fields [`refs_mut`] lists).
pub(crate) fn ids(op: &Op) -> Vec<&str> {
    match op {
        Op::ItemRelink(r) => vec![&r.item, &r.asset],
        _ => Vec::new(),
    }
}

/// The placeholder the op binds to a newly allocated id, if any.
pub(crate) fn allocates(_: &Op) -> Option<&str> {
    None
}
