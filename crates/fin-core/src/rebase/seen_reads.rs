//! What one op of a write reads in a state of the branch (`rebase::seen`, D41). The seen-rev
//! judgment compares an op's [`Reads`] in the states before and after another author's record:
//! the op is hit by that record when they differ.
//!
//! - **Entities it writes** (changes, removes, puts back): existence, the container chain, the
//!   entity's value and each ancestor's own fields ([`entity`]). An item's value holds its
//!   absolute `start`, so a ripple that moved it shows; it holds its effects, keys and the
//!   transitions at its cuts, as an effect's holds its own keys and its place, a transition's
//!   its cut and a font pin's its fallback place. A track or timeline it changes or removes is
//!   read by its own fields; one it puts back whole, with everything on it. One it creates
//!   under a literal id (a pin's key, a restore) is read as one it writes.
//! - **Entities it uses**: existence only. One it follows (changes only while it exists): its
//!   value while it exists, never its removal.
//! - **Addresses**: a position `(track, p)` reads the item covering `p` (and where in it), the
//!   items starting and ending at `p`, the transition at a cut there, the track's end when `p`
//!   is at or past it, and the items an overwrite from it covers ([`at`], `seen_legs`); an op
//!   that places reads where its own shifts start too (a linked move's other members). A list
//!   slot reads the list's members ([`list`]). A trim, slide or caption merge reads the
//!   neighbours of the items it writes ([`around`]), which its edit meets, in every state, and,
//!   before the base, the lengths of their neighbours in its author's frame where that read
//!   does not meet them (`seen_frame::lengths`, `neighbours_differ`), and, where the item
//!   does not lie, the range its edit sweeps, by position (`seen_sweep`, #789); a style made
//!   from another reads that one's value.
//! - **Item-relative values** (a time-form key's time, a split's offset, a caption's words, a
//!   mask's keys) count from an item the op writes, so no address of their own is read: the
//!   written entity's value holds what moves or re-resolves them (the item's content offset,
//!   start and keys; for an effect's key, the effect's keys and its item's own fields), in
//!   every frame.
//!
//! Which addresses an op names is [`kinds`], an exhaustive `match` on [`Op`]: a new op says
//! what it reads before it compiles. The readers are the ops' own (`Op::positions_mut`,
//! `places`, the footprint).

use serde::Serialize;
use serde_json::{Value, json};

use crate::model::{Item, Project, Timeline, Track};
use crate::ops::Op;
use crate::ops::util::{find_item, tracks};
use crate::time::Rational;

use super::seen_frame::{Lengths, lengths};

/// How an op reads an entity it names.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum Role {
    /// Puts it back whole: its value with everything on it.
    Whole,
    /// Changes or removes it: its value (a container's own fields).
    Writes,
    /// Changes it only while it exists: its value then, never its removal.
    Follows,
    /// Needs it to exist.
    Uses,
}

/// The address kinds an op names.
#[derive(Debug, Clone, Copy, Default)]
pub(super) struct Kinds {
    /// Timeline positions (`Op::positions_mut`).
    pub positions: bool,
    /// A place in an ordered list (`rebase::places`).
    pub slot: bool,
    /// The neighbours of the items it writes (an edge it moves meets theirs).
    pub neighbours: bool,
    /// It copies what it uses (a style made from another): their values, not existence only.
    pub copies: bool,
}

const NONE: Kinds = Kinds {
    positions: false,
    slot: false,
    neighbours: false,
    copies: false,
};
const POSITIONS: Kinds = Kinds {
    positions: true,
    ..NONE
};
const SLOT: Kinds = Kinds { slot: true, ..NONE };
const COPIES: Kinds = Kinds {
    copies: true,
    ..NONE
};
const NEIGHBOURS: Kinds = Kinds {
    neighbours: true,
    ..NONE
};

