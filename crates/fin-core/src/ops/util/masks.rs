//! What the mask list ops (`mask.add|update|move|drop`, arch D47, #314) share: finding an
//! entry, checking a source and an entry's numbers, the keyframes an entry owns, what a change
//! records, and the track-matte graph.
//!
//! **The track-matte graph** (structural, plan arch-vocabularies Task 6 points 5 and 10): for
//! every item with a `track` source (enabled or not), the source names a video track of the
//! item's timeline that is not the item's own (`INVALID_OP`), and the edges "the item's track
//! → the source's track" make no cycle (`MASK_CYCLE {tracks}`). It is checked on the state
//! after the op by every op that can change it: `mask.add`, `mask.update`, `item.move`,
//! `item.restore`, `track.restore` and `timeline.restore` (`track.move` cannot: order does not
//! matter). A matte track in use is not removed (`MASK_SOURCE_IN_USE`).

use std::collections::{BTreeMap, BTreeSet};

use serde_json::json;

use crate::error::CoreError;
use crate::model::{
    AssetKind, Item, Keyframe, MaskEntry, MaskSource, ParamValue, Project, Timeline, Track,
    TrackKind, mask_prefix,
};
use crate::ops::Bindings;
use crate::ops::util::keys::{check_key_lists, key_param};
use crate::ops::util::{OpDiff, asset, normalize_interp, normalize_value, not_found};
use crate::params;

/// The item path an item's mask order is recorded and judged under.
pub(crate) const MASKS: &str = "masks";

/// The item path of entry `mk` as a whole (`masks.<mk>`).
pub(crate) fn entry_path(mk: &str) -> String {
    format!("{MASKS}.{mk}")
}

/// The index of entry `mk` on `item` (`NOT_FOUND` "mask" `<item>/<mk>`).
pub(crate) fn entry_index(item: &Item, mk: &str) -> Result<usize, CoreError> {
    item.common
        .masks
        .iter()
        .position(|m| m.id == mk)
        .ok_or_else(|| not_found("mask", &format!("{}/{mk}", item.id)))
}

/// Policy (point 8): an item on an audio track takes no mask list entry (`INVALID_OP`).
pub(crate) fn check_domain(
    track: &Track,
    item: &str,
    bindings: &Bindings,
) -> Result<(), CoreError> {
    if !bindings.policy() || track.kind != TrackKind::Audio {
        return Ok(());
    }
    Err(CoreError::new(
        "INVALID_OP",
        format!(
            "a mask applies to pictures; item {item} is on audio track {}",
            track.id
        ),
    )
    .with_details(json!({ "item": item, "track": track.id, "trackKind": "audio" }))
    .with_fix("mask the item on the video track (its linked video item)"))
}

/// `source` with its reference resolved and checked: a matte names an existing asset (in every
/// mode), of kind `matte` (from a client); a shape's numbers are finite (structural) and in
/// their ranges (policy); a kind this build does not know is refused from a client only. A
/// track's rules are the graph's ([`check_graph`]).
pub(crate) fn check_source(
    project: &Project,
    item: &str,
    source: &MaskSource,
    bindings: &Bindings,
) -> Result<MaskSource, CoreError> {
    let mut source = source.clone();
    if let Some(r) = source.refs_mut() {
        *r = bindings.resolve(r)?;
    }
    match &mut source {
        MaskSource::Matte { matte } => {
            let a = asset(project, matte)?;
            if a.kind != AssetKind::Matte && !bindings.internal() {
                return Err(CoreError::new(
                    "INVALID_OP",
                    format!("asset {matte} is not a matte"),
                )
                .with_details(json!({ "item": item, "asset": matte }))
                .with_fix("add the matte video with `fin asset add --matte <file>` and name that asset"));
            }
        }
        MaskSource::Shape(s) => {
            let [cx, cy] = &mut s.center;
            let [w, h] = &mut s.size;
            for (param, v) in [("center", cx), ("center", cy), ("size", w), ("size", h)] {
                let mut x = ParamValue::Number(*v);
                normalize_value(&format!("masks.<id>.{param}"), &mut x)?;
                if let ParamValue::Number(n) = x {
                    *v = n;
                }
            }
            check_number(&mut s.rotation, "rotation", bindings)?;
            check_number(&mut s.radius, "radius", bindings)?;
            for (param, v) in [("center", s.center), ("size", s.size)] {
                check_range(param, ParamValue::Vec2(v), bindings)?;
            }
        }
        MaskSource::Track { .. } => {}
        MaskSource::Other(_) => {
            if !bindings.internal() {
                let kind = source.kind().to_string();
                return Err(CoreError::new(
                    "INVALID_OP",
                    format!("mask source kind {kind} is not one this release knows"),
                )
                .with_details(json!({ "item": item, "kind": kind,
                                      "kinds": crate::model::MASK_SOURCE_KINDS }))
                .with_fix("use a matte, shape or track source"));
            }
        }
    }
    Ok(source)
}

