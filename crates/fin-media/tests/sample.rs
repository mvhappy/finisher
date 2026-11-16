//! The nearest-frame rule (spec §10.2), `decode_start`, the untagged colour rule and display
//! sizes.

use fin_core::Rational;
use fin_media::{
    ChromaSiting, ColourTags, FrameEntry, Matrix, Primaries, Rotation, SampleTable, Size,
    SyncPoint, Transfer, decode_start, display_size, frame_at, frame_pair_at,
};
use proptest::prelude::*;

fn r(n: i64, d: i64) -> Rational {
    Rational::new(n, d).unwrap()
}

fn add(a: Rational, b: Rational) -> Rational {
    a.checked_add(b).unwrap()
}

fn sub(a: Rational, b: Rational) -> Rational {
    a.checked_sub(b).unwrap()
}

fn entry(pts: i64, duration: u32, decode_index: u32, keyframe: bool) -> FrameEntry {
    FrameEntry {
        pts,
        ct: pts,
        duration,
        keyframe,
        decode_index,
        offset: 0,
        size: 1,
    }
}

/// `n` frames of `duration` ticks from `start`, all keyframes.
fn cfr(timescale: u32, duration: u32, n: usize, start: i64) -> SampleTable {
    let frames = (0..n)
        .map(|i| entry(start + i as i64 * duration as i64, duration, i as u32, true))
        .collect();
    SampleTable::new(timescale, frames).unwrap()
}

fn table_from_durations(timescale: u32, start: i64, durations: &[u32]) -> SampleTable {
    let mut pts = start;
    let frames = durations
        .iter()
        .enumerate()
        .map(|(i, &d)| {
            let e = entry(pts, d, i as u32, i % 5 == 0);
            pts += d as i64;
            e
        })
        .collect();
    SampleTable::new(timescale, frames).unwrap()
}

/// The reference: the frame whose pts is nearest to `s`, the earlier on a tie.
fn linear_nearest(t: &SampleTable, s: Rational) -> usize {
    let mut best = 0;
    let mut best_d: Option<Rational> = None;
    for i in 0..t.len() {
        let d = sub(s, t.pts_seconds(i));
        let d = if d.is_negative() {
            d.checked_neg().unwrap()
        } else {
            d
        };
        if best_d.is_none_or(|b| d < b) {
            best = i;
            best_d = Some(d);
        }
    }
    best
}

fn midpoint(t: &SampleTable, i: usize) -> Rational {
    let f = t.frames();
    r(f[i].pts + f[i + 1].pts, 2 * t.timescale() as i64)
}

#[test]
fn cfr_rates_exact_midpoint_and_one_tick_either_side() {
    // (timescale, frame duration): 24, 25, 30000/1001 and 60 fps.
    for (ts, dur) in [
        (12_288u32, 512u32),
        (25_000, 1_000),
        (30_000, 1_001),
        (6_000, 100),
    ] {
        let t = cfr(ts, dur, 50, 0);
        let tick = r(1, ts as i64);
        for i in 0..49 {
            assert_eq!(
                frame_at(&t, t.pts_seconds(i)).index,
                i,
                "on pts {i} at {ts}"
            );
            let m = midpoint(&t, i);
            assert_eq!(
                frame_at(&t, m).index,
                i,
                "midpoint {i} at {ts} goes to the earlier"
            );
            assert_eq!(
                frame_at(&t, add(m, tick)).index,
                i + 1,
                "one tick after {i} at {ts}"
            );
            assert_eq!(
                frame_at(&t, sub(m, tick)).index,
                i,
                "one tick before {i} at {ts}"
            );
            assert_eq!(frame_at(&t, m).index, linear_nearest(&t, m));
        }
    }
}

#[test]
fn cfr_is_the_last_frame_with_pts_before_s_plus_half_a_frame() {
    let t = cfr(30_000, 1_001, 40, 0);
    let d = r(1_001, 30_000);
    for k in 0..400 {
        let s = r(k, 300);
        let want = (0..t.len())
            .rev()
            .find(|&i| t.pts_seconds(i) < add(s, r(d.num(), 2 * d.den())))
            .unwrap_or(0);
        assert_eq!(frame_at(&t, s).index, want, "s = {s}");
    }
}

