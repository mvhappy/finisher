//! `fin_core::patch` (arch D50, #320): the entity-level patch between two states of a project.
//!
//! - A patch takes the flat form of the state before to the flat form of the state after, and
//!   that rebuilds the state after: `unflatten(apply(flatten(pre), between(pre, post))) == post`,
//!   over chains of every 4C op (client and internal, track, timeline, marker, bin, asset,
//!   style and font edits, links, effects and keyframes), forwards and undone.
//! - Applying a patch twice is applying it once.
//! - A patch is minimal: each upsert differs from the entity before, each remove names one
//!   that was there.
//! - Every entity a transaction's diff names (or its owner, for the ones kept inline) is in the
//!   patch whenever it changed.
//! - A ripple's shifted items are upserted though the diff names none of them.

use crate::common;

use common::gen4c::{G, Shape, World, base4c, g_any, shape};
use common::*;
use fin_core::patch::{self, Flat, Patch, PatchKind, PatchRecord, Removed, Upsert};
use fin_core::{
    ApplyMode, CommittedTx, Diff, EntityKind, Link, MarkerAdd, MemIds, Op, ParamValue, Project,
    TrackSet, apply_internal, apply_tx_mode,
};
use proptest::prelude::*;
use serde_json::json;

fn mode_for(ops: &[Op]) -> ApplyMode {
    if ops.iter().any(Op::is_internal) {
        ApplyMode::Internal
    } else {
        ApplyMode::Client
    }
}

fn applied(flat: &Flat, p: &Patch) -> Flat {
    let mut f = flat.clone();
    patch::apply(&mut f, p);
    f
}

fn names(p: &Patch, kind: PatchKind, id: &str) -> bool {
    p.upserts.iter().any(|u| u.kind() == kind && u.id() == id)
        || p.removes.iter().any(|r| r.kind == kind && r.id == id)
}

/// The patch entities a diff change stands for: the entity itself, or the owner it is kept
/// inline in (`None`: the project's own part), found in either state.
fn targets(
    c: &fin_core::Change,
    pre: &Project,
    post: &Project,
) -> Vec<Option<(PatchKind, String)>> {
    let one = |k: PatchKind| vec![Some((k, c.id.clone()))];
    let both = [pre, post];
    let tracks = || {
        both.iter()
            .flat_map(|p| &p.timelines)
            .flat_map(|tl| &tl.tracks)
    };
    let items = || tracks().flat_map(|t| &t.items);
    match c.kind {
        EntityKind::Asset => one(PatchKind::Asset),
        EntityKind::Bin => one(PatchKind::Bin),
        EntityKind::Style => one(PatchKind::Style),
        EntityKind::Timeline => one(PatchKind::Timeline),
        EntityKind::Track => one(PatchKind::Track),
        EntityKind::Item => one(PatchKind::Item),
        EntityKind::Transition => tracks()
            .filter(|t| t.transitions.iter().any(|x| x.id == c.id))
            .map(|t| Some((PatchKind::Track, t.id.clone())))
            .collect(),
        EntityKind::Marker => both
            .iter()
            .flat_map(|p| &p.timelines)
            .filter(|tl| tl.markers.iter().any(|m| m.id == c.id))
            .map(|tl| Some((PatchKind::Timeline, tl.id.clone())))
            .collect(),
        EntityKind::Link => items()
            .filter(|i| i.common.link.as_deref() == Some(c.id.as_str()))
            .map(|i| Some((PatchKind::Item, i.id.clone())))
            .collect(),
        EntityKind::Effect => {
            let item = c.id.split('/').next().unwrap_or_default();
            vec![Some((PatchKind::Item, item.to_string()))]
        }
        EntityKind::Font | EntityKind::Project => vec![None],
    }
}