/// The addresses `op` names, beside the entities its footprint lists. No `_` arm: every op
/// variant is listed.
pub(super) fn kinds(op: &Op) -> Kinds {
    match op {
        Op::ItemInsert { .. }
        | Op::ItemMove { .. }
        | Op::ItemRestore { .. }
        | Op::ClipInsert { .. }
        // `from` with the range's span (every item in it), `to` with none (`seen_legs`).
        | Op::TrackCloseRange { .. }
        | Op::TrackOpenRange { .. } => POSITIONS,
        Op::TrackAdd { .. }
        | Op::TrackMove { .. }
        | Op::TrackRestore { .. }
        | Op::TimelineRestore { .. }
        | Op::EffectAdd { .. }
        | Op::EffectMove { .. }
        | Op::EffectRestore { .. }
        | Op::FontPin { .. } => SLOT,
        // Item-relative values (a key's time, time-form or not, a split's offset, a caption's
        // words, a mask's keys) count from an item the op writes: its value holds what moves
        // or re-resolves them.
        Op::KeyframeSet { .. }
        | Op::KeyframeRemove { .. }
        | Op::ItemSplit { .. }
        | Op::KeyframeRestore { .. }
        | Op::CaptionSetWords { .. }
        | Op::MaskSet { .. }
        // The mask list is the item's value (its order too), and its keys count from it.
        | Op::MaskAdd { .. }
        | Op::MaskUpdate { .. }
        | Op::MaskMove { .. }
        | Op::MaskDrop { .. } => NONE,
        // A trim rolls, carves or stops at its neighbour; a slide moves its neighbours' edges;
        // a merge needs the two captions to be neighbours.
        Op::ItemTrim { .. }
        | Op::ClipTrim { .. }
        | Op::ItemSlide { .. }
        | Op::CaptionMerge { .. } => NEIGHBOURS,
        Op::StyleAdd { .. } => COPIES,
        Op::AssetAdd { .. }
        | Op::ItemDelete { .. }
        | Op::ItemSlip { .. }
        | Op::ItemRelink { .. }
        | Op::ItemLink { .. }
        | Op::ItemUnlink { .. }
        | Op::TransitionSet { .. }
        | Op::TransitionRemove { .. }
        | Op::TrackRemove { .. }
        | Op::TrackSet { .. }
        | Op::TimelineAdd { .. }
        | Op::TimelineSet { .. }
        | Op::TimelineRemove { .. }
        | Op::MarkerAdd { .. }
        | Op::MarkerSet { .. }
        | Op::MarkerRemove { .. }
        | Op::BinAdd { .. }
        | Op::BinMove { .. }
        | Op::BinRemove { .. }
        | Op::AssetMove { .. }
        | Op::AssetReprobe { .. }
        | Op::AssetUpdate { .. }
        | Op::AssetHash { .. }
        | Op::AssetRemove { .. }
        | Op::ItemRemove { .. }
        | Op::ParamSet { .. }
        | Op::EffectRemove { .. }
        | Op::StyleSet { .. }
        | Op::StyleSetSafeArea { .. }
        | Op::StyleRemove { .. }
        | Op::FontUnpin { .. }
        | Op::FontRepin { .. }
        | Op::CaptionSetText { .. }
        | Op::CaptionSplit { .. }
        | Op::CaptionSetStyle { .. }
        | Op::MaskRemove { .. }
        | Op::ProjectSetContentLanguage { .. }
        | Op::ClipDelete { .. } => NONE,
        // Reads no entity (test-only, #317).
        #[cfg(any(feature = "test-skew-additive", feature = "test-skew-breaking"))]
        Op::SkewProbe { .. } => NONE,
    }
}