#[test]
fn half_speed_shows_every_frame_twice() {
    let t = cfr(24, 1, 30, 0);
    let got: Vec<usize> = (0..40).map(|k| frame_at(&t, r(k, 48)).index).collect();
    let want: Vec<usize> = (0..40).map(|k| (k / 2) as usize).collect();
    assert_eq!(got, want);
}

#[test]
fn vfr_with_random_durations_matches_the_linear_scan() {
    let mut x: u64 = 0x2545_F491_4F6C_DD1D;
    let durations: Vec<u32> = (0..200)
        .map(|_| {
            x ^= x << 13;
            x ^= x >> 7;
            x ^= x << 17;
            1 + (x % 97) as u32
        })
        .collect();
    let t = table_from_durations(90_000, 0, &durations);
    for k in -20..(t.end_ticks() + 20) {
        let s = r(k, 90_000);
        assert_eq!(frame_at(&t, s).index, linear_nearest(&t, s), "tick {k}");
    }
}

#[test]
fn a_negative_first_pts_and_out_of_range() {
    // An edit list moved the first frame to −2 ticks.
    let t = cfr(1_000, 40, 10, -2);
    assert_eq!(frame_at(&t, r(0, 1)).index, 0);
    assert!(!frame_at(&t, r(0, 1)).out_of_range);
    let before = frame_at(&t, r(-3, 1_000));
    assert_eq!((before.index, before.out_of_range), (0, true));
    let first = frame_at(&t, r(-2, 1_000));
    assert_eq!((first.index, first.out_of_range), (0, false));
    // The last frame ends at −2 + 400 = 398 ticks.
    let last = frame_at(&t, r(397, 1_000));
    assert_eq!((last.index, last.out_of_range), (9, false));
    let end = frame_at(&t, r(398, 1_000));
    assert_eq!((end.index, end.out_of_range), (9, true));
    let far = frame_at(&t, r(1_000_000, 1));
    assert_eq!((far.index, far.out_of_range), (9, true));
    let far_before = frame_at(&t, r(-1_000_000, 1));
    assert_eq!((far_before.index, far_before.out_of_range), (0, true));
}

#[test]
fn construction_refuses_duplicates_and_sorts() {
    let dup = SampleTable::new(1_000, vec![entry(0, 40, 0, true), entry(0, 40, 1, false)]);
    assert_eq!(dup.unwrap_err().code, "MEDIA_CORRUPT");
    // An edit list that repeats media presents one sample twice.
    let twice = SampleTable::new(1_000, vec![entry(0, 40, 0, true), entry(40, 40, 0, true)]);
    assert_eq!(twice.unwrap().len(), 2);
    assert_eq!(
        SampleTable::new(1_000, vec![]).unwrap_err().code,
        "MEDIA_CORRUPT"
    );
    assert_eq!(
        SampleTable::new(0, vec![entry(0, 1, 0, true)])
            .unwrap_err()
            .code,
        "MEDIA_CORRUPT"
    );
    // B-frame order in decode order: I0 P3 B1 B2 → sorted by pts.
    let t = SampleTable::new(
        1,
        vec![
            entry(0, 1, 0, true),
            entry(3, 1, 1, false),
            entry(1, 1, 2, false),
            entry(2, 1, 3, false),
        ],
    )
    .unwrap();
    let pts: Vec<i64> = t.frames().iter().map(|f| f.pts).collect();
    assert_eq!(pts, [0, 1, 2, 3]);
    assert_eq!(frame_at(&t, r(3, 2)).index, 1);
}

