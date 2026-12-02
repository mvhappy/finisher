//! `AudioItem.preRoll` (readiness audit RENDER-3, owner decision D6): an item the range clips
//! carries its origin, the source time there and where its effects and stretch start, about
//! 500 ms before the range on a 512-sample grid from the origin; an item it does not clip has
//! none.

use crate::eval_common;

use eval_common::*;
use fin_core::eval::{
    AudioItem, PRE_ROLL_GRID_SAMPLES, PRE_ROLL_SAMPLES, PreRoll, eval_audio, pre_roll_from,
};
use fin_core::{Curve, Item, ItemBody, Project, Rational, TrackKind};

fn items(p: &Project, from: &str, to: &str) -> Vec<AudioItem> {
    eval_audio(p, "tl1", r(from), r(to)).unwrap().items
}

fn audio(items: Vec<Item>) -> Project {
    project_with(vec![timeline(
        "tl1",
        vec![track("t1", TrackKind::Audio, items)],
    )])
}

fn pre(origin: &str, source_origin: &str, from: &str) -> Option<PreRoll> {
    Some(PreRoll {
        origin: r(origin),
        source_origin: r(source_origin),
        from: r(from),
    })
}

#[test]
fn constants_are_d6() {
    assert_eq!(PRE_ROLL_SAMPLES, 24_000);
    assert_eq!(PRE_ROLL_GRID_SAMPLES, 512);
}

/// A range that does not clip the item's start plans it as before: no `preRoll` key.
#[test]
fn unclipped_items_have_none() {
    let p = audio(vec![clip("c1", secs(2), secs(5), secs(4))]);
    for (from, to) in [("0", "8"), ("2", "3"), ("1", "5")] {
        let it = &items(&p, from, to)[0];
        assert_eq!(it.pre_roll, None, "[{from}, {to})");
        let json = serde_json::to_value(it).unwrap();
        assert!(json.get("preRoll").is_none());
    }
}

/// Clipped within 500 ms (and one grain) of its start, the pre-roll starts at the origin.
#[test]
fn near_the_origin_the_pre_roll_starts_there() {
    let p = audio(vec![clip("c1", secs(2), secs(5), secs(4))]);
    for from in ["21/10", "5/2", "251/100"] {
        let it = &items(&p, from, "6")[0];
        assert_eq!(it.pre_roll, pre("2", "5", "2"), "from {from}");
        assert_eq!(it.source_from, r(from).checked_add(secs(3)).unwrap());
    }
}

/// Further in, the latest grid point (`origin + k × 512/48000`) at least 500 ms before.
#[test]
fn far_from_the_origin_it_starts_on_the_grid() {
    let p = audio(vec![clip("c1", secs(2), secs(5), secs(20))]);
    let grid = Rational::new(512, 48_000).unwrap();
    let half = Rational::new(1, 2).unwrap();
    for from in ["3", "1001/300", "13/2", "29/2", "564/125"] {
        let it = &items(&p, from, "22")[0];
        let p = it.pre_roll.clone().expect("a pre-roll");
        assert_eq!((p.origin, p.source_origin), (secs(2), secs(5)));
        let lead = r(from).checked_sub(p.from).unwrap();
        assert!(
            lead >= half && lead < half.checked_add(grid).unwrap(),
            "from {from}: {lead}"
        );
        let k = p
            .from
            .checked_sub(secs(2))
            .unwrap()
            .checked_div(grid)
            .unwrap();
        assert_eq!(k.den(), 1, "from {from}: not on the grid");
        // Its effects are planned from there; gain and pan keep the item's whole pieces
        // (audit RENDER-9).
        assert_eq!(
            (it.from, it.gain[0].from, it.pan[0].from),
            (r(from), secs(2), secs(2))
        );
    }
    // From 6.5 s the pre-roll starts 4 s past the origin, exactly 375 grains: at 6 s.
    assert_eq!(items(&p, "13/2", "22")[0].pre_roll, pre("2", "5", "6"));
}

/// The source origin follows the speed.
#[test]
fn source_origin_at_speed() {
    let p = audio(vec![with_speed(
        clip("c1", secs(1), secs(2), secs(10)),
        r("3/2"),
    )]);
    let it = &items(&p, "4", "6")[0];
    let p = it.pre_roll.clone().unwrap();
    assert_eq!((p.origin, p.source_origin), (secs(1), secs(2)));
    // sourceFrom is still the range's: 2 + 3 × 3/2.
    assert_eq!(it.source_from, r("13/2"));
}

