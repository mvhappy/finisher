//! The CPU reference in the page, beside the GPU (6F Task 21, feature `parity`: the harness's
//! build alone, `scripts/build-wasm.mjs --parity`, never in `dist/`). `Parity.open(blob)` opens
//! the browser's WebGPU device and a compositor on it and keeps a parity recording's byte blob;
//! `load(picturesJson)` takes one case's recorded pictures ([`crate::core::parity::Replay`]);
//! `reference(planJson, width, height, start)` renders the plan with the CPU reference compiled
//! to wasm, and `gpu(…)` with the WebGPU compositor (a promise), each from those pictures, so
//! they compare like with like (spec §13.2: T1 is GPU against the reference of the same plan and
//! source pixels, computed in the same page). Video pictures are planes, so the GPU reads them
//! through the YUV ingest native uses. `parityT1(a, b)` is `fin_compositor::compare`'s T1;
//! `readIdY(y, width, height)` reads a frame id from a tight Y plane (`fin_media::frame_id`).

use std::cell::RefCell;
use std::rc::Rc;

use fin_compositor::{Gpu, Skipped, Start, compare, reference, wgpu};
use fin_core::CoreError;
use fin_media::Size;
use js_sys::{Promise, Reflect, Uint8Array};
use serde_json::{Value, json};
use wasm_bindgen::prelude::*;
use wasm_bindgen_futures::future_to_promise;

use super::session::throw;
use crate::core::compositor::{self as checks};
use crate::core::parity::Replay;

struct Inner {
    gpu: Gpu,
    compositor: fin_compositor::Compositor,
    blob: Vec<u8>,
    replay: Replay,
}

/// The GPU and the CPU reference over one case's recorded pictures. The state is taken out while
/// a GPU render runs (no borrow across an `await`): `None` means busy (`CONFLICT`).
#[wasm_bindgen]
pub struct Parity(Rc<RefCell<Option<Inner>>>);

fn busy() -> JsValue {
    throw(&checks::busy())
}

fn start_of(s: &str) -> Result<Start, JsValue> {
    match s {
        "opaqueBlack" => Ok(Start::OpaqueBlack),
        "transparent" => Ok(Start::Transparent),
        other => Err(throw(
            &CoreError::new(
                "INVALID_ARGUMENT",
                format!("start {other:?} is not opaqueBlack or transparent"),
            )
            .with_details(json!({ "field": "start", "value": other })),
        )),
    }
}

/// `[item, code, reason]` of each skip (`""` without a reason), as the corpus records them.
fn skips(s: &[Skipped]) -> Value {
    s.iter()
        .map(|k| {
            json!([
                k.item,
                k.code,
                k.details["reason"].as_str().unwrap_or_default()
            ])
        })
        .collect()
}

/// `{skipped, missed, rgba}` (and `blake3` for the reference).
fn rendered(
    skipped: &[Skipped],
    missed: &[String],
    rgba: &[u8],
    hash: bool,
) -> Result<JsValue, JsValue> {
    let mut meta = json!({ "skipped": skips(skipped), "missed": missed });
    if hash {
        meta["blake3"] = json!(blake3::hash(rgba).to_hex().to_string());
    }
    let o = js_sys::JSON::parse(&meta.to_string())?;
    Reflect::set(&o, &JsValue::from_str("rgba"), &Uint8Array::from(rgba))?;
    Ok(o)
}

#[wasm_bindgen]
impl Parity {
    /// Opens WebGPU (`rgba8unorm` output; nothing is drawn to a canvas) and keeps `blob`.
    pub async fn open(blob: Vec<u8>) -> Result<Parity, JsValue> {
        let gpu = Gpu::open_web(wgpu::TextureFormat::Rgba8Unorm)
            .await
            .map_err(|e| throw(&e))?;
        let compositor = fin_compositor::Compositor::new(&gpu);
        Ok(Parity(Rc::new(RefCell::new(Some(Inner {
            gpu,
            compositor,
            blob,
            replay: Replay::default(),
        })))))
    }

    /// The adapter the browser gave, as JSON.
    #[wasm_bindgen(js_name = adapterJson)]
    pub fn adapter_json(&self) -> Result<String, JsValue> {
        let held = self.0.borrow();
        let inner = held.as_ref().ok_or_else(busy)?;
        Ok(serde_json::to_string(&inner.gpu.info()).expect("a summary serialises"))
    }

    /// Takes one case's recorded pictures (its `pictures`, as JSON) over the blob.
    pub fn load(&self, pictures_json: &str) -> Result<(), JsValue> {
        let mut held = self.0.borrow_mut();
        let inner = held.as_mut().ok_or_else(busy)?;
        inner.replay = Replay::new(pictures_json, &inner.blob).map_err(|e| throw(&e))?;
        Ok(())
    }

    /// The CPU reference's render of `plan_json` at `width × height` from `start`:
    /// `{rgba, blake3, skipped, missed}`.
    pub fn reference(
        &self,
        plan_json: &str,
        width: u32,
        height: u32,
        start: &str,
    ) -> Result<JsValue, JsValue> {
        let plan = checks::plan(plan_json).map_err(|e| throw(&e))?;
        let start = start_of(start)?;
        let mut held = self.0.borrow_mut();
        let inner = held.as_mut().ok_or_else(busy)?;
        inner.replay.clear_missed();
        let r = reference::render_with(&plan, &mut inner.replay, Size::new(width, height), start);
        rendered(&r.skipped, inner.replay.missed(), &r.rgba8, true)
    }

    /// The WebGPU compositor's render of the same: a promise of `{rgba, skipped, missed}`.
    pub fn gpu(&self, plan_json: String, width: u32, height: u32, start: String) -> Promise {
        let inner = Rc::clone(&self.0);
        future_to_promise(async move {
            let plan = checks::plan(&plan_json).map_err(|e| throw(&e))?;
            let start = start_of(&start)?;
            let mut taken = inner.borrow_mut().take().ok_or_else(busy)?;
            taken.replay.clear_missed();
            let out = Size::new(width, height);
            let r = taken
                .compositor
                .render_readback_with(&taken.gpu, &plan, &mut taken.replay, out, start)
                .await;
            let missed = taken.replay.missed().to_vec();
            *inner.borrow_mut() = Some(taken);
            let r = r.map_err(|e| throw(&e))?;
            rendered(&r.skipped, &missed, &r.rgba8, false)
        })
    }
}

/// T1 of two RGBA8 images (`fin_compositor::compare`): `{psnr, maxAbs, over2, passes}`; `psnr`
/// is `Infinity` for equal images.
#[wasm_bindgen(js_name = parityT1)]
pub fn parity_t1(a: &[u8], b: &[u8]) -> Result<JsValue, JsValue> {
    let t = compare::t1(a, b);
    let o = js_sys::Object::new();
    Reflect::set(&o, &"psnr".into(), &JsValue::from_f64(t.psnr))?;
    Reflect::set(&o, &"maxAbs".into(), &JsValue::from(t.max_abs))?;
    Reflect::set(&o, &"over2".into(), &JsValue::from_f64(t.over_2))?;
    Reflect::set(
        &o,
        &"passes".into(),
        &JsValue::from_bool(compare::passes(&t)),
    )?;
    Ok(o.into())
}

/// The frame id coded in a tight Y plane of `width × height`, or `undefined`.
#[wasm_bindgen(js_name = readIdY)]
pub fn read_id_y(y: &[u8], width: u32, height: u32) -> Option<u32> {
    fin_media::frame_id::read_id_y(y, width, height)
}