#[test]
fn decode_start_with_closed_and_open_gops() {
    // Closed GOPs of 4: I P P P | I P P P (decode order = presentation order).
    let closed = SampleTable::new(
        1,
        (0..8).map(|i| entry(i, 1, i as u32, i % 4 == 0)).collect(),
    )
    .unwrap();
    let starts: Vec<usize> = (0..8).map(|i| decode_start(&closed, i)).collect();
    assert_eq!(starts, [0, 0, 0, 0, 4, 4, 4, 4]);

    // Open GOP: decode order I0(pts 0) P(3) B(1) B(2) I(6) B(4) B(5) P(9) B(7) B(8): the B
    // frames at pts 4 and 5 follow I(6) in decode order but precede it on screen, so they
    // need the previous GOP.
    let order = [
        (0, true),
        (3, false),
        (1, false),
        (2, false),
        (6, true),
        (4, false),
        (5, false),
        (9, false),
        (7, false),
        (8, false),
    ];
    let open = SampleTable::new(
        1,
        order
            .iter()
            .enumerate()
            .map(|(d, &(pts, key))| entry(pts, 1, d as u32, key))
            .collect(),
    )
    .unwrap();
    let starts: Vec<usize> = (0..10).map(|i| decode_start(&open, i)).collect();
    // Presented frames by pts 0..9: decode indices 0 2 3 1 5 6 4 8 9 7.
    assert_eq!(starts, [0, 0, 0, 0, 0, 0, 4, 4, 4, 4]);

    // An edit list dropped the keyframe at decode index 0: the first presented frame still
    // decodes from it.
    let edited = SampleTable::with_sync(
        1,
        vec![entry(0, 1, 1, false), entry(1, 1, 2, false)],
        vec![SyncPoint {
            decode_index: 0,
            ct: -1,
        }],
    )
    .unwrap();
    assert_eq!(decode_start(&edited, 0), 0);
    assert_eq!(decode_start(&edited, 1), 0);
}

/// An edit list that presents the media twice (the second time 7 ticks later): a leading
/// picture of the open GOP in the second edit still decodes from the previous GOP, because
/// `decode_start` compares media composition times, not presentation times.
#[test]
fn decode_start_with_repeated_media_and_an_open_gop() {
    // Decode order: I(ct 0) P(3) B(1) B(2) I(6) B(4) B(5).
    let order = [
        (0i64, true),
        (3, false),
        (1, false),
        (2, false),
        (6, true),
        (4, false),
        (5, false),
    ];
    let mut frames = Vec::new();
    for (d, &(ct, key)) in order.iter().enumerate() {
        for shift in [0, 7] {
            frames.push(FrameEntry {
                pts: ct + shift,
                ct,
                ..entry(0, 1, d as u32, key)
            });
        }
    }
    let sync = vec![
        SyncPoint {
            decode_index: 0,
            ct: 0,
        },
        SyncPoint {
            decode_index: 4,
            ct: 6,
        },
    ];
    let t = SampleTable::with_sync(1, frames, sync).unwrap();
    let at = |pts: i64| t.frames().iter().position(|f| f.pts == pts).unwrap();
    // B(ct 4) is a leading picture of the second GOP, in both edits.
    assert_eq!(decode_start(&t, at(4)), 0);
    assert_eq!(
        decode_start(&t, at(11)),
        0,
        "the repeated leading picture needs GOP 0 too"
    );
    assert_eq!(decode_start(&t, at(13)), 4, "I(ct 6) in the second edit");
    assert_eq!(decode_start(&t, at(8)), 0, "B(ct 1) in the second edit");
}

#[test]
fn a_frame_whose_end_overflows_is_refused() {
    let e = SampleTable::new(1, vec![entry(i64::MAX - 1, 5, 0, true)]).unwrap_err();
    assert_eq!(e.code, "MEDIA_CORRUPT");
}

#[test]
fn untagged_colour_follows_the_height_rule() {
    let sd = ColourTags::default().resolve_defaults(576);
    assert_eq!(
        (sd.primaries, sd.matrix, sd.transfer, sd.siting),
        (
            Primaries::Bt601_625,
            Matrix::Bt601,
            Transfer::Bt709,
            ChromaSiting::Left
        )
    );
    assert_eq!(
        ColourTags::default().resolve_defaults(480).primaries,
        Primaries::Bt601_525
    );
    let hd = ColourTags::default().resolve_defaults(720);
    assert_eq!((hd.primaries, hd.matrix), (Primaries::Bt709, Matrix::Bt709));
    // Known fields stay.
    let tagged = ColourTags {
        primaries: Primaries::Bt2020,
        transfer: Transfer::Hlg,
        ..ColourTags::default()
    };
    let got = tagged.resolve_defaults(480);
    assert_eq!(
        (got.primaries, got.transfer, got.matrix),
        (Primaries::Bt2020, Transfer::Hlg, Matrix::Bt601)
    );
    // CICP round trip.
    for code in [1u16, 5, 6, 9, 12] {
        assert_eq!(Primaries::from_cicp(code).cicp(), code);
    }
    assert_eq!(
        ColourTags::from_cicp(9, 18, 9, true).to_cicp(),
        (9, 18, 9, true)
    );
}