/// A crossfade's B side starts half the window early: that is its origin, reading its handle.
#[test]
fn crossfade_origin_is_the_extent_start() {
    let mut t = track(
        "t1",
        TrackKind::Audio,
        vec![
            clip("c1", secs(0), secs(0), secs(4)),
            clip("c2", secs(4), secs(10), secs(4)),
        ],
    );
    t.transitions
        .push(crossfade("tr1", "c1", "c2", secs(2), Curve::Linear));
    let p = project_with(vec![timeline("tl1", vec![t])]);
    let b = items(&p, "7/2", "8")
        .into_iter()
        .find(|i| i.item == "c2")
        .unwrap();
    assert_eq!(b.pre_roll, pre("3", "9", "3"));
    // A range from inside A clips A, not B (B starts at 3 s).
    let both = items(&p, "1", "4");
    assert!(
        both.iter()
            .find(|i| i.item == "c1")
            .unwrap()
            .pre_roll
            .is_some()
    );
    assert_eq!(both.iter().find(|i| i.item == "c2").unwrap().pre_roll, None);
}

fn nested(id: &str, start: Rational, duration: Rational, tl: &str, source_in: Rational) -> Item {
    let body = ItemBody::Nested {
        timeline: tl.into(),
        source_in,
    };
    Item::new(id, start, duration, body)
}

/// A nested item at 10 s showing its timeline from 1 s (outer = inner + 9), whose clip starts
/// at inner 0 (sourceIn 4): the full evaluation starts the clip where the nested item does,
/// 10 s outer (source 5), so that is the origin; the range never moves it.
#[test]
fn nested_origin_is_where_the_nested_item_clips() {
    let inner = timeline(
        "tl2",
        vec![track(
            "t9",
            TrackKind::Audio,
            vec![clip("c9", secs(0), secs(4), secs(20))],
        )],
    );
    let outer = timeline(
        "tl1",
        vec![track(
            "t1",
            TrackKind::Audio,
            vec![nested("n1", secs(10), secs(10), "tl2", secs(1))],
        )],
    );
    let p = project_with(vec![outer, inner]);
    // The whole timeline, or a range from the nested item's start: nothing clipped by it.
    for from in ["0", "10"] {
        assert_eq!(items(&p, from, "20")[0].pre_roll, None, "from {from}");
    }
    let it = &items(&p, "41/4", "20")[0];
    assert_eq!(it.via, ["n1"]);
    assert_eq!(it.pre_roll, pre("10", "5", "10"));
    let far = items(&p, "15", "20")[0].pre_roll.clone().unwrap();
    assert_eq!((far.origin, far.source_origin), (secs(10), secs(5)));
    assert!(far.from > secs(14) && far.from <= r("29/2"));
}

/// A seek (`PreRoll::at_seek` on the full plan's item) clips with the pre-roll a range from
/// there plans: for a plain clip, both sides of a crossfade and a nested item's clip.
#[test]
fn a_seek_clips_as_a_range_does() {
    let mut t = track(
        "t1",
        TrackKind::Audio,
        vec![
            clip("c1", secs(0), secs(0), secs(4)),
            clip("c2", secs(4), secs(10), secs(4)),
        ],
    );
    t.transitions
        .push(crossfade("tr1", "c1", "c2", secs(2), Curve::Linear));
    let inner = timeline(
        "tl2",
        vec![track(
            "t9",
            TrackKind::Audio,
            vec![clip("c9", secs(0), secs(4), secs(20))],
        )],
    );
    let n1 = nested("n1", secs(10), secs(6), "tl2", secs(1));
    let outer = timeline("tl1", vec![t, track("t2", TrackKind::Audio, vec![n1])]);
    let p = project_with(vec![outer, inner]);
    let full = items(&p, "0", "16");
    for at in ["1/3", "1", "5/2", "7/2", "4", "6", "41/4", "11", "15"] {
        for it in items(&p, at, "16") {
            let whole = full
                .iter()
                .find(|f| f.item == it.item && f.via == it.via)
                .unwrap();
            let seek = PreRoll::at_seek(whole, r(at).max(whole.from)).unwrap();
            assert_eq!(seek, it.pre_roll, "{} from {at}", it.item);
        }
    }
}

#[test]
fn the_pre_roll_start_is_on_the_grid_or_the_origin() {
    let grid = Rational::new(PRE_ROLL_GRID_SAMPLES, 48_000).unwrap();
    assert_eq!(pre_roll_from(secs(2), r("5/2")).unwrap(), secs(2));
    assert_eq!(pre_roll_from(secs(2), r("13/2")).unwrap(), secs(6));
    // One grain past the reach steps once.
    let one = secs(2).checked_add(grid).unwrap();
    let from = one.checked_add(r("1/2")).unwrap();
    assert_eq!(pre_roll_from(secs(2), from).unwrap(), one);
}