/// What one op reads in a state ([`Reads::of`]); the judge plans what to read once.
#[derive(Debug, Clone, Default)]
pub(super) struct Plan {
    /// The entities, each with how it is read.
    pub entities: Vec<(String, Role)>,
    /// Positions `(track, p)`, `p` in the frame of the state read next.
    pub positions: Vec<(String, Rational)>,
    /// Per position, the end of the span it covers without moving what lies there
    /// (`seen_legs::spans`), in the same frame: read back on its own (`seen_frame`).
    pub spans: Vec<Option<Rational>>,
    /// A closed range's (#724): where another author only appended
    /// ([`super::seen_pos::Appends`]) all its positions are unhit, as any, but read back
    /// through the record's shifts, never followed to the old end, not only those with a span:
    /// its `to` and its own shift starts have none (close seeds 10, 52).
    pub range: bool,
    /// Per position, the item whose swept range it is (`seen_sweep`, #789): read only where
    /// that item does not lie there.
    pub sweep: Vec<Option<String>>,
    /// The list a slot is in.
    pub slot: Option<String>,
    /// Items whose neighbours it reads.
    pub neighbours: Vec<String>,
    /// Per item of `neighbours`, the items its neighbour read passes over before it and after
    /// it: off that side in ours' author's frame (`seen_frame`).
    pub skip: Vec<Sides>,
    /// Per item of `neighbours`, its neighbours' ids in ours' author's frame: never passed
    /// over on that side.
    pub beside: Vec<(Option<String>, Option<String>)>,
    /// Per item of `neighbours`, whether a record or earlier op of ours' author moved its
    /// her-frame neighbour on each side by name, `item.move`, or with its link group; on the
    /// next side, only off the item's own track (`seen_frame`).
    pub moved: Vec<(bool, bool)>,
    /// Per item of `neighbours`, its her-frame neighbours' lengths in the nearest state above
    /// where they were read (`seen_frame::follow`).
    pub above: Vec<Lengths>,
}

/// An entity as an op reads it ([`entity`]).
#[derive(Debug, Clone, PartialEq)]
pub(super) struct Entity {
    pub chain: Vec<String>,
    pub value: Value,
    pub ancestors: Vec<Value>,
    /// An item's: the ids of the transitions at its cuts, which its value holds.
    pub cuts: Vec<String>,
}

/// What a position reads ([`at`]).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(super) struct At {
    pub track: bool,
    /// The item covering it, and how far into it.
    pub inside: Option<(String, Rational)>,
    pub start: Option<String>,
    pub end: Option<String>,
    /// The transition at a cut there: the one whose first item ends at it. A write there
    /// separates the cut and prunes it (#723).
    pub cut: Option<String>,
    /// The track's end, when the position is at or past it.
    pub past_end: Option<Rational>,
    /// The items the span from it covers (an overwrite's, a closed range's), with their extents.
    pub covered: Vec<(String, Rational, Rational)>,
    /// A swept range's (`seen_sweep`): the item starting at its end.
    pub next: Option<String>,
    /// A swept range's item lies there: the neighbour read holds, nothing else is read.
    pub lies: bool,
}

/// One op's reads in one state, in [`Plan`] order.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct Reads {
    pub entities: Vec<Option<Entity>>,
    pub positions: Vec<At>,
    pub slot: Option<Option<Vec<String>>>,
    /// Per item whose neighbours it reads: its neighbours on its track, and, before the base,
    /// the lengths of its neighbours in ours' author's frame where that read does not meet
    /// them (`seen_frame::lengths`).
    pub neighbours: Vec<(Option<Around>, Lengths)>,
}

/// An item's neighbours on its track: the one before it with its end, the one after it with
/// its start.
pub(super) type Around = (Option<(String, Rational)>, Option<(String, Rational)>);