#[test]
fn display_size_for_each_rotation_and_a_4_3_pixel_aspect() {
    let coded = Size::new(1920, 1080);
    let square = r(1, 1);
    assert_eq!(
        display_size(coded, Rotation::R0, square),
        Size::new(1920, 1080)
    );
    assert_eq!(
        display_size(coded, Rotation::R90, square),
        Size::new(1080, 1920)
    );
    assert_eq!(
        display_size(coded, Rotation::R180, square),
        Size::new(1920, 1080)
    );
    assert_eq!(
        display_size(coded, Rotation::R270, square),
        Size::new(1080, 1920)
    );
    // 1440×1080 anamorphic at 4:3 → 1920 wide; rotated, the scaled width becomes the height.
    let hdv = Size::new(1440, 1080);
    assert_eq!(
        display_size(hdv, Rotation::R0, r(4, 3)),
        Size::new(1920, 1080)
    );
    assert_eq!(
        display_size(hdv, Rotation::R90, r(4, 3)),
        Size::new(1080, 1920)
    );
    // DV NTSC 720×480 at 10:11 → 654.5 → nearest even 654; odd results round to even.
    assert_eq!(
        display_size(Size::new(720, 480), Rotation::R0, r(10, 11)).width,
        654
    );
    assert_eq!(
        display_size(Size::new(3, 2), Rotation::R0, r(1, 1)).width,
        3
    );
    assert_eq!(
        display_size(Size::new(3, 2), Rotation::R0, r(5, 4)).width,
        4
    );
    // Serialised as degrees.
    assert_eq!(serde_json::to_string(&Rotation::R270).unwrap(), "270");
    assert!(serde_json::from_str::<Rotation>("45").is_err());
}

/// The pair's frames and weight as `(a, b, w)`.
fn pair(t: &SampleTable, s: Rational) -> (usize, usize, Rational) {
    let p = frame_pair_at(t, s, None);
    (p.a, p.b, p.w)
}

/// A 24 fps source on a 30 fps timeline (6D Decision 26): the source time of timeline frame
/// `k` is `k/30`; `a` is the last frame at or before it, `b` the next, and `w` the exact
/// fraction of the way from `a` to `b`: 0, 4/5, 3/5, 2/5, 1/5, then 0 again on frame 4.
#[test]
fn pair_weights_exact() {
    let t = cfr(24, 1, 100, 0);
    let got: Vec<_> = (0..6).map(|k| pair(&t, r(k, 30))).collect();
    let want = vec![
        (0, 0, r(0, 1)),
        (0, 1, r(4, 5)),
        (1, 2, r(3, 5)),
        (2, 3, r(2, 5)),
        (3, 4, r(1, 5)),
        (4, 4, r(0, 1)),
    ];
    assert_eq!(got, want);
    // The same on a 90 kHz timescale (a 24 fps track of 3,750-tick frames).
    let t = cfr(90_000, 3_750, 100, 0);
    assert_eq!(pair(&t, r(1, 30)), (0, 1, r(4, 5)));
    // `f32` once, from the exact weight.
    assert_eq!(frame_pair_at(&t, r(1, 30), None).weight(), 0.8f32);
    assert_eq!(frame_pair_at(&t, r(0, 1), None).weight(), 0.0);
}

/// A time exactly at a frame's pts is that frame alone (`w` 0, `a = b`), the frame `frame_at`
/// chooses: drawing it is drawing without blending.
#[test]
fn pair_at_frame_pts_is_single() {
    let t = cfr(30_000, 1_001, 50, 0);
    for i in 0..50 {
        let s = t.pts_seconds(i);
        assert_eq!(pair(&t, s), (i, i, Rational::zero()), "frame {i}");
        assert_eq!(frame_at(&t, s).index, i);
    }
}

