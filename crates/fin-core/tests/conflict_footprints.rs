//! Every op's footprint (spec §4.3, Decision 17): one op of every kind applied for real, its
//! footprint read from its own diff. The rules that judge footprints against each other are in
//! `conflict_rules.rs`.

use crate::common;
use crate::conflict_rules::{base, fp};

use std::collections::BTreeSet;

use common::moves::{link, move_to, slide, unlink};
use common::*;
use fin_core::rebase::Touch;
use fin_core::{
    AssetMove, BinAdd, BinMove, BinRemove, Edge, InsertMode, MarkerAdd, MarkerRemove, MarkerSet,
    Op, Project, TimelineAdd, TimelineRemove, TimelineSet, TrackAdd, TrackKind, TrackMove,
    TrackRemove, TrackSet,
};

/// The project's content language: the entity and the parameter `project.setContentLanguage`
/// touches.
const LANGUAGE: &str = "contentLanguage";

/// One op of every kind, applied for real so each footprint comes from its own diff, with a
/// check that the match stays exhaustive: a new op must get a footprint (and a case here)
/// before this compiles.
#[test]
fn every_op_has_a_footprint() {
    let p = base();
    let spare = apply(&p, vec![av_asset("$b", secs(10))]).project;
    let long = apply(&p, vec![av_asset("$long", secs(1000))]);
    let long_id = long.bindings["$long"].clone();
    let long = long.project;
    let deleted = apply(&p, vec![delete("c3")]);
    // c2 (video) with effects fx1 and fx2, c3 with an opacity keyframe (Task 14).
    let fx = |kind: &str| -> Op {
        fin_core::EffectAdd {
            item: "c2".into(),
            id: format!("${kind}"),
            kind: kind.into(),
            at: None,
            params: Default::default(),
        }
        .into()
    };
    let keyed = |at: i64| -> Op {
        fin_core::KeyframeSet {
            item: "c3".into(),
            path: "opacity".into(),
            key: None,
            at: Some(secs(at)),
            value: fin_core::ParamValue::Number(0.5),
            interp: fin_core::Interp::Linear,
        }
        .into()
    };
    let busy = apply(&p, vec![fx("blur"), fx("lut"), keyed(1)]).project;
    let unfx = apply(
        &busy,
        vec![
            fin_core::EffectRemove {
                item: "c2".into(),
                effect: "fx1".into(),
            }
            .into(),
        ],
    );
    let unkey = apply(
        &busy,
        vec![fin_core::KeyframeRemove::timed("c3", "opacity", secs(1)).into()],
    );
    let cases = [
        (p.clone(), av_asset("$b", secs(10)), vec![]),
        // #724: the items it trims (or removes) come from its diff.
        (
            p.clone(),
            fin_core::TrackCloseRange {
                track: "t1".into(),
                from: secs(4),
                to: secs(6),
            }
            .into(),
            vec!["t1"],
        ),
        (
            p.clone(),
            fin_core::TrackOpenRange {
                track: "t1".into(),
                at: secs(5),
                duration: secs(1),
            }
            .into(),
            vec!["t1"],
        ),
        (spare, Op::AssetRemove { id: "a2".into() }, vec![]),
        (
            p.clone(),
            insert("$n", "t1", secs(10), "a1", secs(0), secs(1)),
            vec!["t1"],
        ),
        (p.clone(), trim("c3", Edge::End, secs(-1)), vec!["t2"]),
        (p.clone(), delete("c3"), vec!["t2"]),
        (
            p.clone(),
            fin_core::ItemRemove {
                id: "c2".into(),
                mode: fin_core::DeleteMode::Ripple,
            }
            .into(),
            vec!["t1"],
        ),
        (
            deleted.project.clone(),
            deleted.inverse[0].clone(),
            vec!["t2"],
        ),
        // Ops that record no shift are on their item's track through their changes' `track`.
        (
            p.clone(),
            fin_core::ItemDelete {
                item: "c3".into(),
                mode: fin_core::DeleteMode::Lift,
            }
            .into(),
            vec!["t2"],
        ),
        (
            p.clone(),
            fin_core::ItemTrim {
                item: "c1".into(),
                edge: Edge::End,
                delta: secs(-1),
                mode: fin_core::TrimMode::Overwrite,
                alone: false,
            }
            .into(),
            vec!["t1"],
        ),
        (
            p.clone(),
            fin_core::ItemSlip {
                item: "c3".into(),
                delta: secs(1),
            }
            .into(),
            vec!["t2"],
        ),
        // 6E Task 28 (OD2d): c3 onto a long asset of its own.
        (
            long.clone(),
            fin_core::ItemRelink {
                item: "c3".into(),
                asset: long_id.clone(),
            }
            .into(),
            vec!["t2"],
        ),
        (
            p.clone(),
            fin_core::ItemSplit {
                item: "c3".into(),
                offset: secs(2),
                id: "$r".into(),
            }
            .into(),
            vec!["t2"],
        ),
        (
            p.clone(),
            fin_core::ParamSet {
                item: "c3".into(),
                path: "opacity".into(),
                value: Some(fin_core::ParamValue::Number(0.5)),
            }
            .into(),
            vec!["t2"],
        ),
        (p.clone(), fx("blur"), vec!["t1"]),
        (
            busy.clone(),
            fin_core::EffectRemove {
                item: "c2".into(),
                effect: "fx1".into(),
            }
            .into(),
            vec!["t1"],
        ),
        (
            busy.clone(),
            fin_core::EffectMove {
                item: "c2".into(),
                effect: "fx1".into(),
                to: 1,
            }
            .into(),
            vec!["t1"],
        ),
        (busy.clone(), keyed(2), vec!["t2"]),
        (
            busy.clone(),
            fin_core::KeyframeRemove {
                item: "c3".into(),
                path: "opacity".into(),
                key: None,
                at: Some(secs(1)),
            }
            .into(),
            vec!["t2"],
        ),
        (unfx.project.clone(), unfx.inverse[0].clone(), vec!["t1"]),
        (unkey.project.clone(), unkey.inverse[0].clone(), vec!["t2"]),
    ];
    let linked = apply(&p, vec![link(&["c1", "c3"], "$g")]).project;
    let more = [
        (
            p.clone(),
            move_to("c1", "t2", secs(5), InsertMode::Ripple),
            vec!["t1", "t2"],
        ),
        (p.clone(), slide("c2", secs(-1)), vec!["t1"]),
        (p.clone(), link(&["c1", "c3"], "$g"), vec!["t1", "t2"]),
        (linked, unlink("lk1"), vec!["t1", "t2"]),
    ];
    // Transitions need a cut with handles: c2 reads from 5 s on.
    let cut = with_sourced(&[(5, 0), (5, 5)]);
    let set = |id: &str| -> Op {
        fin_core::TransitionSet {
            id: id.into(),
            track: "t1".into(),
            between: ["c1".into(), "c2".into()],
            kind: fin_core::TransitionKind::Dissolve.into(),
            duration: secs(1),
            curve: fin_core::Curve::Linear,
            params: Default::default(),
        }
        .into()
    };
    let dissolved = apply(&cut, vec![set("$t")]).project;
    let transitions = [
        (cut, set("$t"), vec!["t1"]),
        (dissolved.clone(), set("tr1"), vec!["t1"]),
        (
            dissolved,
            fin_core::TransitionRemove {
                transition: "tr1".into(),
            }
            .into(),
            vec!["t1"],
        ),
    ];
    let tl2 = apply(&p, vec![timeline_add()]).project;
    let no_t2 = apply(&p, vec![track_remove()]);
    let no_tl2 = apply(
        &tl2,
        vec![
            TimelineRemove {
                timeline: "tl2".into(),
            }
            .into(),
        ],
    );
    let structure = [
        (
            p.clone(),
            TrackAdd {
                id: "$t".into(),
                timeline: "tl1".into(),
                kind: TrackKind::Video,
                index: None,
                name: None,
            }
            .into(),
            vec!["t3"],
        ),
        (p.clone(), track_remove(), vec!["t2"]),
        (no_t2.project, no_t2.inverse[0].clone(), vec!["t2"]),
        (
            p.clone(),
            TrackMove {
                track: "t1".into(),
                index: 1,
            }
            .into(),
            vec!["t1"],
        ),
        (
            p.clone(),
            TrackSet {
                track: "t1".into(),
                path: "mute".into(),
                value: Some(fin_core::ParamValue::Bool(true)),
            }
            .into(),
            vec!["t1"],
        ),
        (p.clone(), timeline_add(), vec![]),
        (
            tl2.clone(),
            TimelineSet {
                timeline: "tl2".into(),
                path: "name".into(),
                value: Some(fin_core::ParamValue::Text("Teaser".into())),
            }
            .into(),
            vec![],
        ),
        (
            tl2,
            TimelineRemove {
                timeline: "tl2".into(),
            }
            .into(),
            vec![],
        ),
        (no_tl2.project, no_tl2.inverse[0].clone(), vec![]),
    ];
    let marker = || -> Op {
        MarkerAdd {
            id: "$m".into(),
            timeline: "tl1".into(),
            at: secs(1),
            duration: None,
            label: "Cue".into(),
            color: None,
        }
        .into()
    };
    let bin = |id: &str, parent: Option<&str>| -> Op {
        BinAdd {
            id: id.into(),
            name: "Bin".into(),
            parent: parent.map(str::to_string),
        }
        .into()
    };
    let lib = apply(&p, vec![marker(), bin("$b", None), bin("$c", None)]).project;
    let library = [
        (p.clone(), marker(), vec![]),
        (
            lib.clone(),
            MarkerSet {
                marker: "m1".into(),
                path: "label".into(),
                value: Some(fin_core::ParamValue::Text("Intro".into())),
            }
            .into(),
            vec![],
        ),
        (
            lib.clone(),
            MarkerRemove {
                marker: "m1".into(),
            }
            .into(),
            vec![],
        ),
        (p.clone(), bin("$b", None), vec![]),
        (
            lib.clone(),
            BinMove {
                bin: "b2".into(),
                parent: Some("b1".into()),
            }
            .into(),
            vec![],
        ),
        (lib.clone(), BinRemove { bin: "b2".into() }.into(), vec![]),
        (
            lib.clone(),
            AssetMove {
                asset: "a1".into(),
                bin: Some("b1".into()),
            }
            .into(),
            vec![],
        ),
        (
            lib.clone(),
            fin_core::AssetReprobe {
                asset: "a1".into(),
                video: lib.assets["a1"].video.clone(),
                audio: lib.assets["a1"].audio.clone(),
            }
            .into(),
            vec![],
        ),
        (
            lib.clone(),
            fin_core::AssetUpdate {
                id: "a1".into(),
                kind: fin_core::AssetKind::Media,
                location: fin_core::AssetLocation::project("media/v2.mov"),
                fingerprint: "fp2:30bab95953620a6938ca0114f3bdb71410839b0ca0bb66dcf304369dcb3cb7e6"
                    .into(),
                content_hash: None,
                duration: lib.assets["a1"].duration,
                video: lib.assets["a1"].video.clone(),
                audio: lib.assets["a1"].audio.clone(),
                image: None,
                lottie: None,
                font: None,
                lut: None,
                pins: std::collections::BTreeMap::new(),
            }
            .into(),
            vec![],
        ),
        (
            lib.clone(),
            fin_core::AssetHash {
                id: "a1".into(),
                fingerprint: lib.assets["a1"].fingerprint.clone(),
                content_hash: Some(blake3('e')),
            }
            .into(),
            vec![],
        ),
    ];
    let language: Op = fin_core::ProjectSetContentLanguage {
        language: Some("uk".into()),
    }
    .into();
    let styles_fonts = styles_and_fonts(&p)
        .into_iter()
        .chain(caption_edits(&p))
        .chain(mask_ops(&p))
        .chain([(p.clone(), language, vec![])]);
    let mut seen = BTreeSet::new();
    for (at, op, tracks) in cases
        .into_iter()
        .chain(more)
        .chain(transitions)
        .chain(structure)
        .chain(library)
        .chain(styles_fonts)
    {
        let (op, f, _) = fp(&at, op);
        seen.insert(op.name());
        assert_eq!(
            f.tracks.iter().map(String::as_str).collect::<Vec<_>>(),
            tracks,
            "{}",
            op.name()
        );
        let want = match &op {
            Op::AssetAdd(a) => f.creates == [a.id.clone()] && f.touches.is_empty(),
            Op::AssetRemove { id } => {
                f.removes == [id.clone()] && f.touches == [(id.clone(), Touch::Exists)]
            }
            Op::ClipInsert {
                id, track, asset, ..
            } => f.creates == [id.clone()] && f.uses == [asset.clone(), track.clone()],
            Op::ItemInsert(i) => {
                f.creates == [i.id.clone()]
                    && f.uses == [i.body.asset().unwrap().to_string(), i.track.clone()]
            }
            Op::ClipTrim { clip, edge, .. } => f.touches == [(clip.clone(), Touch::Edge(*edge))],
            Op::ItemTrim(t) => f.touches == [(t.item.clone(), Touch::Edge(t.edge))],
            Op::ClipDelete { clip: id }
            | Op::ItemDelete(fin_core::ItemDelete { item: id, .. })
            | Op::ItemRemove(fin_core::ItemRemove { id, .. }) => {
                f.removes == [id.clone()] && f.touches == [(id.clone(), Touch::Exists)]
            }
            Op::ItemRestore(r) => {
                f.creates == [r.item.id.clone()]
                    && f.uses == [r.item.asset().unwrap().to_string(), r.track.clone()]
            }
            Op::ItemSlip(s) => f.touches == [(s.item.clone(), Touch::Param("sourceIn".into()))],
            // The item's `asset`, and a use of the new asset (`REMOVED` once it is gone).
            Op::ItemRelink(r) => {
                f.touches == [(r.item.clone(), Touch::Param("asset".into()))]
                    && f.uses == [r.asset.clone()]
            }
            Op::ItemMove(m) => {
                f.touches == [(m.item.clone(), Touch::Param("start".into()))]
                    && f.uses == [m.track.clone()]
            }
            Op::ItemSlide(s) => {
                f.touches
                    == [
                        (s.item.clone(), Touch::Param("start".into())),
                        ("c1".to_string(), Touch::Edge(Edge::End)),
                    ]
            }
            Op::ItemLink(l) => {
                f.creates == [l.id.clone()]
                    && f.touches
                        == l.items
                            .iter()
                            .map(|i| (i.clone(), Touch::Param("link".into())))
                            .collect::<Vec<_>>()
            }
            Op::ItemUnlink(u) => {
                f.removes == [u.group.clone()]
                    && f.touches
                        == [
                            (u.group.clone(), Touch::Exists),
                            ("c1".to_string(), Touch::Param("link".into())),
                            ("c3".to_string(), Touch::Param("link".into())),
                        ]
            }
            Op::ItemSplit(s) => {
                f.touches
                    == [
                        (s.item.clone(), Touch::Exists),
                        (s.item.clone(), Touch::Edge(Edge::End)),
                        (s.item.clone(), Touch::Param("asset".into())),
                    ]
                    && f.creates == [s.id.clone()]
            }
            Op::TransitionSet(s) => {
                let mut want = vec![
                    ("c1".to_string(), Touch::Param("transition.out".into())),
                    ("c2".to_string(), Touch::Param("transition.in".into())),
                ];
                // An update touches the transition; a create creates it.
                let update = f.creates.is_empty();
                if update {
                    want.push((s.id.clone(), Touch::Exists));
                }
                f.touches == want && f.uses == [s.track.clone()] && (update || f.creates == ["tr1"])
            }
            Op::TransitionRemove(r) => {
                f.removes == [r.transition.clone()]
                    && f.touches == [(r.transition.clone(), Touch::Exists)]
            }
            // Ordered lists are entities (`ops::util::lists`): every placement uses the list;
            // an index is carried to the head by its neighbours (`rebase::places`), never by
            // putting the list back.
            Op::TrackAdd(a) => {
                f.creates == [a.id.clone()] && f.uses == [a.timeline.as_str(), "tl1#tracks"]
            }
            Op::TrackRemove(r) => {
                f.removes == [r.track.clone(), "c3".into()]
                    && f.touches == [(r.track.clone(), Touch::Exists)]
                    && f.uses == ["tl1#tracks"]
            }
            Op::TrackRestore(r) => {
                f.creates == [r.track.id.clone(), "c3".into()]
                    && f.uses == ["tl1", "tl1#tracks", "a1"]
                    && !f.overwrites.contains(&"tl1#tracks".to_string())
            }
            Op::TrackMove(m) => {
                f.touches == [(m.track.clone(), Touch::Param("index".into()))]
                    && f.uses == ["tl1#tracks"]
            }
            Op::TrackSet(s) => f.touches == [(s.track.clone(), Touch::Param(s.path.clone()))],
            Op::TimelineAdd(a) => {
                f.creates == [a.id.clone()] && f.touches.is_empty() && f.uses == ["#timelines"]
            }
            Op::TimelineSet(s) => f.touches == [(s.timeline.clone(), Touch::Param(s.path.clone()))],
            Op::TimelineRemove(r) => {
                f.removes == [r.timeline.clone()]
                    && f.touches == [(r.timeline.clone(), Touch::Exists)]
                    && f.uses == ["#timelines"]
            }
            Op::TimelineRestore(r) => {
                f.creates == [r.timeline.id.clone()]
                    && !f.overwrites.contains(&"#timelines".to_string())
            }
            Op::MarkerAdd(a) => f.creates == [a.id.clone()] && f.uses == [a.timeline.clone()],
            Op::MarkerSet(s) => f.touches == [(s.marker.clone(), Touch::Param(s.path.clone()))],
            Op::MarkerRemove(r) => {
                f.removes == [r.marker.clone()] && f.touches == [(r.marker.clone(), Touch::Exists)]
            }
            Op::BinAdd(a) => f.creates == [a.id.clone()] && f.uses.is_empty(),
            Op::BinMove(m) => {
                f.touches == [(m.bin.clone(), Touch::Param("parent".into()))] && f.uses == ["b1"]
            }
            Op::BinRemove(r) => {
                f.removes == [r.bin.clone()] && f.touches == [(r.bin.clone(), Touch::Exists)]
            }
            Op::AssetMove(m) => {
                f.touches == [(m.asset.clone(), Touch::Param("bin".into()))] && f.uses == ["b1"]
            }
            Op::AssetReprobe(r) => {
                f.touches
                    == [
                        (r.asset.clone(), Touch::Param("video".into())),
                        (r.asset.clone(), Touch::Param("audio".into())),
                    ]
                    && f.uses.is_empty()
            }
            Op::AssetUpdate(u) => {
                let params = [
                    "location",
                    "fingerprint",
                    "contentHash",
                    "duration",
                    "video",
                    "audio",
                ];
                f.touches
                    == params
                        .map(|p| (u.id.clone(), Touch::Param(p.into())))
                        .to_vec()
                    && f.uses.is_empty()
            }
            Op::AssetHash(h) => {
                f.touches == [(h.id.clone(), Touch::Param("contentHash".into()))]
                    && f.uses.is_empty()
            }
            Op::ParamSet(s) => f.touches == [(s.item.clone(), Touch::Param(s.path.clone()))],
            Op::EffectAdd(a) => {
                f.creates == [format!("c2/{}", a.id)]
                    && f.touches == [("c2".to_string(), Touch::Exists)]
                    && f.uses == ["c2#effects"]
            }
            Op::EffectRemove(r) => {
                f.touches
                    == [
                        (format!("c2/{}", r.effect), Touch::Exists),
                        ("c2".to_string(), Touch::Exists),
                    ]
                    && f.removes == [format!("c2/{}", r.effect)]
                    && f.uses == ["c2#effects"]
            }
            // The effect order is a list entity judged by neighbours (`rebase::places`), not
            // a parameter; a move sets its effect's own `index`.
            Op::EffectMove(m) => {
                f.touches == [(format!("c2/{}", m.effect), Touch::Param("index".into()))]
                    && f.uses == [format!("c2/{}", m.effect), "c2#effects".into()]
            }
            Op::KeyframeSet(k) => {
                let key = k.key.as_deref().unwrap();
                f.touches == [("c3".to_string(), Touch::Param(format!("opacity#{key}")))]
            }
            // The path's last keyframe: the path itself changes too.
            Op::KeyframeRemove(k) => {
                let key = k.key.as_deref().unwrap();
                f.touches
                    == [
                        ("c3".to_string(), Touch::Param(format!("opacity#{key}"))),
                        ("c3".to_string(), Touch::Param("opacity".into())),
                    ]
            }
            // A path's first keyframe back: the path itself changes too.
            Op::KeyframeRestore(k) => {
                f.touches
                    == [
                        ("c3".to_string(), Touch::Param(format!("opacity#{}", k.key))),
                        ("c3".to_string(), Touch::Param("opacity".into())),
                    ]
            }
            Op::EffectRestore(r) => {
                f.creates == [format!("c2/{}", r.effect.id)]
                    && f.touches.is_empty()
                    && !f.overwrites.contains(&"c2#effects".to_string())
            }
            Op::TrackCloseRange(c) => {
                f.touches
                    == [
                        ("c1".to_string(), Touch::Edge(Edge::End)),
                        ("c2".to_string(), Touch::Edge(Edge::Start)),
                    ]
                    && f.uses == [c.track.clone()]
                    && f.removes.is_empty()
            }
            Op::TrackOpenRange(o) => f.touches.is_empty() && f.uses == [o.track.clone()],
            Op::StyleAdd(a) => f.creates == [a.id.clone()] && f.uses.is_empty(),
            Op::StyleSet(s) => f.touches == [(s.style.clone(), Touch::Param(s.path.clone()))],
            // #316: it conflicts with a `style.set safeZone`, and records its own path.
            Op::StyleSetSafeArea(s) => {
                f.touches
                    == [
                        (s.style.clone(), Touch::Param("safeZone".into())),
                        (s.style.clone(), Touch::Param("safeArea".into())),
                    ]
            }
            Op::StyleRemove(r) => {
                f.removes == [r.style.clone()] && f.touches == [(r.style.clone(), Touch::Exists)]
            }
            Op::FontPin(p) => {
                let placed: &[&str] = if p.fallback.is_some() {
                    &["#fonts.fallback"]
                } else {
                    &[]
                };
                f.creates == [format!("font/{}", p.key)] && f.uses == placed
            }
            Op::FontUnpin(u) => {
                // Its inverse pins the old file back: it meets a repin or a reorder (spec §4.3).
                let e = format!("font/{}", u.key);
                f.removes == [e.clone()]
                    && f.touches
                        == [
                            (e.clone(), Touch::Exists),
                            (e.clone(), Touch::Param("sha256".into())),
                            (e, Touch::Param("fallback".into())),
                        ]
                    && f.uses == ["#fonts.fallback"]
            }
            Op::FontRepin(r) => {
                f.touches == [(format!("font/{}", r.key), Touch::Param("sha256".into()))]
            }
            Op::CaptionSetText(fin_core::CaptionSetText { item, .. })
            | Op::CaptionSetWords(fin_core::CaptionSetWords { item, .. }) => {
                f.touches == [(item.clone(), Touch::Param("caption.words".into()))]
            }
            Op::CaptionSplit(s) => {
                f.touches
                    == [
                        (s.item.clone(), Touch::Exists),
                        (s.item.clone(), Touch::Edge(Edge::End)),
                        (s.item.clone(), Touch::Param("caption.words".into())),
                        (s.item.clone(), Touch::Param("caption.style".into())),
                    ]
                    && f.creates == [s.id.clone()]
            }
            Op::CaptionMerge(m) => {
                f.touches
                    == [
                        (m.item.clone(), Touch::Exists),
                        (m.with.clone(), Touch::Exists),
                        (m.item.clone(), Touch::Edge(Edge::End)),
                        (m.item.clone(), Touch::Param("caption.words".into())),
                    ]
                    && f.removes == [m.with.clone()]
            }
            Op::CaptionSetStyle(s) => {
                f.touches == [(s.item.clone(), Touch::Param("caption.style".into()))]
                    && f.uses.is_empty()
            }
            // The item's mask group and each of its params (plan 6D Task 5).
            Op::MaskSet(s) => {
                f.touches == mask_touches(&s.item) && f.uses == [s.mask.matte.clone()]
            }
            Op::MaskRemove(r) => f.touches == mask_touches(&r.item) && f.uses.is_empty(),
            // An entry and the item's mask order, and its source (arch D47).
            Op::MaskAdd(_) | Op::MaskUpdate(_) | Op::MaskMove(_) | Op::MaskDrop(_) => {
                common::mask_list::footprint_ok(&op, &f)
            }
            // The project's own member, an entity named by its key: one parameter, on no track.
            Op::ProjectSetContentLanguage(_) => {
                f.touches == [(LANGUAGE.to_string(), Touch::Param(LANGUAGE.into()))]
                    && f.uses.is_empty()
                    && f.creates.is_empty()
                    && f.removes.is_empty()
            }
            // The test-only synthetic op (#317) is in no table of this file.
            #[cfg(any(feature = "test-skew-additive", feature = "test-skew-breaking"))]
            Op::SkewProbe(_) => unreachable!("skew.probe is not listed here"),
        };
        assert!(want, "{}: {f:?}", op.name());
        assert!(
            !f.creates.iter().chain(&f.uses).any(|x| x.starts_with('$')),
            "{f:?}"
        );
    }
    assert_eq!(seen.len(), 64);
}