/// Every check of the module docs for the change `pre` → `post` (with the diff that made it).
fn check(pre: &Project, post: &Project, diff: Option<&Diff>) -> Result<Patch, TestCaseError> {
    let p = patch::between(pre, post);
    let (fpre, fpost) = (patch::flatten(pre), patch::flatten(post));
    prop_assert_eq!(&p, &patch::diff(&fpre, &fpost), "between is the flat diff");
    let once = applied(&fpre, &p);
    prop_assert_eq!(&once, &fpost, "the patch takes the flat state across");
    prop_assert_eq!(
        &patch::unflatten(&once).unwrap(),
        post,
        "and rebuilds the state"
    );
    prop_assert_eq!(
        &applied(&once, &p),
        &once,
        "applying it twice is applying it once"
    );
    for u in &p.upserts {
        prop_assert!(
            fpre.entities.get(&(u.kind(), u.id().to_string())) != Some(u),
            "{u:?} is no change"
        );
    }
    for r in &p.removes {
        prop_assert!(
            fpre.entities.contains_key(&(r.kind, r.id.clone())),
            "{r:?} was not there"
        );
        prop_assert!(
            !fpost.entities.contains_key(&(r.kind, r.id.clone())),
            "{r:?} is still there"
        );
    }
    prop_assert_eq!(p.project.is_some(), fpre.project != fpost.project);
    let json = serde_json::to_value(&p).unwrap();
    prop_assert_eq!(
        &serde_json::from_value::<Patch>(json).unwrap(),
        &p,
        "JSON round trip"
    );
    for c in diff.iter().flat_map(|d| &d.changes) {
        // (An inline entity added and taken out again inside the transaction is in neither
        // state: it names no owner, and nothing changed.)
        for t in targets(c, pre, post) {
            match t {
                None => prop_assert!(
                    p.project.is_some() || fpre.project == fpost.project,
                    "{c:?}"
                ),
                Some((k, id)) => {
                    let key = (k, id.clone());
                    let changed = fpre.entities.get(&key) != fpost.entities.get(&key);
                    prop_assert!(
                        !changed || names(&p, k, &id),
                        "{c:?}: {k:?} {id} not in the patch"
                    );
                }
            }
        }
    }
    Ok(p)
}

/// One chain: each transaction checked forwards and undone, and the chain's patches applied
/// in a row rebuild its end.
fn round_trips(shape: &Shape, txs: &[Vec<G>]) -> Result<(), TestCaseError> {
    let start = base4c(shape);
    let mut p = start.clone();
    let mut flat = patch::flatten(&start);
    let mut graveyard = Vec::new();
    for gs in txs {
        let mut w = World::new(&p, MemIds::after(&p), true);
        w.graveyard = std::mem::take(&mut graveyard);
        w.run(gs);
        graveyard = std::mem::take(&mut w.graveyard);
        if w.ops.is_empty() {
            continue;
        }
        let t = fin_core::canonicalize(&p, &tx(w.ops.clone())).unwrap();
        let a = apply_tx_mode(&p, &t, &mut MemIds::after(&p), mode_for(&w.ops)).unwrap();
        prop_assert_eq!(&a.project, &w.state);
        let forward = check(&p, &a.project, Some(&a.diff))?;
        let back = apply_internal(
            &a.project,
            &tx(a.inverse.clone()),
            &mut MemIds::after(&a.project),
        )
        .unwrap();
        prop_assert_eq!(&back.project, &p);
        check(&a.project, &p, Some(&back.diff))?;
        patch::apply(&mut flat, &forward);
        p = a.project;
    }
    prop_assert_eq!(patch::unflatten(&flat).unwrap(), p);
    check(&start, &patch::unflatten(&flat).unwrap(), None)?;
    Ok(())
}

proptest! {
    #![proptest_config(prop_config(256))]
    /// Chains of one to four transactions of every op, each checked forwards and undone, and
    /// the chain's patches applied in a row rebuild its end.
    #[test]
    fn patch_round_trips_every_4c_op(
        shape in shape(),
        txs in prop::collection::vec(prop::collection::vec(g_any(), 1..5), 1..5),
    ) {
        round_trips(&shape, &txs)?;
    }
}

/// #1056: a track matte added on a linked item, then a ripple move of its group, round-trips.
#[test]
fn mask_then_move_linked_round_trips() {
    let shape = Shape {
        lens: vec![vec![12, 12], vec![12, 12], vec![]],
        linked: true,
        transitions: true,
        captions: 0,
        effects: true,
        pinned: false,
    };
    let txs = vec![
        vec![G::Mask(0, 0, 0, 14)],
        vec![G::MoveLinked {
            k: 0,
            to: 0,
            at: Some(0),
        }],
    ];
    round_trips(&shape, &txs).unwrap();
}

#[test]
fn no_change_is_an_empty_patch() {
    let p = base4c(&gen4c_shape());
    let patch = patch::between(&p, &p);
    assert!(patch.is_empty());
    assert_eq!(serde_json::to_value(&patch).unwrap(), json!({}));
}