impl Reads {
    /// `plan` read in `project`; `addresses`: the positions and slot too (before the base).
    pub fn of(plan: &Plan, project: &Project, addresses: bool) -> Reads {
        Reads {
            entities: plan
                .entities
                .iter()
                .map(|(id, role)| entity(project, id, *role))
                .collect(),
            positions: if addresses {
                let sweep = |i: usize| plan.sweep.get(i).and_then(Option::as_deref);
                let ats = plan.positions.iter().zip(&plan.spans).enumerate();
                ats.map(|(i, ((t, p), end))| match (sweep(i), end) {
                    (Some(item), Some(e)) => super::seen_sweep::read(project, item, t, *p, *e),
                    _ => at(project, t, *p, *end),
                })
                .collect()
            } else {
                Vec::new()
            },
            slot: plan
                .slot
                .as_ref()
                .filter(|_| addresses)
                .map(|l| list(project, l)),
            neighbours: plan
                .neighbours
                .iter()
                .enumerate()
                .map(|(n, i)| {
                    let beside = plan.beside.get(n).cloned().unwrap_or_default();
                    let skip = plan.skip.get(n).cloned().unwrap_or_default();
                    let near = around(project, i, &skip, &beside);
                    let far = if addresses {
                        let moved = plan.moved.get(n).copied().unwrap_or_default();
                        lengths(project, &beside, near.as_ref(), moved)
                    } else {
                        Lengths::default()
                    };
                    (near, far)
                })
                .collect(),
        }
    }
}

fn to_value<T: Serialize>(x: &T) -> Value {
    serde_json::to_value(x).unwrap_or(Value::Null)
}

/// A track's own fields: all but what lies on it.
fn track_own(t: &Track) -> Value {
    let Track {
        id,
        kind,
        name,
        mute,
        solo,
        lock,
        gain,
        items: _,
        transitions: _,
    } = t;
    json!([id, kind, name, mute, solo, lock, gain])
}

/// A timeline's own fields: all but its tracks and markers.
fn timeline_own(tl: &Timeline) -> Value {
    let Timeline {
        id,
        name,
        rate,
        resolution,
        markers: _,
        tracks: _,
    } = tl;
    json!([id, name, rate, resolution])
}

/// An item's own fields, as its effects' ancestor: all but its effects and keys.
fn item_own(i: &Item) -> Value {
    let mut own = i.clone();
    own.common.effects.clear();
    own.common.keyframes.clear();
    to_value(&own)
}

