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

fn sides(templates: Value) -> Vec<TemplateSide> {
    template_sides(&facts(templates), template::find("av1-web").unwrap())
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
        bound("g2", "t1", (256, 256), fit * 2.0, (640, 360)),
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
    let t4k = template::find("master-16x9-2160p").unwrap();
    let f = facts(json!([bound(
        "g2",
        "t1",
        (256, 256),
        fit * 2.0,
        (640, 360)
    )]));
    assert_eq!(template_sides(&f, t4k)[0].side, 2048);
    // A range without templates has none, and its facts keep their bytes.
    assert!(sides(json!([])).is_empty());
    let plain = serde_json::to_string(&facts(json!([]))).unwrap();
    assert!(!plain.contains("templates"));
}