/// What a mask op touches on `item`: its `mask` group, then each mask path.
fn mask_touches(item: &str) -> Vec<(String, Touch)> {
    [
        "mask",
        "mask.matte",
        "mask.feather",
        "mask.choke",
        "mask.invert",
    ]
    .into_iter()
    .map(|p| (item.to_string(), Touch::Param(p.into())))
    .collect()
}

/// `mask.set` and `mask.remove` (plan 6D Task 5) on `c2`, with matte `a2`; both on `t1`.
fn mask_ops(p: &Project) -> Vec<(Project, Op, Vec<&'static str>)> {
    let matte = fin_core::AssetAdd {
        kind: fin_core::AssetKind::Matte,
        ..fin_core::AssetAdd::media(
            "$m",
            fin_core::AssetLocation::project("m/matte.mp4"),
            secs(10),
            Some(fin_core::VideoInfo::coded(1920, 1080, secs(30))),
            None,
            "fp2:2c7f9141283c3b8002d81d9766397cd850e4237dbe4eb44c21ffb157a8cfef92",
        )
    };
    let set: Op = fin_core::MaskSet {
        item: "c2".into(),
        mask: fin_core::Mask {
            matte: "a2".into(),
            feather: 0.0,
            choke: 0.0,
            invert: false,
        },
        keyframes: Default::default(),
    }
    .into();
    let with_matte = apply(p, vec![matte.into()]).project;
    let masked = apply(&with_matte, vec![set.clone()]).project;
    let remove: Op = fin_core::MaskRemove { item: "c2".into() }.into();
    let list = common::mask_list::ops(&with_matte);
    let legacy = vec![(with_matte, set, vec!["t1"]), (masked, remove, vec!["t1"])];
    legacy.into_iter().chain(list).collect()
}