/// At or past the last frame's pts, and before the first, one frame is drawn (the one
/// `frame_at` shows), `out_of_range` as `frame_at` says.
#[test]
fn pair_past_last_frame_single() {
    // 10 frames of 40 ticks from −2: the last at 358, ending at 398.
    let t = cfr(1_000, 40, 10, -2);
    for (s, want, out) in [
        (r(358, 1_000), 9, false),
        (r(380, 1_000), 9, false),
        (r(397, 1_000), 9, false),
        (r(398, 1_000), 9, true),
        (r(1_000_000, 1), 9, true),
        (r(-3, 1_000), 0, true),
        (r(-1_000_000, 1), 0, true),
    ] {
        let p = frame_pair_at(&t, s, None);
        assert_eq!((p.a, p.b, p.w), (want, want, Rational::zero()), "s = {s}");
        assert_eq!(p.out_of_range, out, "s = {s}");
        assert_eq!(frame_at(&t, s).index, want, "s = {s}");
        assert_eq!(frame_at(&t, s).out_of_range, out, "s = {s}");
    }
    // The first frame's interval blends the first two.
    assert_eq!(pair(&t, r(18, 1_000)), (0, 1, r(1, 2)));
    // A one-frame table: always that frame.
    let one = cfr(24, 1, 1, 0);
    assert_eq!(pair(&one, r(1, 48)), (0, 0, Rational::zero()));
}

/// The pair never reaches the clip's out-point (6D Decision 26, owner amendment 2026-11-15):
/// while `s` is inside the clip's source range, when `b`'s pts is at or past `out`, `a` is
/// drawn alone (`w = 0`), so a cut in the source right after the out-point never ghosts into
/// the clip's last frames; a pair whose `b` is inside still blends.
#[test]
fn pair_clamped_to_out_point() {
    // 24 fps from 0: frame 48 at 2 s.
    let t = cfr(24, 1, 100, 0);
    let pair_out = |s, out| {
        let p = frame_pair_at(&t, s, Some(r(0, 1)..out));
        assert_eq!(p.out_of_range, frame_at(&t, s).out_of_range, "s = {s}");
        (p.a, p.b, p.w)
    };
    let zero = Rational::zero();
    // `b` = 48 sits on the out-point: 47 alone, before the midpoint and past it.
    assert_eq!(pair(&t, r(95, 48)), (47, 48, r(1, 2)), "unbounded");
    assert_eq!(pair_out(r(95, 48), r(2, 1)), (47, 47, zero));
    assert_eq!(pair_out(r(239, 120), r(2, 1)), (47, 47, zero));
    assert_eq!(
        frame_at(&t, r(239, 120)).index,
        48,
        "nearest-frame crosses it"
    );
    // Two frames before the out-point the pair is inside and blends.
    assert_eq!(pair_out(r(93, 48), r(2, 1)), (46, 47, r(1, 2)));
    assert_eq!(pair_out(r(47, 24), r(2, 1)), (47, 47, zero), "on a pts");
    // An out-point between two frames: `b` past it is not drawn; a `b` before it is.
    assert_eq!(pair_out(r(189, 96), r(95, 48)), (47, 47, zero));
    assert_eq!(pair_out(r(187, 96), r(95, 48)), (46, 47, r(3, 4)));
    // Every time inside the range: `b` inside it, or one frame, the earlier.
    for k in 0..480 {
        let s = r(k, 240);
        let (a, b, w) = pair_out(s, r(2, 1));
        assert!(
            t.pts_seconds(b) < r(2, 1) || (a == b && w == zero),
            "s = {s}"
        );
        assert!(t.pts_seconds(a) <= s, "s = {s}");
        assert_eq!(a, pair(&t, s).0, "s = {s}");
    }
}

