//! The size class each Lottie template of an export is checked at before the job is submitted
//! (6E Task 19, #238): `export::template_sides` over the render facts' bounds, the export's
//! output applied, the largest class per template.

use fin_core::eval::range_raster::SCALE_UNIT;
use fin_media::export::facts::RenderFacts;
use fin_media::export::template;
use fin_media::export::template_sides::{TemplateSide, template_sides};
use serde_json::{Value, json};

/// A 1080p30 timeline's facts holding `templates` bounds.
fn facts(templates: Value) -> RenderFacts {
    serde_json::from_value(json!({
        "branch": "main", "rev": 1, "timeline": "tl1",
        "resolution": { "width": 1920, "height": 1080 },
        "range": { "from": "0", "to": "4", "rate": "30", "end": "4",
                   "frames": 120, "firstSample": 0, "samples": 192000 },
        "refs": { "assets": [], "fonts": [], "unmeasured": [], "items": [] },
        "originals": [], "codecs": [], "templates": templates,
    }))
    .expect("facts parse")
}

/// A bound of `fit × S` = `scale` for `item` reading template `asset` (`w × h`) on a timeline of
/// `res`.
fn bound(item: &str, asset: &str, (w, h): (u32, u32), scale: f64, res: (u32, u32)) -> Value {
    json!({
        "item": item, "asset": asset, "width": w, "height": h,
        "scale": (scale * SCALE_UNIT as f64).ceil() as u64,
        "resolution": { "width": res.0, "height": res.1 },
    })
}

/// `b` on a nested timeline.
fn nested(mut b: Value) -> Value {
    b["nested"] = json!(true);
    b
}

fn sides(templates: Value) -> Vec<TemplateSide> {
    template_sides(&facts(templates), template::fixture("av1-web").unwrap())
}

#[test]
fn template_side_is_the_class_of_the_largest_raster() {
    // A 512² template contained in 1080p (fit 1080/512), S 0.4: 0.84 → ladder 466 px → 1024.
    let fit = 1080.0 / 512.0;
    let at = |s: f64| {
        sides(json!([bound(
            "g1",
            "t1",
            (512, 512),
            fit * s,
            (1920, 1080)
        )]))
    };
    assert_eq!(at(0.4)[0].side, 1024);
    // The same scale peaking at 130/49 × 0.4 (a `bezier:0.3,3,0.7,1` overshoot, `S` from the
    // range walk) crosses into 2048: 2.24 → 1.1⁹ → 1208 px.
    assert_eq!(at(0.4 * 130.0 / 49.0)[0].side, 2048);
    // A 100² template drawn unscaled stays at the base check's side.
    assert_eq!(at(100.0 / 512.0 / fit)[0].side, 256);
}

#[test]
fn template_side_takes_a_nested_group_target_and_the_max_per_asset() {
    // `g2` on a 640 × 360 nested timeline in 1080p drawn at 1080p: the group's target is
    // `⌈640 × 360 × k⌉`, `k` = out / root = 1, so ×1, however the group item scales it (the
    // compositor draws it so); fit of 256² contained in 360 = 360/256, S 2.
    let fit = 360.0 / 256.0;
    let got = sides(json!([
        bound("g3", "t1", (256, 256), 1.0, (1920, 1080)),
        nested(bound("g2", "t1", (256, 256), fit * 2.0, (640, 360))),
        bound("g9", "t2", (64, 64), 1.0, (1920, 1080)),
    ]));
    // 256 × 360/256 × 2 = 720 → 1.1ⁿ ≥ 2.81 (n = 11, 2.85) → 731 px: 1024; `g3` alone 256.
    assert_eq!(
        got,
        vec![
            TemplateSide {
                asset: "t1".into(),
                items: vec!["g2".into(), "g3".into()],
                side: 1024
            },
            TemplateSide {
                asset: "t2".into(),
                items: vec!["g9".into()],
                side: 256
            },
        ]
    );
    // At 4K (`master-16x9-2160p`, out 3840 × 2160) the same group's target doubles: 2048.
    let t4k = template::fixture("master-16x9-2160p").unwrap();
    let f = facts(json!([nested(bound(
        "g2",
        "t1",
        (256, 256),
        fit * 2.0,
        (640, 360)
    ))]));
    assert_eq!(template_sides(&f, t4k)[0].side, 2048);
    // A range without templates has none, and its facts keep their bytes.
    assert!(sides(json!([])).is_empty());
    let plain = serde_json::to_string(&facts(json!([]))).unwrap();
    assert!(!plain.contains("templates"));
}

