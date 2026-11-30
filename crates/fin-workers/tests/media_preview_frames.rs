//! `media.previewFrames` (6F plan Task 19, Decision 22) driven over the envelope as a host
//! drives it (`fin-workers media --warm`): a frame is the look's pixels as a lossless WebP in its
//! own `preview` cache entry, the side is limited to 960, a layer-only render draws its items
//! alone on transparent black, and a plan or key the worker does not reach is `PLAN_MISMATCH`.
//! GPU tests pick the adapter with `FIN_GPU` and skip without one unless `FIN_REQUIRE_GPU=1`.
// Tests build fixtures and read outputs by path (`clippy-allow.json`).
#![allow(clippy::disallowed_methods)]

mod media_support;
mod support;

use std::collections::BTreeMap;
use std::io::Cursor;
use std::path::Path;

use fin_jobs::HostMsg;
use fin_media::Size;
use fin_media::cache::{EntryMeta, META_FILE};
use fin_media::jobs::{
    LookResult, PlanSample, PreviewFramePlanRequest, PreviewFramesParams, PreviewFramesResult,
    plan_preview_frame,
};
use media_support::{
    Fixture, OUT, av1_hw_that_fails_to_open, gpu_or_skip, plan_hash, r, read_png, worker_env,
};
use support::{Job, Proc, Run, no_calls, spawn_with};

const KIND: &str = "media.previewFrames";
const GRANTS: &[&str] = &["in/snapshot.json", "in/manifest.json", "out/"];

fn warm_worker() -> Proc {
    let mut p = spawn_with(&["media", "--warm"], &worker_env());
    assert!(p.hello().warm);
    p
}

fn send(p: &mut Proc, job: &Job, kind: &str, params: serde_json::Value) -> Run {
    p.send(&HostMsg::Start(job.start(kind, params, GRANTS)));
    p.drive(no_calls)
}

/// The snapshot's assets as the host reads them: id → fingerprint.
fn assets(fx: &Fixture) -> BTreeMap<String, String> {
    fx.project
        .assets
        .values()
        .map(|a| (a.id.clone(), a.fingerprint.clone()))
        .collect()
}

/// The params the host would submit: each frame planned from the plan `eval.frame` answers.
fn params(
    fx: &Fixture,
    at: &[fin_core::Rational],
    max_side: u32,
    layers: Option<Vec<String>>,
) -> PreviewFramesParams {
    let keys = at
        .iter()
        .map(|&t| {
            plan_preview_frame(PreviewFramePlanRequest {
                at: t,
                plan_json: serde_json::to_string(&fx.plan(t)).unwrap(),
                assets: assets(fx),
                max_side,
                layers: layers.clone(),
            })
            .unwrap()
            .key
        })
        .collect();
    PreviewFramesParams {
        timeline: "tl1".into(),
        at: at.to_vec(),
        max_side,
        layers,
        keys,
        plan_samples: at
            .iter()
            .map(|&t| PlanSample {
                at: t,
                blake3: plan_hash(&fx.plan(t)),
            })
            .collect(),
        project_id: None,
        branch: None,
        rev: None,
    }
}

fn preview(p: &mut Proc, job: &Job, params: &PreviewFramesParams) -> Run {
    send(p, job, KIND, serde_json::to_value(params).unwrap())
}

fn result(run: &Run) -> PreviewFramesResult {
    serde_json::from_value(run.result().clone()).unwrap()
}

/// The RGBA of a WebP (and that it is lossless: VP8L).
fn read_webp(path: &Path) -> (Size, Vec<u8>) {
    let bytes = std::fs::read(path).unwrap();
    assert_eq!(&bytes[12..16], b"VP8L", "a lossless WebP");
    let mut d = image_webp::WebPDecoder::new(Cursor::new(bytes)).unwrap();
    let (w, h) = d.dimensions();
    let mut rgba = vec![0; d.output_buffer_size().unwrap()];
    d.read_image(&mut rgba).unwrap();
    if !d.has_alpha() {
        rgba = rgba
            .chunks(3)
            .flat_map(|c| [c[0], c[1], c[2], 255])
            .collect();
    }
    (Size::new(w, h), rgba)
}

