//! `lotties.rs`: the frame cache's slot key and the per-frame budget.

use std::collections::BTreeMap;

use fin_graphics::lottie::budget;

use super::*;

/// Only the bound and text slots' values key a frame (`slot_key`): an unused slot's value
/// (here moving from frame to frame) keeps the frame cache's key; a bound one's changes
/// it, and so does a text slot's, even one no layer uses (texts are written in, not set).
#[test]
fn unbound_slots_do_not_key_a_frame() {
    let layer = json!({ "ty": 3, "ip": 0, "op": 30, "st": 0, "sr": 1,
        "ks": { "o": { "a": 0, "k": 100, "sid": "fade" } } });
    let title =
        json!({ "p": { "k": [{ "s": { "t": "Hi", "f": "Inter-Regular", "s": 48 }, "t": 0 }] } });
    let t = json!({ "v": "5.7.0", "fr": 30, "ip": 0, "op": 30, "w": 10, "h": 10,
        "layers": [layer], "slots": { "fade": { "p": { "a": 0, "k": 100 } },
                                      "unused": { "p": { "a": 0, "k": 1 } }, "title": title } });
    let p = lottie::prepare(t.to_string().as_bytes()).unwrap();
    assert_eq!(p.bound.iter().collect::<Vec<_>>(), ["fade"]);
    assert_eq!(
        p.texts.iter().map(|t| t.id.as_str()).collect::<Vec<_>>(),
        ["title"]
    );
    let plan = |fade: f64, unused: f64, title: &str| GraphicPlan {
        asset: "g".into(),
        time: Rational::zero(),
        slots: BTreeMap::from([
            ("fade".to_string(), PlanValue::Number(fade)),
            ("unused".to_string(), PlanValue::Number(unused)),
            ("title".to_string(), PlanValue::Text(title.into())),
        ]),
    };
    let manifest = RenderManifest {
        version: fin_media::jobs::MANIFEST_VERSION,
        assets: Vec::new(),
        fonts: Default::default(),
        pcm: Default::default(),
    };
    let key = |g: &GraphicPlan| slot_key(&p, g, Size::new(10, 10), &manifest, &());
    let base = key(&plan(50.0, 1.0, "a"));
    assert_eq!(base, key(&plan(50.0, 2.0, "a")));
    assert_ne!(base, key(&plan(60.0, 1.0, "a")));
    assert_ne!(base, key(&plan(50.0, 1.0, "b")));
}

#[test]
fn the_budget_holds_the_largest_raster_and_refuses_a_huge_slot() {
    let side = Size::new(MAX_RASTER_SIDE, MAX_RASTER_SIDE);
    assert_eq!(budget::canvas_cost(side), 8 * 8192 * 8192);
    // The largest raster and a rewritable template fit with room for a caption raster.
    let mut b = Budget::new(PLAN_LIMIT);
    b.reserve(budget::canvas_cost(side), "raster").unwrap();
    b.reserve(2 * lottie::REWRITE_LIMIT as u64, "template")
        .unwrap();
    assert!(b.remaining() >= 192 << 20);
    // A slot image of 81 Mpx does not fit beside a 1080p raster.
    let mut b = Budget::new(PLAN_LIMIT);
    b.reserve(budget::canvas_cost(Size::new(1920, 1080)), "raster")
        .unwrap();
    let e = b
        .reserve(budget::image_cost(Size::new(9000, 9000)), "image slot")
        .unwrap_err();
    assert_eq!(e.code, "MEDIA_LIMIT");
    assert_eq!(e.details["limit"], "lottieBytes");
    assert_eq!(e.details["max"], PLAN_LIMIT);
}