fn gen4c_shape() -> common::gen4c::Shape {
    common::gen4c::Shape {
        lens: vec![vec![20, 30], vec![25], vec![]],
        linked: true,
        transitions: true,
        captions: 2,
        effects: true,
        pinned: true,
    }
}

#[test]
fn ripple_delete_upserts_the_shifted_items() {
    let pre = with_clips(&[10, 10, 10]);
    let a = apply(&pre, vec![delete("c1")]);
    // The diff names the deleted item only; the later ones moved by a shift.
    let named: Vec<&str> = a.diff.changes.iter().map(|c| c.id.as_str()).collect();
    assert!(
        !named.contains(&"c2") && !named.contains(&"c3"),
        "{named:?}"
    );
    assert!(!a.diff.shifts.is_empty());
    let p = patch::between(&pre, &a.project);
    assert_eq!(
        p.removes,
        vec![Removed {
            kind: PatchKind::Item,
            id: "c1".into()
        }]
    );
    let ups: Vec<(PatchKind, &str)> = p.upserts.iter().map(|u| (u.kind(), u.id())).collect();
    assert_eq!(
        ups,
        [
            (PatchKind::Track, "t1"),
            (PatchKind::Item, "c2"),
            (PatchKind::Item, "c3")
        ]
    );
    let Upsert::Track {
        items, timeline, ..
    } = &p.upserts[0]
    else {
        panic!("{:?}", p.upserts[0])
    };
    assert_eq!(
        (timeline.as_str(), items.clone()),
        ("tl1", vec!["c2".to_string(), "c3".to_string()])
    );
    assert!(p.project.is_none());
}

#[test]
fn unflatten_refuses_a_missing_or_orphaned_entity() {
    let p = with_clips(&[10, 10]);
    let mut flat = patch::flatten(&p);
    flat.entities.remove(&(PatchKind::Item, "c1".into()));
    let e = patch::unflatten(&flat).unwrap_err();
    assert_eq!(e.code, "INVALID_PATCH");
    assert_eq!(e.details["id"], "c1");
    assert_eq!(e.details["reason"], "missing");
    let mut flat = patch::flatten(&p);
    let Some(Upsert::Track { items, .. }) = flat.entities.get_mut(&(PatchKind::Track, "t1".into()))
    else {
        panic!()
    };
    items.retain(|i| i != "c2");
    let e = patch::unflatten(&flat).unwrap_err();
    assert_eq!(
        (e.details["id"].clone(), e.details["reason"].clone()),
        (json!("c2"), json!("orphan"))
    );
}

/// A record's wire shape: camelCase, the patch's values, an edit's `kind` and every empty part
/// omitted; a resync record carries no values.
#[test]
fn patch_record_json() {
    let pre = project();
    let a = apply(
        &pre,
        vec![
            MarkerAdd {
                id: "$m".into(),
                timeline: "tl1".into(),
                at: secs(2),
                duration: None,
                label: "intro".into(),
                color: None,
            }
            .into(),
            TrackSet {
                track: "t2".into(),
                path: "mute".into(),
                value: Some(ParamValue::Bool(true)),
            }
            .into(),
        ],
    );
    let mut c = CommittedTx {
        min_schema_version: None,
        rev: 7,
        tx: tx(vec![]),
        diff: a.diff.clone(),
        bindings: a.bindings.clone(),
        link: None,
    };
    let record = PatchRecord::new(&c, patch::between(&pre, &a.project));
    let want = json!({
        "rev": 7, "txId": "tx-test", "author": "test", "branch": "main",
        "upserts": [
            {
                "kind": "timeline", "id": "tl1",
                "value": {
                    "id": "tl1", "name": "Timeline 1", "rate": "30",
                    "resolution": { "width": 1080, "height": 1920 },
                    "markers": [{ "id": "m1", "at": "2", "label": "intro" }],
                },
                "tracks": ["t1", "t2"],
            },
            {
                "kind": "track", "id": "t2", "timeline": "tl1",
                "value": { "id": "t2", "kind": "audio", "name": "A1", "mute": true },
                "items": [],
            },
        ],
    });
    assert_eq!(serde_json::to_value(&record).unwrap(), want);
    let back: PatchRecord = serde_json::from_value(want).unwrap();
    assert_eq!(back, record);
    assert_eq!(back.patch(), patch::between(&pre, &a.project));
    c.link = Some(Box::new(Link::Undo {
        undoes: vec!["tx-0".into()],
    }));
    let resync = PatchRecord::resync(&c);
    assert_eq!(
        serde_json::to_value(&resync).unwrap(),
        json!({
            "rev": 7, "txId": "tx-test", "author": "test", "branch": "main",
            "kind": "undo", "resync": true,
        })
    );
}