/// Entity `id` in `project` as `role` reads it; `None` when it does not exist. Ids name an
/// item, track, timeline, transition, marker, bin, asset, style or link group; `<item>/<fx>`
/// an effect, `font/<key>` a font pin, `…#…` an ordered list (its members).
pub(super) fn entity(project: &Project, id: &str, role: Role) -> Option<Entity> {
    let value = role != Role::Uses;
    let leaf = |v: Value| Entity {
        chain: Vec::new(),
        value: if value { v } else { Value::Null },
        ancestors: Vec::new(),
        cuts: Vec::new(),
    };
    if id.contains('#') {
        return list(project, id).map(|m| leaf(json!(m)));
    }
    if let Some(key) = id.strip_prefix("font/") {
        // Its place in the fallback order is a parameter of it.
        let place = project.fonts.fallback.iter().position(|k| k == key);
        return project.fonts.pins.get(key).map(|p| leaf(json!([p, place])));
    }
    if let Some((item, fx)) = id.split_once('/') {
        let (at, i) = find_item(project, item)?;
        let tl = &project.timelines[at.timeline];
        let t = &tl.tracks[at.track];
        let it = &t.items[i];
        let index = it.common.effects.iter().position(|e| e.id == fx)?;
        let prefix = format!("effects.{fx}.");
        let keys: Vec<_> = it
            .common
            .keyframes
            .iter()
            .filter(|(p, _)| p.starts_with(&prefix))
            .collect();
        return Some(Entity {
            chain: vec![item.to_string(), t.id.clone(), tl.id.clone()],
            value: if value {
                json!([index, it.common.effects[index], keys])
            } else {
                Value::Null
            },
            ancestors: vec![item_own(it), track_own(t), timeline_own(tl)],
            cuts: Vec::new(),
        });
    }
    for (n, tl) in project.timelines.iter().enumerate() {
        if tl.id == id {
            let v = if role == Role::Whole {
                to_value(tl)
            } else {
                timeline_own(tl)
            };
            return Some(leaf(json!([n, v])));
        }
        let under = |chain: Vec<String>, v: Value, ancestors: Vec<Value>| Entity {
            chain,
            value: if value { v } else { Value::Null },
            ancestors,
            cuts: Vec::new(),
        };
        if let Some(m) = tl.markers.iter().find(|m| m.id == id) {
            return Some(under(
                vec![tl.id.clone()],
                to_value(m),
                vec![timeline_own(tl)],
            ));
        }
        for (k, t) in tl.tracks.iter().enumerate() {
            if t.id == id {
                let v = if role == Role::Whole {
                    to_value(t)
                } else {
                    track_own(t)
                };
                return Some(under(
                    vec![tl.id.clone()],
                    json!([k, v]),
                    vec![timeline_own(tl)],
                ));
            }
            let chain = || vec![t.id.clone(), tl.id.clone()];
            let ancestors = || vec![track_own(t), timeline_own(tl)];
            if let Some(i) = t.items.iter().find(|i| i.id == id) {
                // The transitions at its cuts go with it.
                let cuts: Vec<_> = t
                    .transitions
                    .iter()
                    .filter(|x| x.between.contains(&i.id))
                    .collect();
                // Only a read value holds them: a use reads existence alone.
                let ids = if value {
                    cuts.iter().map(|x| x.id.clone()).collect()
                } else {
                    Vec::new()
                };
                let e = under(chain(), json!([i, cuts]), ancestors());
                return Some(Entity { cuts: ids, ..e });
            }
            if let Some(x) = t.transitions.iter().find(|x| x.id == id) {
                // Centred on its cut, which is absolute as an item's start.
                let cut = t
                    .items
                    .iter()
                    .find(|i| i.id == x.between[0])
                    .and_then(|i| i.end().ok());
                return Some(under(chain(), json!([x, cut]), ancestors()));
            }
        }
    }
    if let Some(b) = project.bins.get(id) {
        return Some(leaf(to_value(b)));
    }
    if let Some(a) = project.assets.get(id) {
        return Some(leaf(to_value(a)));
    }
    if let Some(s) = project.styles.get(id) {
        return Some(leaf(to_value(s)));
    }
    let group: Vec<&str> = tracks(project)
        .flat_map(|t| &t.items)
        .filter(|i| i.common.link.as_deref() == Some(id))
        .map(|i| i.id.as_str())
        .collect();
    (!group.is_empty()).then(|| leaf(json!(group)))
}

/// The members of ordered list `id` (`ops::util::lists`): `<timeline>#tracks`, `#timelines`,
/// `<item>#effects`, `#fonts.fallback`. `None` when its container does not exist.
pub(super) fn list(project: &Project, id: &str) -> Option<Vec<String>> {
    let ids = |v: Vec<&String>| v.into_iter().cloned().collect();
    match id.split_once('#')? {
        ("", "timelines") => Some(ids(project.timelines.iter().map(|t| &t.id).collect())),
        ("", "fonts.fallback") => Some(project.fonts.fallback.clone()),
        (tl, "tracks") => {
            let tl = project.timelines.iter().find(|t| t.id == tl)?;
            Some(ids(tl.tracks.iter().map(|t| &t.id).collect()))
        }
        (item, "effects") => {
            let (at, i) = find_item(project, item)?;
            let it = &at.get(project).items[i];
            Some(ids(it.common.effects.iter().map(|e| &e.id).collect()))
        }
        _ => None,
    }
}

/// The end of track `t`'s last item (0 when it holds none).
pub(super) fn end_of(t: &Track) -> Rational {
    t.items
        .iter()
        .filter_map(|i| i.end().ok())
        .max()
        .unwrap_or_else(Rational::zero)
}