/// The style and font ops (plan 4C Task 18), each at a project where it applies; none is on
/// a track.
fn styles_and_fonts(p: &Project) -> Vec<(Project, Op, Vec<&'static str>)> {
    use fin_core::{FontFormat, FontPin, FontPinOp, FontRepin, FontSource, FontUnpin};
    use fin_core::{StyleAdd, StyleRemove, StyleSet};
    let file = |c: char| FontPin {
        family: "Inter".into(),
        weight: 700,
        italic: false,
        face: 0,
        sha256: std::iter::repeat_n(c, 64).collect(),
        size: 9,
        format: FontFormat::Ttf,
        scripts: vec!["Latn".into()],
        source: FontSource::Catalog {
            entry: "inter".into(),
            style: "bold".into(),
            catalog: "2026.11.1".into(),
        },
    };
    let key = "Inter|700|normal".to_string();
    let add: Op = StyleAdd {
        id: "$st".into(),
        name: "S".into(),
        from: Some("preset:bold".into()),
        set: Default::default(),
        safe_area: None,
        origin: None,
    }
    .into();
    let pin: Op = FontPinOp {
        key: key.clone(),
        pin: file('a'),
        fallback: None,
    }
    .into();
    let styled = apply(p, vec![add.clone()]).project;
    let pinned = apply(p, vec![pin.clone()]).project;
    vec![
        (p.clone(), add, vec![]),
        (
            styled.clone(),
            StyleSet {
                style: "st1".into(),
                path: "color".into(),
                value: None,
            }
            .into(),
            vec![],
        ),
        (
            styled.clone(),
            fin_core::StyleSetSafeArea {
                style: "st1".into(),
                area: None,
            }
            .into(),
            vec![],
        ),
        (
            styled,
            StyleRemove {
                style: "st1".into(),
            }
            .into(),
            vec![],
        ),
        (p.clone(), pin, vec![]),
        (pinned.clone(), FontUnpin::new(key.clone()).into(), vec![]),
        (
            pinned,
            FontRepin {
                key,
                pin: file('b'),
            }
            .into(),
            vec![],
        ),
    ]
}

