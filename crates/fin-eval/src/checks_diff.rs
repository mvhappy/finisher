//! `unchangedExcept {kinds}`: the final snapshot differs from the setup snapshot only in changes
//! of the listed kinds. The kinds of change:
//!
//! - an item kind (`clip`, `caption`, `graphic`, `image`, `adjustment`, `nested`): items of
//!   that kind added, removed, moved, trimmed or otherwise edited (the item ids do not matter);
//! - `gain`: an item's audio parameters (gain, pan, fades) or `audio.*` keyframes, or a track's
//!   gain;
//! - `effect`: an item's effects or `effects.*` keyframes;
//! - `transition`: a transition added, removed or changed (matched by where its cut is);
//! - `track`: a track added, removed, reordered, renamed, muted, soloed or locked;
//! - `timelineAdded`: a timeline added (its contents are part of it);
//! - `timeline`: a timeline of the setup removed, or its name, rate or resolution changed;
//! - `marker`, `asset`, `style`, `font`, `bin`, and `project` (its name or rate).
//!
//! **A split that changes nothing is no change:** before comparing, touching items of a track
//! that continue each other (same kind and body, the second's source picking up where the
//! first's ends, equal common fields, no keyframes, no transition at the cut) are merged. So a
//! clip cut in three with gain set on the middle piece differs from the original only in
//! `gain`. Item, gain and effect changes are found in that order per track: when a track's
//! items differ in structure, their gain and effects are not compared separately (allowing the
//! item kind allows any change to those items).
//!
//! **`range`** confines `gain` to where it is heard: a `gain` change of the main timeline's
//! items is allowed only when the main timeline's audio outside the range is as after setup
//! (`checks_audio.rs`, whatever else the kinds allow). A track's own gain and a gain change on
//! another timeline count as outside any range.
//!
//! **`matchesReplay {without}`** compares the other way round: no change of any kind from the
//! setup replayed without the line labelled `without` (`replays.json`) to the final snapshot.
//! The replay runs on a scratch project from the same lines, so the ids it allocates agree
//! with the eval project's as long as the left-out line allocates none (the runner checks
//! that). Item and link ids are not compared, so an item the session deleted and inserted
//! again matches; link groups are compared by membership instead (`link`): each group as the
//! places (timeline, track, start and end) of its members, so a shot left unlinked from its
//! audio, or linked to another shot's, is a change. `unchangedExcept` does not compare links.

use std::collections::{BTreeMap, BTreeSet};

use fin_core::{Item, ItemBody, Project, Rational, Timeline, Track};

use super::{Cx, ITEM_KINDS, Outcome, audio, core, fail, fmt_range, pass, range_s};
use crate::task::TimeRange;

/// The non-item kinds of change.
const OTHER_KINDS: [&str; 12] = [
    "gain",
    "effect",
    "transition",
    "track",
    "timelineAdded",
    "timeline",
    "marker",
    "asset",
    "style",
    "font",
    "bin",
    "project",
];

/// What to leave out of an item before comparing.
#[derive(Clone, Copy)]
struct Strip {
    gain: bool,
    effect: bool,
}

/// One change: its kind and where it is.
struct Change {
    kind: &'static str,
    at: String,
    /// For a `gain` change of items, their timeline; `None` for a track's own gain.
    gain_on: Option<String>,
}

fn ch(kind: &'static str, at: impl Into<String>) -> Change {
    Change {
        kind,
        at: at.into(),
        gain_on: None,
    }
}

fn strip(item: &Item, s: Strip) -> Item {
    let mut it = item.clone();
    it.id.clear();
    it.common.link = None;
    if s.gain {
        it.common.audio = None;
        it.common.keyframes.retain(|k, _| !k.starts_with("audio."));
    }
    if s.effect {
        it.common.effects.clear();
        it.common
            .keyframes
            .retain(|k, _| !k.starts_with("effects."));
    }
    it
}