#[test]
fn project_part_carries_the_timeline_order_and_pins() {
    let pre = base4c(&gen4c_shape());
    let mut post = pre.clone();
    post.name = "Renamed".into();
    let p = patch::between(&pre, &post);
    assert!(p.upserts.is_empty() && p.removes.is_empty());
    let part = serde_json::to_value(p.project.as_ref().unwrap()).unwrap();
    assert_eq!(part["name"], "Renamed");
    assert_eq!(part["timelines"], json!(["tl1"]));
    assert!(part["fonts"]["pins"].is_object(), "{part}");
    for absent in ["assets", "bins", "styles"] {
        assert!(part.get(absent).is_none(), "{absent}: {part}");
    }
}

/// Each own field of a project, a timeline and a track changed alone: the comparisons that
/// build nothing see it, as the parts built do; a change of the children alone is none.
#[test]
fn same_parts_see_every_own_field_and_no_child() {
    use fin_core::{Timeline, Track, TrackKind};
    /// An edit of a part, and whether the part's own fields are the same after it.
    type Edit<T> = (fn(&mut T), bool);
    let pre = base4c(&gen4c_shape());

    let project: [Edit<Project>; 10] = [
        (|p| p.id.push('x'), false),
        (|p| p.name.push('x'), false),
        (|p| p.schema_version += 1, false),
        (|p| p.rate = secs(24), false),
        (|p| p.fonts = Default::default(), false),
        (|p| p.content_language = Some("uk".into()), false),
        (|p| p.timelines[0].id.push('x'), false),
        (|p| p.timelines.clear(), false),
        (|p| p.timelines[0].tracks.clear(), true),
        (
            |p| (p.assets.clear(), p.bins.clear(), p.styles.clear()).0,
            true,
        ),
    ];
    for (n, (edit, same)) in project.iter().enumerate() {
        let mut post = pre.clone();
        edit(&mut post);
        assert_eq!(patch::same_own_part(&pre, &post), *same, "project {n}");
        let built = patch::own_part(&pre) == patch::own_part(&post);
        assert_eq!(built, *same, "project {n}, built");
    }

    let timeline: [Edit<Timeline>; 6] = [
        (|t| t.id.push('x'), false),
        (|t| t.name.push('x'), false),
        (|t| t.rate = secs(24), false),
        (|t| t.resolution.width += 2, false),
        (|t| t.markers.push(marker()), false),
        (|t| t.tracks.clear(), true),
    ];
    for (n, (edit, same)) in timeline.iter().enumerate() {
        let (a, mut b) = (&pre.timelines[0], pre.timelines[0].clone());
        edit(&mut b);
        assert_eq!(patch::same_timeline_part(a, &b), *same, "timeline {n}");
        let built = patch::split_timeline(a).0 == patch::split_timeline(&b).0;
        assert_eq!(built, *same, "timeline {n}, built");
    }

    fn other(kind: TrackKind) -> TrackKind {
        match kind {
            TrackKind::Audio => TrackKind::Video,
            _ => TrackKind::Audio,
        }
    }
    let track: [Edit<Track>; 9] = [
        (|t| t.id.push('x'), false),
        (|t| t.kind = other(t.kind), false),
        (|t| t.name.push('x'), false),
        (|t| t.mute = !t.mute, false),
        (|t| t.solo = !t.solo, false),
        (|t| t.lock = !t.lock, false),
        (|t| t.gain += 1.0, false),
        (|t| t.transitions.clear(), false),
        (|t| t.items.clear(), true),
    ];
    let a = &pre.timelines[0].tracks[0];
    assert!(!a.transitions.is_empty() && !a.items.is_empty());
    for (n, (edit, same)) in track.iter().enumerate() {
        let mut b = a.clone();
        edit(&mut b);
        assert_eq!(patch::same_track_part(a, &b), *same, "track {n}");
        let built = patch::split_track(a).0 == patch::split_track(&b).0;
        assert_eq!(built, *same, "track {n}, built");
    }
}

fn marker() -> fin_core::Marker {
    serde_json::from_value(json!({ "id": "m9", "at": "1", "label": "here" })).unwrap()
}
