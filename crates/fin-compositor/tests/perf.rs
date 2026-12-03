//! Performance measurements of 6D's costliest GPU stages (plan 6D Task 26): a blur of radius
//! 200 on a 1080p layer, and a frame of groups nested 16 timelines deep (eval's `MAX_NESTING`,
//! the root counted) against the same pictures drawn flat. Each is rendered by the GPU
//! compositor (`FIN_GPU`), warmed twice, then timed `FIN_PERF_RUNS` times (default 15) end to end
//! (upload, passes, readback), and once by the CPU reference (informational). They print
//! `median`, `p95` and `max`; nothing is asserted about time. `#[ignore]`d: run on a quiet host
//! with `cargo test --release -p fin-compositor --test perf -- --ignored --nocapture
//! --test-threads=1`. Numbers are recorded in the media spec's 6D Linux validation section.

// Timings only: `Instant` is native here (clippy.toml keeps it out of the library, 6F Task 8).
#![allow(clippy::disallowed_methods)]

use crate::common;

use std::collections::BTreeMap;
use std::time::Instant;

use common::chains::effect;
use common::pictures::{Rasters, gradient, image_layer, plan};
use fin_compositor::{AdapterChoice, Compositor, Gpu, PictureProvider, reference};
use fin_core::BlendMode;
use fin_core::eval::{EffectPlan, FramePlan, Layer, MAX_NESTING, PlanValue};
use fin_media::Size;
use serde_json::json;

const HD: Size = Size {
    width: 1920,
    height: 1080,
};

fn gpu() -> Gpu {
    let choice = AdapterChoice::from_env().expect("FIN_GPU");
    Gpu::new(choice).expect("a GPU adapter (FIN_GPU)")
}

fn runs() -> usize {
    std::env::var("FIN_PERF_RUNS")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(15)
}

/// `median / p95 / max` (ms) of `times`, sorted in place; p95 is the nearest rank.
fn summary(times: &mut [f64]) -> String {
    times.sort_by(f64::total_cmp);
    let rank = |q: f64| times[((q * times.len() as f64).ceil() as usize).clamp(1, times.len()) - 1];
    format!(
        "median {:.1} ms, p95 {:.1} ms, max {:.1} ms (n {})",
        rank(0.5),
        rank(0.95),
        times[times.len() - 1],
        times.len()
    )
}

/// The GPU's times for `p` at `out` (two warm-ups first), and one reference render's.
fn measure(name: &str, p: &FramePlan, src: &Rasters, out: Size) {
    let gpu = gpu();
    let mut c = Compositor::new(&gpu);
    for _ in 0..2 {
        let r = c.render(&gpu, p, &mut src.clone(), out).unwrap();
        assert!(r.skipped.is_empty(), "{name}: {:?}", r.skipped);
    }
    let mut times = Vec::new();
    for _ in 0..runs() {
        let mut s = src.clone();
        let t = Instant::now();
        c.render(&gpu, p, &mut s as &mut dyn PictureProvider, out)
            .unwrap();
        times.push(t.elapsed().as_secs_f64() * 1000.0);
    }
    let t = Instant::now();
    let r = reference::render(p, &mut src.clone(), out);
    let cpu = t.elapsed().as_secs_f64() * 1000.0;
    assert!(r.skipped.is_empty(), "{name}: {:?}", r.skipped);
    eprintln!(
        "perf {name} on {} {}: GPU {}; reference {cpu:.0} ms",
        gpu.info().backend,
        gpu.info().name,
        summary(&mut times)
    );
}

fn blur(radius: f64) -> EffectPlan {
    EffectPlan {
        params: BTreeMap::from([("radius".into(), PlanValue::Number(radius))]),
        ..effect("fxBlur", "blur")
    }
}

/// A 1080p layer (a full-frame gradient with an alpha ramp) blurred at radius 200, and the
/// same layer unblurred: the blur's cost is the difference.
#[test]
#[ignore = "a measurement: run with --ignored --release on a quiet host"]
fn perf_blur_200_1080() {
    let src = Rasters(BTreeMap::from([("g".to_string(), gradient(1920, 1080, 3))]));
    let plain = plan(
        1920,
        1080,
        vec![image_layer(
            "i",
            "g",
            BlendMode::Normal,
            1.0,
            1.0,
            [0.0, 0.0],
        )],
    );
    let mut blurred = plain.clone();
    blurred.layers[0].effects.push(blur(200.0));
    measure("layer-1080 (no blur)", &plain, &src, HD);
    measure("blur-200-1080", &blurred, &src, HD);
}

/// A nested item as eval makes it, its timeline at 1920 × 1080.
fn group(item: &str, children: Vec<Layer>) -> Layer {
    let mut l: Layer = serde_json::from_value(json!({
        "item": item, "kind": "nested", "track": "V2", "local": "0",
        "transform": { "position": [12, -6], "scale": [0.95, 0.95], "rotation": 0, "anchor": [0.5, 0.5] },
        "crop": { "left": 0, "right": 0, "top": 0, "bottom": 0 },
        "opacity": 1.0, "blend": "normal",
        "nested": { "timeline": format!("tl-{item}"), "time": "0", "resolution": { "width": 1920, "height": 1080 } },
        "children": []
    }))
    .unwrap();
    l.children = Some(children);
    l
}

/// Level `level`'s picture: a 1080p gradient at 90 % over the level below.
fn picture(level: usize) -> Layer {
    let asset = if level.is_multiple_of(2) { "g" } else { "h" };
    image_layer(
        &format!("i{level}"),
        asset,
        BlendMode::Normal,
        0.9,
        0.9,
        [8.0, -4.0],
    )
}

/// Groups `depth` timelines deep (the root counted), each level a picture and the next group.
fn chain(depth: usize) -> Layer {
    let mut inner: Option<Layer> = None;
    for level in (1..depth).rev() {
        let mut children = vec![picture(level)];
        children.extend(inner.take());
        inner = Some(group(&format!("n{level}"), children));
    }
    inner.expect("depth ≥ 2")
}

/// A 1080p frame of groups 16 deep (15 groups, one picture each), against the same 15
/// pictures drawn flat on the root.
#[test]
#[ignore = "a measurement: run with --ignored --release on a quiet host"]
fn perf_groups_16_deep_1080() {
    let src = Rasters(BTreeMap::from([
        ("g".to_string(), gradient(1920, 1080, 5)),
        ("h".to_string(), gradient(1920, 1080, 9)),
    ]));
    let base = image_layer("base", "g", BlendMode::Normal, 1.0, 1.0, [0.0, 0.0]);
    let nested = plan(1920, 1080, vec![base.clone(), chain(MAX_NESTING)]);
    let mut flat_layers = vec![base];
    flat_layers.extend((1..MAX_NESTING).map(picture));
    let flat = plan(1920, 1080, flat_layers);
    measure("flat-15-pictures-1080", &flat, &src, HD);
    measure("groups-16-deep-1080", &nested, &src, HD);
}