/// The registry range of `param` of an entry (policy).
fn check_range(param: &str, v: ParamValue, bindings: &Bindings) -> Result<(), CoreError> {
    match params::mask_spec(param) {
        Some(spec) if bindings.policy() => {
            params::check_range(spec, &format!("masks.<id>.{param}"), &v)
        }
        _ => Ok(()),
    }
}

/// `v` canonical and finite (structural), in `param`'s range (policy).
fn check_number(v: &mut f64, param: &str, bindings: &Bindings) -> Result<(), CoreError> {
    let mut x = ParamValue::Number(*v);
    normalize_value(&format!("masks.<id>.{param}"), &mut x)?;
    if let ParamValue::Number(n) = x {
        *v = n;
    }
    check_range(param, ParamValue::Number(*v), bindings)
}

/// An entry's own numbers canonical and in range (`feather`, `choke`).
pub(crate) fn check_numbers(entry: &mut MaskEntry, bindings: &Bindings) -> Result<(), CoreError> {
    check_number(&mut entry.feather, "feather", bindings)?;
    check_number(&mut entry.choke, "choke", bindings)
}

/// The keyframes entry `mk` of `keyframes` owns whose param `keep` refuses, taken out.
pub(crate) fn take_keys(
    keyframes: &mut BTreeMap<String, Vec<Keyframe>>,
    mk: &str,
    keep: impl Fn(&str) -> bool,
) -> BTreeMap<String, Vec<Keyframe>> {
    let own = mask_prefix(mk);
    let paths: Vec<String> = keyframes
        .keys()
        .filter(|p| p.strip_prefix(&own).is_some_and(|param| !keep(param)))
        .cloned()
        .collect();
    paths
        .into_iter()
        .filter_map(|p| keyframes.remove(&p).map(|k| (p, k)))
        .collect()
}

/// Keyframes an undo puts back on entry `entry` of `item` (internal only), checked: each path
/// an animatable param of the entry, not already animated, lists in time order, canonical.
pub(crate) fn check_restored_keys(
    restored: &BTreeMap<String, Vec<Keyframe>>,
    item: &Item,
    entry: &MaskEntry,
    bindings: &Bindings,
) -> Result<BTreeMap<String, Vec<Keyframe>>, CoreError> {
    if restored.is_empty() {
        return Ok(BTreeMap::new());
    }
    let refuse = |message: String| {
        CoreError::new("INVALID_OP", message).with_details(json!({ "item": item.id }))
    };
    if !bindings.internal() {
        return Err(
            refuse("a mask op carries keyframes only as an undo's".into())
                .with_fix("animate the mask with keyframe.set"),
        );
    }
    let own = mask_prefix(&entry.id);
    let mut keyframes = restored.clone();
    for (path, keys) in &mut keyframes {
        let param = path.strip_prefix(&own).unwrap_or("");
        let animatable = params::mask_spec(param).is_some_and(|s| s.animatable);
        if !animatable || !entry.has_param(param) || item.common.keyframes.contains_key(path) {
            return Err(refuse(format!(
                "keyframes at {path} are not mask {}'s to restore",
                entry.id
            )));
        }
        for k in keys {
            normalize_value(path, &mut k.value)?;
            normalize_interp(path, &mut k.interp)?;
        }
    }
    let held = item
        .common
        .keyframes
        .values()
        .flatten()
        .map(|k| k.id.as_str());
    check_key_lists(&keyframes, held, !bindings.policy())?;
    Ok(keyframes)
}

/// Records entry `mk` of `item` changed (`masks.<mk>`), with the item's mask order when
/// `order`, and one path per key of `keyframes` (`<path>#<key>`).
pub(crate) fn record(
    diff: &mut OpDiff<'_>,
    track: &str,
    item: &str,
    mk: Option<&str>,
    keyframes: &BTreeMap<String, Vec<Keyframe>>,
) {
    if let Some(mk) = mk {
        diff.record_path(track, item, &entry_path(mk));
    }
    diff.record_path(track, item, MASKS);
    for (path, keys) in keyframes {
        for k in keys {
            diff.record_path(track, item, &key_param(path, &k.id));
        }
    }
}