/// The entry `out/<key>/`: its `meta.json` (checked: the key recomputes) and the one file.
fn entry(job: &Job, key: &str, file: &str) -> (EntryMeta, Size, Vec<u8>) {
    let dir = job.out().join(key);
    let meta: EntryMeta =
        serde_json::from_slice(&std::fs::read(dir.join(META_FILE)).unwrap()).unwrap();
    assert_eq!(meta.check().unwrap().as_str(), key);
    assert_eq!(meta.recipe, "preview");
    assert_eq!(meta.recipe_version, 1);
    assert_eq!(meta.files.len(), 1);
    assert_eq!(meta.files[0].name, file);
    let (size, rgba) = read_webp(&dir.join(file));
    (meta, size, rgba)
}

#[test]
fn preview_frame_equals_look_png_decoded() {
    if !gpu_or_skip("preview_frame_equals_look_png_decoded") {
        return;
    }
    let fx = Fixture::new();
    let at = [r("0"), r("7/60"), r("1")];
    let mut p = warm_worker();
    let look_job = fx.job(None);
    let look = send(
        &mut p,
        &look_job,
        "media.look",
        serde_json::to_value(fx.params(&at)).unwrap(),
    );
    let look: LookResult = serde_json::from_value(look.result().clone()).unwrap();
    let job = fx.job(None);
    let params = params(&fx, &at, 640, None);
    let run = preview(&mut p, &job, &params);
    let res = result(&run);
    assert_eq!(run.items(), ["0", "1", "2"]);
    assert!(res.skipped.is_empty(), "{:?}", res.skipped);
    for (i, f) in res.frames.iter().enumerate() {
        assert_eq!((f.at, f.key.as_str()), (at[i], params.keys[i].as_str()));
        assert_eq!((f.width, f.height), (OUT.width, OUT.height));
        assert_eq!(f.plan, params.plan_samples[i].blake3);
        let n = format!("{}_{}", at[i].num(), at[i].den());
        assert_eq!(f.file, format!("{n}-640x360-{}.webp", &f.plan[..8]));
        let (_, size, rgba) = entry(&job, &f.key, &f.file);
        assert_eq!(size, OUT);
        let (_, png) = read_png(&look_job.out().join(&look.frames[i].file));
        assert!(rgba == png, "frame {i}: the WebP is not the look's pixels");
    }
    assert!(res.stats.device_reused);
}

#[test]
fn max_side_960_enforced() {
    if !gpu_or_skip("max_side_960_enforced") {
        return;
    }
    let fx = Fixture::new();
    let mut p = warm_worker();
    let mut over = params(&fx, &[r("1")], 960, None);
    over.max_side = 961;
    let run = preview(&mut p, &fx.job(None), &over);
    assert_eq!(run.error().code, "JOB_PARAMS_INVALID");
    assert_eq!(run.error().details["field"], "maxSide");
    // At the limit, the 1920 × 1080 timeline is drawn 960 × 540.
    let job = fx.job(None);
    let res = result(&preview(&mut p, &job, &params(&fx, &[r("1")], 960, None)));
    let f = &res.frames[0];
    assert_eq!((f.width, f.height), (960, 540));
    assert_eq!(entry(&job, &f.key, &f.file).1, Size::new(960, 540));
    // More than eight times is refused as well.
    let times: Vec<_> = (0..9).map(|i| r(&format!("{i}/10"))).collect();
    let run = preview(&mut p, &fx.job(None), &params(&fx, &times, 640, None));
    assert_eq!(run.error().details["field"], "at");
}

