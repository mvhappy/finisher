//! Where a generator item goes (arch D47, #314; plan arch-vocabularies Task 3 review). The
//! track kind an item fits is client policy, not structure: replay takes a generator on an
//! audio or caption track as written (a later schema may allow audio generators), and so do
//! internal applies (an undo of a removal of one replayed there), while a client is refused
//! (`TRACK_KIND_MISMATCH {reason: notYet}`). A client may not send the restores that bring a
//! generator back (`INVALID_OP`: they are internal), and nothing changes.

use crate::common;

use common::*;
use fin_core::{
    ApplyMode, CoreError, DeleteMode, InsertMode, ItemMove, ItemRemove, MemIds, Op, Project,
    Resolution, TimelineAdd, TimelineRemove, TrackAdd, TrackKind, TrackRemove, apply_tx_mode,
};

fn run(p: &Project, ops: Vec<Op>, mode: ApplyMode) -> Result<fin_core::Applied, CoreError> {
    apply_tx_mode(p, &tx(ops), &mut MemIds::after(p), mode)
}

/// [`with_clips`] plus a caption track `t3`.
fn with_tracks() -> Project {
    let add: Op = TrackAdd {
        id: "$c".into(),
        timeline: "tl1".into(),
        kind: TrackKind::Caption,
        index: None,
        name: None,
    }
    .into();
    let p = apply(&with_clips(&[4]), vec![add]).project;
    assert_eq!(p.timelines[0].tracks[2].id, "t3");
    p
}

#[test]
fn a_generator_on_a_non_video_track_replays_and_is_refused_from_clients() {
    let p = with_tracks();
    for track in ["t2", "t3"] {
        let g = generator_insert("$g", track, secs(0), secs(2), InsertMode::Ripple);
        let a = run(&p, vec![g.clone()], ApplyMode::Replay)
            .unwrap_or_else(|e| panic!("{track}: {e:?}"));
        let t = a.project.timelines[0]
            .tracks
            .iter()
            .find(|t| t.id == track)
            .unwrap();
        assert_eq!(t.items.len(), 1, "{track}: replayed as written");
        let i = run(&p, vec![g], ApplyMode::Internal).unwrap_or_else(|e| panic!("{track}: {e:?}"));
        assert_eq!(
            i.project, a.project,
            "{track}: an internal apply takes it too"
        );
    }
    // A client move of a generator onto an audio track is refused the same way.
    let g = generator_insert("$g", "t1", secs(4), secs(2), InsertMode::Ripple);
    let p = apply_inside(&p, vec![g]).project;
    let mv: Op = ItemMove {
        item: "gen1".into(),
        track: "t2".into(),
        at: secs(10),
        mode: InsertMode::Ripple,
    }
    .into();
    let e = try_apply(&p, vec![mv.clone()]).unwrap_err();
    assert_eq!(
        (e.code.as_str(), &e.details["reason"]),
        ("TRACK_KIND_MISMATCH", &serde_json::json!("notYet")),
        "{e:?}"
    );
    run(&p, vec![mv], ApplyMode::Internal).unwrap();
}

#[test]
fn a_replayed_audio_generator_is_removed_and_the_removal_undone() {
    let p = with_tracks();
    let g = generator_insert("$g", "t2", secs(0), secs(2), InsertMode::Ripple);
    let p = run(&p, vec![g], ApplyMode::Replay).unwrap().project;
    let id = p.timelines[0].tracks[1].items[0].id.clone();
    for mode in [DeleteMode::Lift, DeleteMode::Ripple] {
        let rm: Op = ItemRemove {
            id: id.clone(),
            mode,
        }
        .into();
        let gone =
            run(&p, vec![rm], ApplyMode::Internal).unwrap_or_else(|e| panic!("{mode:?}: {e:?}"));
        assert!(gone.project.timelines[0].tracks[1].items.is_empty());
        assert_eq!(undo(&gone), p, "{mode:?}");
        let del: Op = fin_core::ItemDelete {
            item: id.clone(),
            mode,
        }
        .into();
        let gone = try_apply(&p, vec![del]).unwrap_or_else(|e| panic!("{mode:?}: {e:?}"));
        assert_eq!(undo(&gone), p, "{mode:?}");
    }
}

#[test]
fn a_client_restore_of_a_generator_is_refused() {
    // Timeline `tl2` with a video track holding one generator.
    let setup: Vec<Op> = vec![
        TimelineAdd {
            id: "$tl".into(),
            name: "B".into(),
            rate: secs(30),
            resolution: Resolution {
                width: 1920,
                height: 1080,
            },
        }
        .into(),
        TrackAdd {
            id: "$v".into(),
            timeline: "$tl".into(),
            kind: TrackKind::Video,
            index: None,
            name: None,
        }
        .into(),
        generator_insert("$g", "$v", secs(0), secs(2), InsertMode::Ripple),
    ];
    let a = apply_inside(&with_clips(&[4]), setup);
    let p = a.project;
    let (tl, track, item) = (
        a.bindings["$tl"].clone(),
        a.bindings["$v"].clone(),
        a.bindings["$g"].clone(),
    );
    let removals: [Op; 3] = [
        ItemRemove {
            id: item,
            mode: DeleteMode::Lift,
        }
        .into(),
        TrackRemove {
            track,
            with_items: true,
        }
        .into(),
        TimelineRemove { timeline: tl }.into(),
    ];
    for rm in removals {
        let gone = apply_inside(&p, vec![rm.clone()]);
        let restore = gone.inverse.clone();
        let name = restore[0].name();
        let e = try_apply(&gone.project, restore.clone()).unwrap_err();
        assert_eq!(e.code, "INVALID_OP", "{name}: {e:?}");
        // The same restore as an inverse brings the generator back.
        assert_eq!(undo(&gone), p, "{name}");
    }
}