/// Whether `b` continues `a` (both stripped, `b` starting where `a` ends).
fn continues(a: &Item, b: &Item) -> Result<bool, String> {
    if a.common != b.common || !a.common.keyframes.is_empty() {
        return Ok(false);
    }
    let after = |src: Rational, speed: Rational| -> Result<Rational, String> {
        src.checked_add(a.duration.checked_mul(speed).map_err(core)?)
            .map_err(core)
    };
    let one = Rational::from_int(1);
    Ok(match (&a.body, &b.body) {
        (
            ItemBody::Clip {
                asset: x,
                source_in: sx,
                speed: vx,
            },
            ItemBody::Clip {
                asset: y,
                source_in: sy,
                speed: vy,
            },
        ) => x == y && vx == vy && after(*sx, *vx)? == *sy,
        (
            ItemBody::Graphic {
                asset: x,
                slots: lx,
                source_in: sx,
            },
            ItemBody::Graphic {
                asset: y,
                slots: ly,
                source_in: sy,
            },
        ) => x == y && lx == ly && after(*sx, one)? == *sy,
        (
            ItemBody::Nested {
                timeline: x,
                source_in: sx,
            },
            ItemBody::Nested {
                timeline: y,
                source_in: sy,
            },
        ) => x == y && after(*sx, one)? == *sy,
        // A split generator: same kind, params and seed, generator time continuing.
        (
            ItemBody::Generator {
                generator: x,
                params: px,
                source_in: sx,
                seed: dx,
            },
            ItemBody::Generator {
                generator: y,
                params: py,
                source_in: sy,
                seed: dy,
            },
        ) => x == y && px == py && dx == dy && after(*sx, one)? == *sy,
        (ItemBody::Image { asset: x }, ItemBody::Image { asset: y }) => x == y,
        (ItemBody::Adjustment {}, ItemBody::Adjustment {}) => true,
        _ => false,
    })
}

/// The track's items stripped and with continuing pieces merged, each as (comparison key, kind).
fn runs(track: &Track, s: Strip) -> Result<Vec<(String, &'static str)>, String> {
    let cut_has_transition = |x: &Item, y: &Item| {
        track
            .transitions
            .iter()
            .any(|t| t.between[0] == x.id && t.between[1] == y.id)
    };
    let mut merged: Vec<Item> = Vec::new();
    let mut prev: Option<&Item> = None;
    for item in &track.items {
        let stripped = strip(item, s);
        if let (Some(p), Some(last)) = (prev, merged.last_mut())
            && p.end().map_err(core)? == item.start
            && !cut_has_transition(p, item)
            && continues(last, &stripped)?
        {
            last.duration = last.duration.checked_add(item.duration).map_err(core)?;
        } else {
            merged.push(stripped);
        }
        prev = Some(item);
    }
    merged
        .iter()
        .map(|i| {
            let key = serde_json::to_string(i).map_err(|e| e.to_string())?;
            Ok((key, i.kind_name()))
        })
        .collect()
}