/// The pair never reaches before the clip's in-point either (6D Decision 26, Owner question
/// 14): `sourceIn` is any rational, so `a` can be a frame before it. A 24 fps source on a 30
/// fps timeline with `sourceIn = 61/30`: at `s = 61/30` the unbounded pair is frames 48 (pts
/// 2, before the in-point) and 49 at `w = 4/5`; bounded, 49 alone, the frame `frame_at` shows
/// there. An in-point before the midpoint of 48 and 49 still draws 49, the first frame inside
/// (where `frame_at` would show 48, the frame before the in-point).
#[test]
fn pair_clamped_to_in_point() {
    let t = cfr(24, 1, 100, 0);
    let zero = Rational::zero();
    let bounded = |s, range: std::ops::Range<Rational>| {
        let p = frame_pair_at(&t, s, Some(range));
        assert_eq!(p.out_of_range, frame_at(&t, s).out_of_range, "s = {s}");
        (p.a, p.b, p.w)
    };
    let (i, o) = (r(61, 30), r(4, 1));
    assert_eq!(pair(&t, i), (48, 49, r(4, 5)), "unbounded");
    assert_eq!(bounded(i, i..o), (49, 49, zero));
    assert_eq!(frame_at(&t, i).index, 49);
    // One timeline frame later both frames are inside: it blends.
    assert_eq!(bounded(r(31, 15), i..o), (49, 50, r(3, 5)));
    // An in-point on a pts: that frame starts the clip, alone.
    assert_eq!(bounded(r(2, 1), r(2, 1)..o), (48, 48, zero));
    // An in-point before the midpoint: the first frame inside, not the nearest.
    assert_eq!(bounded(r(193, 96), r(193, 96)..o), (49, 49, zero));
    assert_eq!(frame_at(&t, r(193, 96)).index, 48, "nearest is before it");
    // Every time inside the range: both frames inside it, or one frame inside it.
    for k in 0..472 {
        let s = r(488 + k, 240); // 61/30 = 488/240
        let (a, b, w) = bounded(s, i..o);
        assert!(t.pts_seconds(a) >= i || (a == b && w == zero), "s = {s}");
        assert!(t.pts_seconds(b) >= i, "s = {s}");
    }
}

/// A range between two frames holds no frame's pts: inside it the nearest frame is drawn
/// alone, as without blending.
#[test]
fn pair_in_a_range_without_frames_is_nearest() {
    let t = cfr(24, 1, 100, 0);
    // Frames 48 and 49 at 192/96 and 196/96; the midpoint at 194/96 goes to 48.
    let range = r(193, 96)..r(195, 96);
    for (s, want) in [(r(193, 96), 48), (r(194, 96), 48), (r(389, 192), 49)] {
        let p = frame_pair_at(&t, s, Some(range.clone()));
        assert_eq!((p.a, p.b, p.w), (want, want, Rational::zero()), "s = {s}");
        assert_eq!(frame_at(&t, s).index, want, "s = {s}");
    }
}

/// Outside the clip's source range, on a transition's handles (past the out-point while the
/// outgoing clip dissolves out, before the in-point while the incoming one dissolves in), the
/// pair is the unbounded one: handle footage is shown deliberately, so blending it adds no
/// ghost, and a slow-motion clip keeps blending through the dissolve.
#[test]
fn pair_unbounded_on_handles() {
    let t = cfr(24, 1, 100, 0);
    let range = || Some(r(2, 1)..r(4, 1));
    // Past the out-point (96 at 4 s): 96 and 97 at 2/5; before the in-point: 47 and 48 at 3/5.
    assert_eq!(pair(&t, r(241, 60)), (96, 97, r(2, 5)));
    assert_eq!(pair(&t, r(119, 60)), (47, 48, r(3, 5)));
    let mut handles = vec![r(4, 1), r(241, 60), r(119, 60), r(1_000, 1), r(-1, 1)];
    handles.extend((0..240).map(|k| r(240 + k, 240)));
    handles.extend((0..240).map(|k| r(960 + k, 240)));
    for s in handles {
        let p = frame_pair_at(&t, s, range());
        assert_eq!(p, frame_pair_at(&t, s, None), "s = {s}");
    }
}