#[test]
fn layers_only_on_transparent() {
    if !gpu_or_skip("layers_only_on_transparent") {
        return;
    }
    let mut fx = Fixture::new();
    // The AV1 clip at half size, centred: the frame's corners are outside it.
    for track in &mut fx.project.timelines[0].tracks {
        for item in &mut track.items {
            item.common.transform.scale = [0.5, 0.5];
        }
    }
    let t = r("1");
    let clip = fx.plan(t).layers[0].item.clone();
    let mut p = warm_worker();
    let job = fx.job(None);
    let full = result(&preview(&mut p, &job, &params(&fx, &[t], 640, None)));
    let only = result(&preview(
        &mut p,
        &job,
        &params(&fx, &[t], 640, Some(vec![clip])),
    ));
    let none = result(&preview(
        &mut p,
        &job,
        &params(&fx, &[t], 640, Some(vec!["absent".into()])),
    ));
    let (f, o, n) = (&full.frames[0], &only.frames[0], &none.frames[0]);
    assert_eq!(f.plan, o.plan, "one plan, other selections");
    assert_ne!(f.key, o.key);
    let px = |rgba: &[u8], x: u32, y: u32| {
        let i = ((y * OUT.width + x) * 4) as usize;
        rgba[i..i + 4].to_vec()
    };
    let (_, _, full_rgba) = entry(&job, &f.key, &f.file);
    let (_, _, only_rgba) = entry(&job, &o.key, &o.file);
    let (_, _, none_rgba) = entry(&job, &n.key, &n.file);
    assert_eq!(
        px(&full_rgba, 2, 2),
        [0, 0, 0, 255],
        "a full frame is on opaque black"
    );
    assert_eq!(
        px(&only_rgba, 2, 2),
        [0, 0, 0, 0],
        "a layer-only frame is on transparent black"
    );
    assert_eq!(
        px(&only_rgba, 320, 180),
        px(&full_rgba, 320, 180),
        "the layer itself is the full frame's"
    );
    assert_eq!(px(&only_rgba, 320, 180)[3], 255);
    assert!(
        none_rgba.chunks(4).all(|c| c == [0, 0, 0, 0]),
        "an item not in the frame draws nothing"
    );
}

/// A layer at half opacity is drawn on transparent black with partial alpha, written straight:
/// its colour times its alpha is the full frame's premultiplied colour over black (one step of
/// rounding each way, a colour above the alpha clipped to it), through the GPU readback and the
/// WebP. The clipped channels are bounded: at most [`MAX_CLIPPED_PERCENT`] percent of them.
#[test]
fn layers_only_partial_alpha_is_straight() {
    if !gpu_or_skip("layers_only_partial_alpha_is_straight") {
        return;
    }
    let mut fx = Fixture::new();
    for track in &mut fx.project.timelines[0].tracks {
        for item in &mut track.items {
            item.common.opacity = 0.5;
        }
    }
    let t = r("1");
    let clip = fx.plan(t).layers[0].item.clone();
    let mut p = warm_worker();
    let job = fx.job(None);
    let full = result(&preview(&mut p, &job, &params(&fx, &[t], 640, None)));
    let only = result(&preview(
        &mut p,
        &job,
        &params(&fx, &[t], 640, Some(vec![clip])),
    ));
    let (_, _, full_rgba) = entry(&job, &full.frames[0].key, &full.frames[0].file);
    let (_, _, only_rgba) = entry(&job, &only.frames[0].key, &only.frames[0].file);
    let mut partial = 0;
    let mut clipped = 0usize;
    for (o, f) in only_rgba.chunks(4).zip(full_rgba.chunks(4)) {
        let a = u32::from(o[3]);
        assert!((120..=135).contains(&a), "alpha {a} at half opacity");
        partial += 1;
        for c in 0..3 {
            let premultiplied = (u32::from(o[c]) * a + 127) / 255;
            // The fixture's synthetic clip has out-of-gamut YUV: its RGB runs above 1.0 (up to
            // about 1.9× white), so the accumulation holds a colour above its alpha (the full
            // frame over black, up to ~120 levels above it). Straight 8-bit alpha cannot carry
            // it: it clips at the alpha, as the full frame's own clamp at 1.0 does for an opaque
            // one.
            let want = u32::from(f[c]).min(a);
            clipped += usize::from(u32::from(f[c]) > a);
            assert!(
                premultiplied.abs_diff(want) <= 1,
                "straight {} × {a} vs {want}",
                o[c]
            );
        }
    }
    assert_eq!(partial, OUT.width * OUT.height);
    // 4.6% of the channels clip on lavapipe and Metal; more is not out-of-gamut source.
    let channels = only_rgba.len() / 4 * 3;
    assert!(
        clipped * 100 <= channels * MAX_CLIPPED_PERCENT,
        "{clipped} of {channels} channels clipped at the alpha"
    );
}

/// The share of channels [`layers_only_partial_alpha_is_straight`] lets clip, in percent.
const MAX_CLIPPED_PERCENT: usize = 6;