/// The track a track matte of `item` on `track` reads, checked against `tl`: one of its video
/// tracks other than `track` (`INVALID_OP`).
fn matte_track<'a>(
    tl: &'a Timeline,
    track: &Track,
    item: &Item,
    entry: &MaskEntry,
    target: &str,
) -> Result<&'a Track, CoreError> {
    let refuse = |why: &str| {
        CoreError::new(
            "INVALID_OP",
            format!("mask {} of item {}: {why}", entry.id, item.id),
        )
        .with_details(json!({ "item": item.id, "mask": entry.id, "track": target }))
        .with_fix("use another video track of the item's timeline as the matte")
    };
    if target == track.id {
        return Err(refuse("a track matte cannot read the item's own track"));
    }
    let Some(t) = tl.tracks.iter().find(|t| t.id == target) else {
        return Err(refuse(&format!(
            "track {target} is not on timeline {}",
            tl.id
        )));
    };
    if t.kind != TrackKind::Video {
        return Err(refuse(&format!("track {target} is not a video track")));
    }
    Ok(t)
}

/// The track-matte graph of every timeline in `timelines` (module docs).
pub(crate) fn check_graph<'a>(
    project: &Project,
    timelines: impl IntoIterator<Item = &'a str>,
) -> Result<(), CoreError> {
    for id in timelines {
        if let Some(tl) = project.timelines.iter().find(|t| t.id == id) {
            check_timeline(tl)?;
        }
    }
    Ok(())
}

fn check_timeline(tl: &Timeline) -> Result<(), CoreError> {
    let mut edges: BTreeMap<&str, BTreeSet<&str>> = BTreeMap::new();
    for track in &tl.tracks {
        for item in &track.items {
            for entry in &item.common.masks {
                if let Some(target) = entry.source.track() {
                    let t = matte_track(tl, track, item, entry, target)?;
                    edges.entry(&track.id).or_default().insert(&t.id);
                }
            }
        }
    }
    if edges.is_empty() {
        return Ok(());
    }
    // Depth first, from each track in timeline order: a track met again on the path is a cycle.
    let mut done: BTreeSet<&str> = BTreeSet::new();
    for t in &tl.tracks {
        let mut path = Vec::new();
        if let Some(cycle) = visit(&t.id, &edges, &mut done, &mut path) {
            return Err(CoreError::new(
                "MASK_CYCLE",
                format!("track mattes read each other ({})", cycle.join(" → ")),
            )
            .with_details(json!({ "tracks": cycle, "timeline": tl.id }))
            .with_fix("drop one of the track masks that close the loop"));
        }
    }
    Ok(())
}

fn visit<'a>(
    t: &'a str,
    edges: &BTreeMap<&'a str, BTreeSet<&'a str>>,
    done: &mut BTreeSet<&'a str>,
    path: &mut Vec<&'a str>,
) -> Option<Vec<String>> {
    if let Some(i) = path.iter().position(|p| *p == t) {
        let mut cycle: Vec<String> = path[i..].iter().map(|s| s.to_string()).collect();
        cycle.push(t.to_string());
        return Some(cycle);
    }
    if done.contains(t) {
        return None;
    }
    path.push(t);
    for next in edges.get(t).into_iter().flatten() {
        if let Some(c) = visit(next, edges, done, path) {
            return Some(c);
        }
    }
    path.pop();
    done.insert(t);
    None
}

/// `MASK_SOURCE_IN_USE` when an item of another track reads `track` as a matte (structural,
/// as `ASSET_IN_USE`): the first such entry.
pub(crate) fn check_track_unused(project: &Project, track: &str) -> Result<(), CoreError> {
    for tl in &project.timelines {
        for t in tl.tracks.iter().filter(|t| t.id != track) {
            for item in &t.items {
                if let Some(m) = item
                    .common
                    .masks
                    .iter()
                    .find(|m| m.source.track() == Some(track))
                {
                    return Err(CoreError::new(
                        "MASK_SOURCE_IN_USE",
                        format!(
                            "track {track} is the matte of mask {} of item {}",
                            m.id, item.id
                        ),
                    )
                    .with_details(json!({ "item": item.id, "mask": m.id, "track": track }))
                    .with_fix("drop that mask (fin mask drop) first"));
                }
            }
        }
    }
    Ok(())
}

/// Structural, for an item a restore brings back: each mask list entry's matte asset exists
/// (its track is the graph's, [`check_graph`]).
pub(crate) fn check_item_sources(project: &Project, item: &Item) -> Result<(), CoreError> {
    for m in &item.common.masks {
        if let MaskSource::Matte { matte } = &m.source {
            asset(project, matte)?;
        }
    }
    Ok(())
}

/// The timeline the track at `ti` is on.
pub(crate) fn timeline_id(project: &Project, ti: crate::ops::util::TrackAt) -> String {
    project.timelines[ti.timeline].id.clone()
}

/// Whether `item` has a track matte (so moving it can change the graph).
pub(crate) fn has_track_mask(item: &Item) -> bool {
    item.common.masks.iter().any(|m| m.source.track().is_some())
}