pub(super) fn track<'a>(project: &'a Project, id: &str) -> Option<&'a Track> {
    tracks(project).find(|t| t.id == id)
}

/// What position `p` on `track` reads in `project`; `to`: the end of the span from it an
/// overwrite covers.
pub(super) fn at(project: &Project, track_id: &str, p: Rational, to: Option<Rational>) -> At {
    track(project, track_id).map_or_else(At::default, |t| at_on(t, p, to))
}

/// What position `p` reads on track `t` ([`at`]), in one pass over its items.
pub(super) fn at_on(t: &Track, p: Rational, to: Option<Rational>) -> At {
    let mut out = At {
        track: true,
        ..At::default()
    };
    let (mut end, mut inside) = (None, false);
    for i in &t.items {
        let e = i.end().ok();
        end = end.max(e);
        if !inside && i.start < p && e.is_some_and(|e| p < e) {
            inside = true;
            out.inside = p.checked_sub(i.start).ok().map(|d| (i.id.clone(), d));
        }
        if out.start.is_none() && i.start == p {
            out.start = Some(i.id.clone());
        }
        if out.end.is_none() && e == Some(p) {
            out.end = Some(i.id.clone());
        }
        if let (Some(to), Some(e)) = (to, e)
            && i.start < to
            && p < e
        {
            out.covered.push((i.id.clone(), i.start, e));
        }
    }
    // A cut at `p` is one whose first item ends there: only where one does.
    if out.end.is_some() {
        let ends = |id: &str| t.items.iter().find(|i| i.id == id).map(Item::end);
        out.cut = (t.transitions.iter())
            .find(|x| ends(&x.between[0]).is_some_and(|e| e.ok() == Some(p)))
            .map(|x| x.id.clone());
    }
    let end = end.unwrap_or_else(Rational::zero);
    out.past_end = (p >= end).then_some(end);
    out
}

/// The end of `track` before a record when the record only appended to it (`before` → `after`):
/// every item it held is unchanged, at least one is new and every new one starts at or after
/// that end. A trim that grows the last item is no append.
pub(super) fn append(before: &Project, after: &Project, track_id: &str) -> Option<Rational> {
    let (b, a) = (track(before, track_id)?, track(after, track_id)?);
    // Every item kept and one new: more items after it (ids are unique on a track).
    if a.items.len() <= b.items.len() {
        return None;
    }
    let old = end_of(b);
    let kept = b
        .items
        .iter()
        .all(|i| a.items.iter().any(|x| x.id == i.id && x == i));
    let new: Vec<&Item> = a
        .items
        .iter()
        .filter(|x| !b.items.iter().any(|i| i.id == x.id))
        .collect();
    (kept && !new.is_empty() && new.iter().all(|x| x.start >= old)).then_some(old)
}

/// Items on each side of an item: before it, after it.
pub(super) type Sides = (Vec<String>, Vec<String>);

/// Item `id`'s neighbours ([`Around`]), passing over the items of `skip.0` before it and of
/// `skip.1` after it, but never over `beside.0` before it nor `beside.1` after it; `None`
/// when it does not exist.
pub(super) fn around(
    project: &Project,
    id: &str,
    skip: &Sides,
    beside: &(Option<String>, Option<String>),
) -> Option<Around> {
    let (at, i) = find_item(project, id)?;
    let items = &at.get(project).items;
    let here = |x: &Item, skip: &[String], own: &Option<String>| {
        !skip.contains(&x.id) || own.as_deref() == Some(x.id.as_str())
    };
    let prev = items[..i]
        .iter()
        .rev()
        .find(|x| here(x, &skip.0, &beside.0))
        .and_then(|x| Some((x.id.clone(), x.end().ok()?)));
    let next = items[i + 1..]
        .iter()
        .find(|x| here(x, &skip.1, &beside.1))
        .map(|x| (x.id.clone(), x.start));
    Some((prev, next))
}