/// Variable frame rate: the weight is measured between the two frames' own pts, however far
/// apart they are; the pair always holds the frame `frame_at` shows.
#[test]
fn vfr_pair_weights() {
    // Frames at 0, 10, 40 and 41 ticks (of 1/100 s), the last 9 long.
    let t = table_from_durations(100, 0, &[10, 30, 1, 9]);
    assert_eq!(pair(&t, r(5, 100)), (0, 1, r(1, 2)));
    assert_eq!(pair(&t, r(13, 100)), (1, 2, r(1, 10)));
    assert_eq!(pair(&t, r(39, 100)), (1, 2, r(29, 30)));
    assert_eq!(pair(&t, r(81, 200)), (2, 3, r(1, 2)));
    assert_eq!(pair(&t, r(45, 100)), (3, 3, Rational::zero()));
    let mut x: u64 = 0x9E37_79B9_7F4A_7C15;
    let durations: Vec<u32> = (0..200)
        .map(|_| {
            x ^= x << 13;
            x ^= x >> 7;
            x ^= x << 17;
            1 + (x % 97) as u32
        })
        .collect();
    let t = table_from_durations(90_000, 0, &durations);
    for k in (-20..(t.end_ticks() + 20)).step_by(7) {
        let s = r(k, 90_000);
        let (a, b, w) = pair(&t, s);
        let nearest = frame_at(&t, s).index;
        assert!(nearest == a || nearest == b, "tick {k}");
        if a == b {
            assert!(w.is_zero());
            continue;
        }
        assert_eq!(b, a + 1, "tick {k}");
        // s = pts(a) + w·(pts(b) − pts(a)), exactly.
        let span = sub(t.pts_seconds(b), t.pts_seconds(a));
        assert_eq!(add(t.pts_seconds(a), w.checked_mul(span).unwrap()), s);
        assert!(w.is_positive() && w < Rational::from_int(1), "tick {k}");
    }
}

/// A slowed clip (speed 1/4 at 24 fps on a 30 fps timeline: source time `k/120`) blends the
/// frames it steps between with weights that rise across each frame; source times walked
/// backwards (the model has no reversed clips) give the same pairs back with the same weights.
#[test]
fn slow_and_backwards_source_times() {
    let t = cfr(24, 1, 100, 0);
    let forward: Vec<_> = (0..=10).map(|k| pair(&t, r(k, 120))).collect();
    assert_eq!(
        forward,
        vec![
            (0, 0, r(0, 1)),
            (0, 1, r(1, 5)),
            (0, 1, r(2, 5)),
            (0, 1, r(3, 5)),
            (0, 1, r(4, 5)),
            (1, 1, r(0, 1)),
            (1, 2, r(1, 5)),
            (1, 2, r(2, 5)),
            (1, 2, r(3, 5)),
            (1, 2, r(4, 5)),
            (2, 2, r(0, 1)),
        ]
    );
    // From 10/120 down to 0: the same pairs in reverse order.
    let backwards: Vec<_> = (0..=10).map(|k| pair(&t, r(10 - k, 120))).collect();
    let mut back = forward.clone();
    back.reverse();
    assert_eq!(backwards, back);
}

fn cases(default: u32) -> ProptestConfig {
    let cases = std::env::var("PROPTEST_CASES")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(default);
    ProptestConfig {
        cases,
        ..ProptestConfig::default()
    }
}

proptest! {
    #![proptest_config(cases(256))]

    /// The binary search equals a linear nearest-pts scan with the earlier-wins tie rule, for
    /// random VFR tables, offsets and times (some at exact midpoints and a tick either side).
    #[test]
    fn frame_at_matches_linear_scan(
        timescale in prop::sample::select(vec![1u32, 24, 1_000, 30_000, 90_000]),
        start in -1_000i64..1_000,
        durations in prop::collection::vec(1u32..500, 1..60),
        picks in prop::collection::vec((0usize..60, -1i64..=1, 1i64..7), 1..20),
        free in prop::collection::vec((-2_000i64..40_000, 1i64..1_000), 1..20),
    ) {
        let t = table_from_durations(timescale, start, &durations);
        let tick = r(1, timescale as i64);
        for (i, side, _) in picks {
            if t.len() < 2 { break; }
            let i = i % (t.len() - 1);
            let s = add(midpoint(&t, i), r(side * tick.num(), tick.den()));
            prop_assert_eq!(frame_at(&t, s).index, linear_nearest(&t, s), "s = {}", s);
        }
        for (n, d) in free {
            let s = r(n, d);
            prop_assert_eq!(frame_at(&t, s).index, linear_nearest(&t, s), "s = {}", s);
        }
    }
}