#[test]
fn plan_mismatch_refused() {
    if !gpu_or_skip("plan_mismatch_refused") {
        return;
    }
    let fx = Fixture::new();
    let mut p = warm_worker();
    let mut wrong = params(&fx, &[r("1/2"), r("1")], 640, None);
    wrong.plan_samples[1].blake3 = "0".repeat(64);
    let run = preview(&mut p, &fx.job(None), &wrong);
    assert_eq!(run.error().code, "PLAN_MISMATCH");
    assert_eq!(run.error().details["reason"], "hash");
    assert_eq!(run.items(), ["0"]);
    // A key the host planned for another entry (here another size) is not this frame's.
    let mut moved = params(&fx, &[r("1")], 640, None);
    moved.keys = params(&fx, &[r("1")], 320, None).keys;
    let run = preview(&mut p, &fx.job(None), &moved);
    assert_eq!(run.error().code, "PLAN_MISMATCH");
    assert_eq!(run.error().details["reason"], "cacheKey");
    // The kind's `prepare` hands the samples over as `extra.planSamples`; those win.
    let mut good = params(&fx, &[r("1")], 640, None);
    let samples = std::mem::take(&mut good.plan_samples);
    let job = fx.job(None);
    let mut start = job.start(KIND, serde_json::to_value(&good).unwrap(), GRANTS);
    start.job.extra = Some(serde_json::json!({ "planSamples": samples }));
    p.send(&HostMsg::Start(start));
    assert_eq!(result(&p.drive(no_calls)).frames.len(), 1);
}

/// A cancel that cuts the last frame's decode short (#555; a fake `d3d11va` AV1 session that
/// never answers, as `media_look_cancel.rs`) is the job's `JOB_CANCELLED`: no `Ok` whose frame
/// misses a layer, and no entry written for it (the host commits every key of an `Ok`).
#[test]
fn a_cancel_cutting_a_frame_is_the_jobs_error_and_writes_no_entry() {
    if !gpu_or_skip("a_cancel_cutting_a_frame_is_the_jobs_error_and_writes_no_entry") {
        return;
    }
    let fx = Fixture::new();
    let mut env = media_support::unscaled_worker_env();
    env.push(("FIN_TEST_FAKE_DECODER", "d3d11va:av1:hang".into()));
    let mut p = spawn_with(&["media", "--warm"], &env);
    assert!(p.hello().warm);
    let job = fx.job(None);
    let ps = params(&fx, &[r("1/3")], 960, None);
    let mut start = job.start(KIND, serde_json::to_value(&ps).unwrap(), GRANTS);
    let os = media_support::av1_decoder();
    if os.1 == fin_media::backend::VendorClass::Os {
        start.job.extra = Some(serde_json::json!({
            "avoid": { "decoders": [{ "backend": os.0, "codec": "av1" }] }
        }));
    }
    p.send(&HostMsg::Start(start));
    // Long enough to reach the decode, well inside the session's deadline (120 frames: 4 s).
    std::thread::sleep(std::time::Duration::from_millis(1500));
    p.cancel("j1");
    let run = p.drive(no_calls);
    assert_eq!(run.error().code, "JOB_CANCELLED", "{:?}", run.end);
    assert!(
        !job.out().join(&ps.keys[0]).exists(),
        "no entry for a cut frame"
    );
}

/// #133: `media.hw` of a preview is the decoder that opened, not the first candidate's: a
/// hardware AV1 decoder that fails to open gives way to dav1d (`av1_hw_that_fails_to_open`).
#[test]
fn a_previews_hw_is_the_decoder_that_opened() {
    if !gpu_or_skip("a_previews_hw_is_the_decoder_that_opened") {
        return;
    }
    let (fake, extra) = av1_hw_that_fails_to_open();
    let mut env = worker_env();
    env.push(fake);
    let mut p = spawn_with(&["media", "--warm"], &env);
    assert!(p.hello().warm);
    let fx = Fixture::new();
    let job = fx.job(None);
    let ps = params(&fx, &[r("0")], 640, None);
    let mut start = job.start(KIND, serde_json::to_value(&ps).unwrap(), GRANTS);
    start.diagnostics = true;
    start.job.extra = Some(extra);
    p.send(&HostMsg::Start(start));
    let res = result(&p.drive(no_calls));
    assert!(res.skipped.is_empty(), "{:?}", res.skipped);
    let media = res.stats.media.expect("a media object with diagnostics on");
    assert_eq!(
        (media.codec.as_str(), media.backend.as_str(), media.hw),
        ("av1", "dav1d", false),
        "{media:?}"
    );
}
