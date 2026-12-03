//! A side of a pack transition (arch D47, #314) keeps one account of what happened to it: a
//! side settles its skips once its draw outcome is known. A side that is not drawn for its own
//! reason keeps that one whole-layer skip; a side that does not show (past the cut) keeps the
//! transition's one skip and reports no part of itself; a side that draws reports its parts
//! and the transition's skip (`drawn: true`).

use crate::common;

use std::collections::BTreeMap;

use common::chains::effect;
use common::pictures::Rasters;
use common::transitions::{SIZE, a_to_b, clip, rasters, transition};
use fin_compositor::memory::testing::with_caps;
use fin_compositor::{LayerIssue, Picture, PictureProvider, RenderOutput, reference};
use fin_core::eval::{FramePlan, ItemKind, Layer};
use serde_json::{Value, json};

const WIPE: &str = "@acme/fx:wipe";

fn issue() -> Value {
    json!({ "reason": "notYet", "transition": "tr1", "transitionKind": WIPE })
}

fn pack(mut plan: FramePlan) -> FramePlan {
    for l in &mut plan.layers {
        if let Some(t) = l.transition.as_mut() {
            t.kind = serde_json::from_value(json!(WIPE)).unwrap();
        }
    }
    plan
}

fn rows(r: &RenderOutput) -> Vec<(String, String, Value, bool)> {
    r.skipped
        .iter()
        .map(|s| (s.item.clone(), s.code.clone(), s.details.clone(), s.drawn))
        .collect()
}

fn row(item: &str, code: &str, details: Value, drawn: bool) -> (String, String, Value, bool) {
    (item.into(), code.into(), details, drawn)
}

/// The outgoing side carries an effect no stage knows (`notYet`, a part of a drawn layer).
/// Before the cut it draws and reports the part and the transition; past the cut it does not
/// show, and its one skip is the transition's.
#[test]
fn an_undrawn_side_reports_no_part_of_itself() {
    let unknown = || {
        let mut plan = pack(a_to_b("dissolve", "linear", 0.0));
        plan.layers[0].effects = vec![effect("fx1", "@acme/fx:glow")];
        plan
    };
    let part = json!({ "reason": "notYet", "effect": "fx1", "effectKind": "@acme/fx:glow" });
    for (p, shown) in [(0.25, true), (0.75, false)] {
        let mut plan = unknown();
        for l in &mut plan.layers {
            l.transition.as_mut().unwrap().progress = p;
        }
        let r = reference::render(&plan, &mut rasters(), SIZE);
        let mut want = Vec::new();
        if shown {
            want.push(row("c1", "LAYER_UNAVAILABLE", part.clone(), true));
        }
        want.push(row("c1", "LAYER_UNAVAILABLE", issue(), shown));
        want.push(row("c2", "LAYER_UNAVAILABLE", issue(), !shown));
        assert_eq!(rows(&r), want, "at {p}");
    }
}

/// A nested group of `side`² holding a small clip `inner` (16², so its upload is small and
/// its draw lighter than the group's own), as the outgoing side.
fn nested_side(side: u32) -> Layer {
    let mut l: Layer = serde_json::from_value(json!({
        "item": "n1", "kind": "nested", "track": "V1", "local": "0",
        "transform": { "position": [0, 0], "scale": [1, 1], "rotation": 0, "anchor": [0.5, 0.5] },
        "crop": { "left": 0, "right": 0, "top": 0, "bottom": 0 },
        "opacity": 1.0, "blend": "normal",
        "nested": { "timeline": "tl-n1", "time": "0",
                    "resolution": { "width": side, "height": side } },
        "children": []
    }))
    .unwrap();
    let mut inner = clip("inner", "a", None);
    inner.kind = ItemKind::Clip;
    l.children = Some(vec![inner]);
    l.transition = Some(transition("dissolve", "linear", 0.25, "out"));
    l
}

/// [`rasters`], recording the items whose pictures are fetched.
struct Recording {
    rasters: Rasters,
    fetched: Vec<String>,
}

impl PictureProvider for Recording {
    fn picture(&mut self, l: &Layer) -> Result<Picture<'_>, LayerIssue> {
        self.fetched.push(l.item.clone());
        self.rasters.picture(l)
    }
}

/// The plan rendered under frame cap `cap` (`None`: the measured caps), and whether `inner`
/// was fetched (its group entered).
fn render_at(plan: &FramePlan, cap: Option<u64>) -> (RenderOutput, bool) {
    let mut src = Recording {
        rasters: rasters(),
        fetched: Vec::new(),
    };
    let r = match cap {
        Some(cap) => with_caps(cap, cap, || reference::render(plan, &mut src, SIZE)),
        None => reference::render(plan, &mut src, SIZE),
    };
    (r, src.fetched.iter().any(|i| i == "inner"))
}

/// Every item not drawn has exactly one skip.
fn one_skip_each(r: &RenderOutput, cap: u64) {
    let mut per: BTreeMap<&str, Vec<bool>> = BTreeMap::new();
    for s in &r.skipped {
        per.entry(s.item.as_str()).or_default().push(s.drawn);
    }
    for (item, drawn) in &per {
        if drawn.contains(&false) {
            assert_eq!(drawn.len(), 1, "{item} at cap {cap}: {:?}", r.skipped);
        }
    }
}

fn over(r: &RenderOutput, item: &str) -> bool {
    r.skipped
        .iter()
        .any(|s| s.item == item && s.code == "MEDIA_LIMIT")
}

/// The selected nested side (before the cut) is entered, but its own draw no longer fits at
/// its pop once its child is uploaded: it is not drawn, and keeps that one skip
/// (`MEDIA_LIMIT`), not the transition's too. Just under the cap the side needs, the pop is
/// what refuses it; at every cap, an item not drawn has one skip.
#[test]
fn a_selected_nested_side_refused_at_its_pop_keeps_one_skip() {
    let layers = vec![
        nested_side(256),
        clip(
            "c2",
            "b",
            Some(transition("dissolve", "linear", 0.25, "in")),
        ),
    ];
    let plan = pack(common::pictures::plan(SIZE.width, SIZE.height, layers));
    assert_eq!(
        rows(&render_at(&plan, None).0),
        [
            row("n1", "LAYER_UNAVAILABLE", issue(), true),
            row("c2", "LAYER_UNAVAILABLE", issue(), false),
        ]
    );
    // The least cap that draws the side.
    let (mut lo, mut hi) = (0u64, 64u64 << 20);
    while lo + 1 < hi {
        let mid = lo + (hi - lo) / 2;
        if over(&render_at(&plan, Some(mid)).0, "n1") {
            lo = mid;
        } else {
            hi = mid;
        }
    }
    let (r, entered) = render_at(&plan, Some(hi - 1));
    assert!(
        entered && over(&r, "n1"),
        "refused at its pop: {:?}",
        r.skipped
    );
    assert_eq!(
        rows(&r)[0].1,
        "MEDIA_LIMIT",
        "the side's one skip: {:?}",
        r.skipped
    );
    for cap in (0..hi + (64 << 10)).step_by(32 << 10).chain([hi - 1, hi]) {
        one_skip_each(&render_at(&plan, Some(cap)).0, cap);
    }
}