fn timeline_add() -> Op {
    TimelineAdd {
        id: "$tl".into(),
        name: "B-roll".into(),
        rate: secs(30),
        resolution: fin_core::Resolution {
            width: 1080,
            height: 1920,
        },
    }
    .into()
}

fn track_remove() -> Op {
    TrackRemove {
        track: "t2".into(),
        with_items: true,
    }
    .into()
}

/// The caption edits (plan 4C Task 19) on caption track `t9`: `cap1` "a b" [0, 2) and `cap2`
/// "c" [2, 3).
fn caption_edits(p: &Project) -> Vec<(Project, Op, Vec<&'static str>)> {
    use fin_core::{CaptionBlock, ItemBody, ItemInsert, Word};
    use fin_core::{CaptionMerge, CaptionSetStyle, CaptionSetText, CaptionSetWords, CaptionSplit};
    let mut q = p.clone();
    q.timelines[0]
        .tracks
        .push(fin_core::Track::new("t9", TrackKind::Caption, "C9"));
    let word = |t: &str, s: i64, e: i64| Word {
        text: t.into(),
        start: secs(s),
        end: secs(e),
    };
    let cap = |id: &str, at: i64, words: Vec<Word>| -> Op {
        let duration = words.last().map_or(secs(1), |w| w.end);
        ItemInsert {
            id: id.into(),
            track: "t9".into(),
            at: secs(at),
            duration,
            mode: InsertMode::Overwrite,
            body: ItemBody::Caption {
                block: CaptionBlock {
                    words,
                    style: "preset:bold".into(),
                    overrides: Default::default(),
                    source: None,
                },
            },
        }
        .into()
    };
    let q = apply(
        &q,
        vec![
            cap("$a", 0, vec![word("a", 0, 1), word("b", 1, 2)]),
            cap("$b", 2, vec![word("c", 0, 1)]),
        ],
    )
    .project;
    vec![
        (
            q.clone(),
            CaptionSetText {
                item: "cap1".into(),
                text: "x y".into(),
            }
            .into(),
            vec!["t9"],
        ),
        (
            q.clone(),
            CaptionSetWords {
                item: "cap1".into(),
                words: vec![word("z", 0, 2)],
                source: None,
            }
            .into(),
            vec!["t9"],
        ),
        (
            q.clone(),
            CaptionSplit {
                item: "cap1".into(),
                word: 1,
                id: "$cap".into(),
            }
            .into(),
            vec!["t9"],
        ),
        (
            q.clone(),
            CaptionMerge {
                item: "cap1".into(),
                with: "cap2".into(),
                keep_source: false,
            }
            .into(),
            vec!["t9"],
        ),
        (
            q,
            CaptionSetStyle {
                item: "cap1".into(),
                style: "preset:clean".into(),
                overrides: None,
            }
            .into(),
            vec!["t9"],
        ),
    ]
}
