//! A copy's source-frame read (`history::source_frame`: the places of its index ops,
//! `rebase::places`, and the anchors of its positions, `rebase::anchors`) only reads where the
//! record's ops sat; client policy is judged at the target head (#706). Reading the frame in
//! replay mode (structure only) must then give the places and anchors the copy's own mode
//! gives, apart from refusals: wherever the record's mode accepts its ops, replay accepts them
//! and reads the same values.

use crate::common;

use common::*;
use fin_core::rebase::{anchors::anchors, places::places};
use fin_core::{
    ApplyMode, DeleteMode, EffectAdd, EffectMove, EffectRemove, FontFormat, FontPin, FontPinOp,
    FontSource, FontUnpin, InsertMode, ItemMove, ItemSplit, Op, Project, Resolution, TimelineAdd,
    TimelineRemove, TrackAdd, TrackKind, TrackMove, TrackRemove, Tx, font_key,
};

fn effect(item: &str, id: &str, kind: &str, at: Option<u32>) -> Op {
    EffectAdd {
        item: item.into(),
        id: id.into(),
        kind: kind.into(),
        at,
        params: Default::default(),
    }
    .into()
}

fn mv(item: &str, track: &str, at: i64, mode: InsertMode) -> Op {
    ItemMove {
        item: item.into(),
        track: track.into(),
        at: secs(at),
        mode,
    }
    .into()
}

fn clip_at(id: &str, track: &str, at: i64, mode: InsertMode) -> Op {
    let mut op = insert(id, track, secs(at), "a1", secs(10), secs(2));
    if let Op::ItemInsert(i) = &mut op {
        i.mode = mode;
    }
    op
}

fn track(id: &str, kind: TrackKind, index: Option<u32>) -> Op {
    TrackAdd {
        id: id.into(),
        timeline: "tl1".into(),
        kind,
        index,
        name: None,
    }
    .into()
}

fn track_move(track: &str, index: u32) -> Op {
    TrackMove {
        track: track.into(),
        index,
    }
    .into()
}

/// A catalog pin of `family` at weight 400 (its key [`font_key`]`(family, 400, false)`), into
/// the fallback order at `fallback`.
fn font_pin(family: &str, sha: char, fallback: Option<u32>) -> Op {
    FontPinOp {
        key: font_key(family, 400, false),
        pin: FontPin {
            family: family.into(),
            weight: 400,
            italic: false,
            face: 0,
            sha256: std::iter::repeat_n(sha, 64).collect(),
            size: 1000,
            format: FontFormat::Ttf,
            scripts: vec!["Latn".into()],
            source: FontSource::Catalog {
                entry: "noto".into(),
                style: "regular".into(),
                catalog: "2026.11.1".into(),
            },
        },
        fallback,
    }
    .into()
}