/// A nested timeline of the root's own resolution is still drawn into a group target, never
/// taken for the root (review O1): a 1280 × 721 root into `master-16x9-1080p` renders at
/// 1918 × 1080, its nested twin's target is ⌈721 × 1918/1280⌉ = 1081 rows.
#[test]
fn a_nested_timeline_of_the_roots_resolution_takes_its_group_target() {
    use fin_core::Resolution;
    use fin_media::export::template_sides::{TemplateBound, frame_target};
    let root = Resolution {
        width: 1280,
        height: 721,
    };
    let t = template::fixture("master-16x9-1080p").unwrap();
    let timeline = fin_media::Size::new(1280, 721);
    let out = fin_media::export::fit::fit_inside(
        timeline,
        fin_media::export::fit::output_size(t, timeline).unwrap(),
    )
    .picture();
    assert_eq!(out, fin_media::Size::new(1918, 1080));
    let b = |nested| TemplateBound {
        item: "g".into(),
        asset: "t".into(),
        width: 64,
        height: 64,
        scale: SCALE_UNIT,
        resolution: root,
        nested,
    };
    assert_eq!(frame_target(&b(false), root, out), out);
    assert_eq!(
        frame_target(&b(true), root, out),
        fin_media::Size::new(1918, 1081)
    );
}

/// The raster's 8192 px clamp and a group target's (`MAX_GROUP_SIDE`): either way the class is
/// the last.
#[test]
fn template_side_clamps_at_8192() {
    // ×100 of a 512² template in 1080p: the ladder stops at 8192, class 8192.
    assert_eq!(
        sides(json!([bound("g1", "t1", (512, 512), 100.0, (1920, 1080))]))[0].side,
        8192
    );
    // A nested 8000² timeline in a 1080p root rendered at 4K: k = 2, its 16000² target clamped
    // to 8192² (a factor 8192/8000 over the nested frame), a full-frame 512² template at 15.6.
    let t4k = template::fixture("master-16x9-2160p").unwrap();
    let b = nested(bound("g1", "t1", (512, 512), 8000.0 / 512.0, (8000, 8000)));
    let f = facts(json!([b]));
    let target = fin_media::export::template_sides::frame_target(
        &f.templates[0],
        f.resolution,
        fin_media::Size::new(3840, 2160),
    );
    assert_eq!(target, fin_media::Size::new(8192, 8192));
    assert_eq!(template_sides(&f, t4k)[0].side, 8192);
}

/// A `bezier:0.3,3,0.7,1` overshoot carried through the range walk's bound (`RangeItem.raster`)
/// into the class: scale 0.6 → 0.8 peaks at 0.6 + 0.2 × 130/49 ≈ 1.131, so a 512² template
/// contained in 1080p reaches 2048 although both keys stay in 1024.
#[test]
fn a_bezier_peak_through_the_facts_crosses_a_class() {
    use fin_core::{
        Interp, Item, ItemBody, Keyframe, ParamValue, Rational, Track, TrackKind,
        eval::range::references,
    };
    let kf = |at: i64, v: f64, interp| Keyframe {
        id: format!("k{at}"),
        at: Rational::from_int(at),
        value: ParamValue::Vec2([v, v]),
        interp,
    };
    let ease = Interp::Bezier {
        x1: 0.3,
        y1: 3.0,
        x2: 0.7,
        y2: 1.0,
    };
    let mut g = Item::new(
        "g1",
        Rational::zero(),
        Rational::from_int(4),
        ItemBody::Graphic {
            asset: "t1".into(),
            slots: Default::default(),
            source_in: Rational::zero(),
        },
    );
    g.common.keyframes.insert(
        "transform.scale".into(),
        vec![kf(0, 0.6, ease), kf(2, 0.8, Interp::Linear)],
    );
    let mut p = fin_core::new_project("p1".into(), "Sides".into(), Rational::from_int(30)).unwrap();
    p.timelines[0].resolution = fin_core::Resolution {
        width: 1920,
        height: 1080,
    };
    let mut track = Track::new("v1", TrackKind::Video, "V1");
    track.items = vec![g];
    p.timelines[0].tracks = vec![track];
    let tl = p.timelines[0].id.clone();
    let refs = references(&p, &tl, Rational::zero(), Rational::from_int(4), None).unwrap();
    let raster = refs.items[0].raster.expect("a graphic's bound");
    assert!(!raster.nested);
    let intrinsic = fin_media::Size::new(512, 512);
    let fit = fin_media::layer_box::fit_scale(intrinsic, raster.resolution, raster.fit);
    let bound = |s: f64| bound("g1", "t1", (512, 512), fit * s, (1920, 1080));
    assert_eq!(sides(json!([bound(raster.scale())]))[0].side, 2048);
    for end in [0.6, 0.8] {
        assert_eq!(
            sides(json!([bound(end)]))[0].side,
            1024,
            "the key {end} alone"
        );
    }
}