/// The keys of `a` and `b` that the other lacks (as multisets), with their kinds.
fn unmatched(
    a: Vec<(String, &'static str)>,
    b: Vec<(String, &'static str)>,
) -> BTreeSet<&'static str> {
    let mut count: BTreeMap<String, (i64, &'static str)> = BTreeMap::new();
    for (k, kind) in a {
        count.entry(k).or_insert((0, kind)).0 += 1;
    }
    for (k, kind) in b {
        count.entry(k).or_insert((0, kind)).0 -= 1;
    }
    count
        .into_values()
        .filter(|(n, _)| *n != 0)
        .map(|(_, kind)| kind)
        .collect()
}

/// A track's transitions as (cut, kind, duration, curve, params) keys, sorted.
fn transitions(track: &Track) -> Vec<String> {
    let mut out: Vec<String> = track
        .transitions
        .iter()
        .map(|t| {
            let cut = track
                .items
                .iter()
                .find(|i| i.id == t.between[0])
                .and_then(|i| i.end().ok())
                .map_or_else(|| "?".to_string(), |e| e.to_string());
            let params = serde_json::to_string(&t.params).unwrap_or_default();
            format!(
                "{cut} {} {} {:?} {params}",
                t.kind.as_str(),
                t.duration,
                t.curve
            )
        })
        .collect();
    out.sort();
    out
}

fn item_kind(kind: &str) -> &'static str {
    ITEM_KINDS
        .iter()
        .copied()
        .find(|k| *k == kind)
        .unwrap_or("clip")
}

fn diff_track(tl: &str, a: &Track, b: &Track, out: &mut Vec<Change>) -> Result<(), String> {
    let at = format!("{tl}/{}", a.id);
    if a.name != b.name
        || a.kind != b.kind
        || a.mute != b.mute
        || a.solo != b.solo
        || a.lock != b.lock
    {
        out.push(ch("track", at.clone()));
    }
    if a.gain.to_bits() != b.gain.to_bits() {
        out.push(ch("gain", format!("{at} (track gain)")));
    }
    if transitions(a) != transitions(b) {
        out.push(ch("transition", at.clone()));
    }
    let all = Strip {
        gain: true,
        effect: true,
    };
    let structural = unmatched(runs(a, all)?, runs(b, all)?);
    if !structural.is_empty() {
        for kind in structural {
            out.push(ch(item_kind(kind), at.clone()));
        }
        return Ok(());
    }
    for (kind, s) in [
        (
            "gain",
            Strip {
                gain: false,
                effect: true,
            },
        ),
        (
            "effect",
            Strip {
                gain: true,
                effect: false,
            },
        ),
    ] {
        if !unmatched(runs(a, s)?, runs(b, s)?).is_empty() {
            out.push(Change {
                kind,
                at: at.clone(),
                gain_on: Some(tl.to_string()),
            });
        }
    }
    Ok(())
}

fn diff_timeline(a: &Timeline, b: &Timeline, out: &mut Vec<Change>) -> Result<(), String> {
    if a.name != b.name || a.rate != b.rate || a.resolution != b.resolution {
        out.push(ch("timeline", a.id.clone()));
    }
    if a.markers != b.markers {
        out.push(ch("marker", a.id.clone()));
    }
    let ids = |t: &Timeline| t.tracks.iter().map(|x| x.id.clone()).collect::<Vec<_>>();
    if ids(a) != ids(b) {
        out.push(ch(
            "track",
            format!("{} (tracks added, removed or reordered)", a.id),
        ));
    }
    for ta in &a.tracks {
        if let Some(tb) = b.tracks.iter().find(|t| t.id == ta.id) {
            diff_track(&a.id, ta, tb, out)?;
        }
    }
    Ok(())
}

/// Every change from `a` to `b`.
fn changes(a: &Project, b: &Project) -> Result<Vec<Change>, String> {
    let mut out = Vec::new();
    if a.name != b.name || a.rate != b.rate {
        out.push(ch("project", a.id.clone()));
    }
    let keys = |x: &BTreeSet<&String>, y: &BTreeSet<&String>| -> Vec<String> {
        x.symmetric_difference(y).map(|s| s.to_string()).collect()
    };
    macro_rules! map_diff {
        ($field:ident, $kind:literal) => {
            let (x, y): (BTreeSet<&String>, BTreeSet<&String>) =
                (a.$field.keys().collect(), b.$field.keys().collect());
            for id in keys(&x, &y) {
                out.push(ch($kind, id));
            }
            for id in x.intersection(&y) {
                if a.$field.get(*id) != b.$field.get(*id) {
                    out.push(ch($kind, id.to_string()));
                }
            }
        };
    }
    map_diff!(assets, "asset");
    map_diff!(styles, "style");
    map_diff!(bins, "bin");
    if a.fonts != b.fonts {
        out.push(ch("font", "font pins"));
    }
    for ta in &a.timelines {
        match b.timelines.iter().find(|t| t.id == ta.id) {
            Some(tb) => diff_timeline(ta, tb, &mut out)?,
            None => out.push(ch("timeline", format!("{} (removed)", ta.id))),
        }
    }
    for tb in &b.timelines {
        if !a.timelines.iter().any(|t| t.id == tb.id) {
            out.push(ch("timelineAdded", format!("{} (added)", tb.id)));
        }
    }
    Ok(out)
}

impl Cx<'_> {
    pub(super) fn unchanged_except(&self, kinds: &[String], range: Option<&TimeRange>) -> Outcome {
        for k in kinds {
            if !ITEM_KINDS.contains(&k.as_str()) && !OTHER_KINDS.contains(&k.as_str()) {
                return Err(format!(
                    "unknown change kind {k:?} (one of {}, {})",
                    ITEM_KINDS.join(", "),
                    OTHER_KINDS.join(", ")
                ));
            }
        }
        let window = match range {
            None => None,
            Some(r) => {
                if !kinds.iter().any(|k| k == "gain") {
                    return Err(
                        "`range` confines `gain` changes; list `gain` in `kinds` to use it".into(),
                    );
                }
                Some(range_s(*r)?)
            }
        };
        let Some(setup) = self.inputs.setup else {
            return fail("no setup snapshot (setup.json) was given");
        };
        let all = changes(&setup.snapshot, self.project())?;
        let allowed: BTreeSet<&str> = kinds.iter().map(String::as_str).collect();
        let main = self.project().timelines.first().map(|t| t.id.as_str());
        let mut bad = Vec::new();
        for c in &all {
            if !allowed.contains(c.kind) {
                bad.push(format!("{} changed at {}", c.kind, c.at));
            } else if c.kind == "gain"
                && let Some((a, b)) = window
            {
                match c.gain_on.as_deref() {
                    None => bad.push(format!("gain changed at {}, outside any range", c.at)),
                    Some(tl) if Some(tl) != main => bad.push(format!(
                        "gain changed at {}, not on the main timeline (outside {})",
                        c.at,
                        fmt_range(a, b)
                    )),
                    Some(_) => {}
                }
            }
        }
        if let Some((a, b)) = window
            && let Some(diff) = audio::outside(&setup.snapshot, self.project(), a, b)?
        {
            bad.push(format!(
                "audio outside {} differs from setup: {diff}",
                fmt_range(a, b)
            ));
        }
        let mut list = if kinds.is_empty() {
            "nothing".to_string()
        } else {
            kinds.join(", ")
        };
        if let Some((a, b)) = window {
            list.push_str(&format!(" (gain heard only in {})", fmt_range(a, b)));
        }
        if bad.is_empty() {
            return pass(format!(
                "{} change(s) since setup, all of {list}",
                all.len()
            ));
        }
        fail(format!(
            "changes outside {list} since setup: {}",
            bad.join("; ")
        ))
    }
}