/// Client transactions on [`with_clips`] `[4, 4, 4]` (clips `c1`..`c3` on `t1`), each naming a
/// position or an index after ops that change what it is read against; some are refused.
fn client_txs() -> Vec<Vec<Op>> {
    let with_fx = |at| {
        vec![
            effect("c1", "$a", "blur", None),
            effect("c1", "$b", "colorAdjust", None),
            effect("c1", "$c", "lut", at),
        ]
    };
    vec![
        vec![clip_at("$n", "t1", 4, InsertMode::Ripple)],
        vec![clip_at("$n", "t1", 2, InsertMode::Ripple)],
        vec![clip_at("$n", "t1", 3, InsertMode::Overwrite)],
        vec![clip_at("$n", "t1", 20, InsertMode::Ripple)],
        vec![clip_at("$n", "t2", 0, InsertMode::Ripple)],
        vec![
            clip_at("$n", "t1", 3, InsertMode::Overwrite),
            clip_at("$m", "t1", 5, InsertMode::Ripple),
        ],
        vec![
            ItemSplit {
                item: "c2".into(),
                offset: secs(2),
                id: "$r".into(),
            }
            .into(),
            clip_at("$n", "t1", 6, InsertMode::Ripple),
            mv("$r", "t1", 30, InsertMode::Ripple),
        ],
        vec![delete("c2"), clip_at("$n", "t1", 4, InsertMode::Ripple)],
        vec![
            ItemSplit {
                item: "c1".into(),
                offset: secs(1),
                id: "$r".into(),
            }
            .into(),
            trim("c1", fin_core::Edge::End, r("-1/2")),
            mv("c3", "t1", 1, InsertMode::Overwrite),
        ],
        vec![mv("c1", "t1", 12, InsertMode::Ripple)],
        vec![mv("c3", "t1", 0, InsertMode::Overwrite)],
        vec![mv("c2", "t1", 1, InsertMode::Ripple)],
        vec![
            track("$v", TrackKind::Video, Some(0)),
            clip_at("$n", "$v", 1, InsertMode::Ripple),
            mv("c2", "$v", 0, InsertMode::Ripple),
        ],
        vec![
            track("$v", TrackKind::Video, Some(1)),
            track("$w", TrackKind::Audio, None),
            track("$x", TrackKind::Video, Some(0)),
        ],
        with_fx(Some(0)),
        with_fx(Some(1)),
        with_fx(Some(9)),
        vec![
            effect("c1", "$a", "blur", None),
            effect("c1", "$b", "colorAdjust", Some(0)),
            EffectMove {
                item: "c1".into(),
                effect: "$a".into(),
                to: 0,
            }
            .into(),
            mv("c1", "t1", 13, InsertMode::Ripple),
        ],
        vec![generator_insert(
            "$g",
            "t1",
            secs(4),
            secs(4),
            InsertMode::Ripple,
        )],
        vec![
            effect("c2", "$a", "blur", None),
            effect("c2", "$p", "@acme/fx:glow", Some(0)),
        ],
        vec![
            track("$v", TrackKind::Video, Some(0)),
            track_move("t2", 0),
            track_move("$v", 2),
        ],
        vec![track_move("t1", 5)],
        vec![
            font_pin("Noto Sans", 'a', Some(0)),
            font_pin("Noto Serif", 'b', Some(0)),
            font_pin("Noto Mono", 'c', Some(1)),
        ],
        vec![font_pin("Noto Sans", 'a', Some(3))],
    ]
}

/// Edits on `frame` after `setup` whose inverses restore a member at an index: a track (with
/// its items), a timeline, an effect, a pin into the fallback order.
fn restoring_edits(frame: &Project) -> Vec<(Project, Vec<Op>)> {
    let timeline = TimelineAdd {
        id: "$tl".into(),
        name: "B".into(),
        rate: secs(30),
        resolution: Resolution {
            width: 1920,
            height: 1080,
        },
    };
    let with = |setup: Vec<Op>| apply(frame, setup);
    let tracks = with(vec![
        track("$v", TrackKind::Video, Some(0)),
        clip_at("$n", "$v", 1, InsertMode::Ripple),
    ]);
    let timelines = with(vec![timeline.into()]);
    let effects = with(vec![
        effect("c1", "$a", "blur", None),
        effect("c1", "$b", "colorAdjust", None),
        effect("c1", "$c", "lut", None),
    ]);
    let fonts = with(vec![
        font_pin("Noto Sans", 'a', Some(0)),
        font_pin("Noto Serif", 'b', Some(1)),
        font_pin("Noto Mono", 'c', Some(2)),
    ]);
    vec![
        (
            tracks.project.clone(),
            vec![
                TrackRemove {
                    track: tracks.bindings["$v"].clone(),
                    with_items: true,
                }
                .into(),
            ],
        ),
        (
            timelines.project.clone(),
            vec![
                TimelineRemove {
                    timeline: timelines.bindings["$tl"].clone(),
                }
                .into(),
            ],
        ),
        (
            effects.project.clone(),
            vec![
                EffectRemove {
                    item: "c1".into(),
                    effect: effects.bindings["$b"].clone(),
                }
                .into(),
                EffectRemove {
                    item: "c1".into(),
                    effect: effects.bindings["$a"].clone(),
                }
                .into(),
            ],
        ),
        (
            fonts.project,
            vec![
                FontUnpin::new(font_key("Noto Serif", 400, false)).into(),
                FontUnpin::new(font_key("Noto Sans", 400, false)).into(),
            ],
        ),
    ]
}

/// Internal transactions (the inverses an undo or a revert copies): the inverse of each
/// client edit that names a position or an index, run on that edit's result.
fn internal_txs(frame: &Project) -> Vec<(Project, Vec<Op>)> {
    let edits = vec![
        vec![delete("c2")],
        vec![
            fin_core::ItemDelete {
                item: "c2".into(),
                mode: DeleteMode::Lift,
            }
            .into(),
        ],
        vec![mv("c1", "t1", 12, InsertMode::Ripple)],
        vec![mv("c3", "t1", 0, InsertMode::Overwrite)],
        vec![clip_at("$n", "t1", 3, InsertMode::Overwrite)],
        vec![
            delete("c1"),
            delete("c3"),
            clip_at("$n", "t1", 4, InsertMode::Ripple),
        ],
        effects_and_a_delete(),
    ];
    edits
        .into_iter()
        .map(|ops| (frame.clone(), ops))
        .chain(restoring_edits(frame))
        .map(|(base, ops)| {
            let a = apply(&base, ops);
            (a.project, a.inverse)
        })
        .collect()
}