/// Every link group of `p` as its members' places, each `timeline/track start..end`, sorted.
fn link_groups(p: &Project) -> Result<BTreeMap<Vec<String>, usize>, String> {
    let mut groups: BTreeMap<&str, Vec<String>> = BTreeMap::new();
    for tl in &p.timelines {
        for track in &tl.tracks {
            for item in &track.items {
                if let Some(link) = &item.common.link {
                    let end = item.end().map_err(core)?;
                    groups
                        .entry(link.as_str())
                        .or_default()
                        .push(format!("{}/{} {}..{end}", tl.id, track.id, item.start));
                }
            }
        }
    }
    let mut out: BTreeMap<Vec<String>, usize> = BTreeMap::new();
    for mut members in groups.into_values() {
        members.sort();
        *out.entry(members).or_default() += 1;
    }
    Ok(out)
}

/// The link groups of `a` and `b` that the other lacks, by membership (link ids aside).
fn link_changes(a: &Project, b: &Project) -> Result<Vec<Change>, String> {
    let (x, y) = (link_groups(a)?, link_groups(b)?);
    let mut out = Vec::new();
    for (from, to) in [(&x, &y), (&y, &x)] {
        for (members, n) in from {
            if to.get(members).copied().unwrap_or(0) < *n {
                out.push(ch("link", members.join(" + ")));
            }
        }
    }
    Ok(out)
}

impl Cx<'_> {
    pub(super) fn matches_replay(&self, label: &str) -> Outcome {
        let Some(replays) = self.inputs.replays else {
            return fail("no replay (replays.json) was given, so the expected state is unknown");
        };
        let Some(expected) = replays.without.get(label) else {
            return fail(format!(
                "replays.json holds no replay without {label:?}, so the expected state is unknown"
            ));
        };
        let mut all = changes(expected, self.project())?;
        all.extend(link_changes(expected, self.project())?);
        if all.is_empty() {
            return pass(format!(
                "no change from the setup replayed without {label:?}"
            ));
        }
        let total = all.len();
        let shown: Vec<String> = all
            .iter()
            .take(8)
            .map(|c| format!("{} changed at {}", c.kind, c.at))
            .collect();
        fail(format!(
            "{total} change(s) from the setup replayed without {label:?}: {}",
            shown.join("; ")
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn generator(id: &str, start: &str, source_in: &str, seed: u32, scale: f64) -> Item {
        serde_json::from_value(serde_json::json!({
            "id": id, "start": start, "duration": "2", "kind": "generator",
            "generator": "@acme/fx:noise", "params": { "scale": scale },
            "sourceIn": source_in, "seed": seed
        }))
        .unwrap()
    }

    #[test]
    fn a_split_generator_continues_and_a_changed_one_does_not() {
        let a = generator("gen1", "0", "1", 7, 2.5);
        assert_eq!(
            continues(&a, &generator("gen2", "2", "3", 7, 2.5)),
            Ok(true)
        );
        for (b, why) in [
            (generator("gen2", "2", "4", 7, 2.5), "generator time jumps"),
            (generator("gen2", "2", "3", 8, 2.5), "another seed"),
            (generator("gen2", "2", "3", 7, 3.0), "other params"),
        ] {
            assert_eq!(continues(&a, &b), Ok(false), "{why}");
        }
        let mut other: Item = generator("gen2", "2", "3", 7, 2.5);
        if let ItemBody::Generator { generator, .. } = &mut other.body {
            *generator = fin_core::KindName::parse("@acme/fx:glow").unwrap();
        }
        assert_eq!(continues(&a, &other), Ok(false), "another generator");
    }
}