fn effects_and_a_delete() -> Vec<Op> {
    vec![
        effect("c1", "$a", "blur", None),
        effect("c1", "$b", "colorAdjust", Some(0)),
        delete("c2"),
    ]
}

type Read = (
    Vec<Option<fin_core::rebase::places::Slot>>,
    fin_core::rebase::anchors::Anchors,
);

fn read(frame: &Project, ops: &[Op], mode: ApplyMode) -> Result<Read, fin_core::CoreError> {
    let t: Tx = tx(ops.to_vec());
    Ok((places(frame, &t, mode)?, anchors(frame, &t, mode)?))
}

/// Replay reads what `mode` reads wherever `mode` accepts the ops; whether `mode` refused.
fn same_unless_refused(frame: &Project, ops: &[Op], mode: ApplyMode) -> bool {
    let replay = read(frame, ops, ApplyMode::Replay);
    match read(frame, ops, mode) {
        Ok(want) => {
            let got = replay.unwrap_or_else(|e| panic!("{mode:?} accepts {ops:?}; replay: {e:?}"));
            assert_eq!(got, want, "{mode:?}: {ops:?}");
            false
        }
        Err(_) => true,
    }
}

#[test]
fn places_and_anchors_read_in_replay_are_the_client_s() {
    let frame = with_clips(&[4, 4, 4]);
    let (mut read_some, mut refused, mut accepted) = (false, 0, 0);
    for ops in client_txs() {
        for mode in [ApplyMode::Client, ApplyMode::ClientSchema8] {
            if same_unless_refused(&frame, &ops, mode) {
                refused += 1;
            } else {
                accepted += 1;
                let (p, a) = read(&frame, &ops, mode).unwrap();
                read_some |=
                    p.iter().any(Option::is_some) || a.iter().flatten().any(Option::is_some);
            }
        }
    }
    assert!(read_some, "some transaction reads a place or an anchor");
    assert!(
        accepted >= 2 * 17,
        "{accepted} accepted: a fixture is refused"
    );
    assert!(refused > 0, "the refusals (policy, notYet) are set aside");
}

#[test]
fn places_and_anchors_read_in_replay_are_an_inverse_s() {
    let frame = with_clips(&[4, 4, 4]);
    let mut accepted = 0;
    for (p, ops) in internal_txs(&frame) {
        if !same_unless_refused(&p, &ops, ApplyMode::Internal) {
            accepted += 1;
        }
    }
    assert_eq!(
        accepted,
        internal_txs(&frame).len(),
        "every inverse applies"
    );
    // The index restores the inverses cover (#706 review).
    let names: Vec<&str> = internal_txs(&frame)
        .iter()
        .flat_map(|(_, ops)| ops.iter())
        .filter(|op| !matches!(op, Op::FontPin(p) if p.fallback.is_none()))
        .map(Op::name)
        .collect();
    for want in [
        "track.restore",
        "timeline.restore",
        "effect.restore",
        "font.pin",
    ] {
        assert!(names.contains(&want), "{want} in {names:?}");
    }
}

/// What the switch to replay changes: a refusal for want of a spec (a generator insert, a pack
/// effect at an index) is no longer raised in the source frame; the head re-run judges it.
#[test]
fn a_not_yet_refusal_is_not_raised_by_a_replay_read() {
    let frame = with_clips(&[4, 4, 4]);
    for ops in [
        vec![generator_insert(
            "$g",
            "t1",
            secs(4),
            secs(4),
            InsertMode::Ripple,
        )],
        vec![effect("c1", "$p", "@acme/fx:glow", Some(0))],
    ] {
        let e = read(&frame, &ops, ApplyMode::Client).unwrap_err();
        assert_eq!(e.details["reason"], serde_json::json!("notYet"), "{e:?}");
        read(&frame, &ops, ApplyMode::Replay).unwrap_or_else(|e| panic!("{ops:?}: {e:?}"));
    }
}
