//! The compositor for the render worker (Task 8, Decision 3): `Compositor.open(canvasFormat)`
//! opens the browser's WebGPU device (`Gpu::open_web`: the browser picks the adapter) and a
//! compositor on it; `renderReadback(planJson, width, height)` draws a frame plan (the
//! `Session`'s `frameJson`) onto opaque black and reads it back, awaiting the GPU. Image layers'
//! pictures are premultiplied RGBA8 rasters set by asset id (`setPicture`); a layer whose
//! picture is not set is skipped as `LAYER_UNAVAILABLE {reason: notYet, asset}`. Task 9 adds the
//! canvas output and texture pictures. A failure rejects with `{code, message, details, fix?}`;
//! the argument checks and refusals are [`crate::core::compositor`]'s.

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::rc::Rc;

use fin_compositor::wgpu;
use fin_compositor::{Gpu, LayerIssue, Picture, PictureProvider, RgbaColour, RgbaPicture, Skipped};
use fin_core::eval::Layer;
use fin_media::Size;
use js_sys::{Promise, Reflect, Uint8Array};
use serde_json::json;
use wasm_bindgen::prelude::*;
use wasm_bindgen_futures::future_to_promise;

use super::session::throw;
use crate::core::compositor::{self as checks, CanvasFormat};

/// One premultiplied RGBA8 picture.
struct Raster {
    size: Size,
    data: Vec<u8>,
    colour: RgbaColour,
}

/// The pictures set by asset id.
#[derive(Default)]
struct Pictures(BTreeMap<String, Raster>);

impl PictureProvider for Pictures {
    fn picture(&mut self, l: &Layer) -> Result<Picture<'_>, LayerIssue> {
        let asset = l.source.as_ref().map(|s| s.asset.as_str()).unwrap_or("");
        let Some(r) = self.0.get(asset) else {
            return Err(checks::missing_picture(asset));
        };
        Ok(Picture::Rgba(RgbaPicture {
            size: r.size,
            data: &r.data,
            colour: r.colour,
            display: r.size,
        }))
    }
}

struct Inner {
    gpu: Gpu,
    compositor: fin_compositor::Compositor,
    pictures: Pictures,
}

fn busy() -> JsValue {
    throw(&checks::busy())
}

/// The GPU compositor on the browser's WebGPU device. Its state is taken out while a render
/// runs (no borrow is held across an `await`) and put back when it ends: `None` means busy.
#[wasm_bindgen]
pub struct Compositor(Rc<RefCell<Option<Inner>>>);

#[wasm_bindgen]
impl Compositor {
    /// Opens WebGPU for a canvas of `canvas_format` (`bgra8unorm` or `rgba8unorm`) and makes a
    /// compositor on it. `GPU_UNAVAILABLE` when the browser gives no adapter or device.
    pub async fn open(canvas_format_name: String) -> Result<Compositor, JsValue> {
        let format = match checks::canvas_format(&canvas_format_name).map_err(|e| throw(&e))? {
            CanvasFormat::Bgra8Unorm => wgpu::TextureFormat::Bgra8Unorm,
            CanvasFormat::Rgba8Unorm => wgpu::TextureFormat::Rgba8Unorm,
        };
        let gpu = Gpu::open_web(format).await.map_err(|e| throw(&e))?;
        let compositor = fin_compositor::Compositor::new(&gpu);
        Ok(Compositor(Rc::new(RefCell::new(Some(Inner {
            gpu,
            compositor,
            pictures: Pictures::default(),
        })))))
    }

    /// The adapter the browser gave, as JSON (`AdapterSummary`: `vendor` and `device` are often
    /// 0 in a browser, recorded as they are).
    #[wasm_bindgen(js_name = adapterJson)]
    pub fn adapter_json(&self) -> Result<String, JsValue> {
        let held = self.0.borrow();
        let inner = held.as_ref().ok_or_else(busy)?;
        Ok(serde_json::to_string(&inner.gpu.info()).expect("a summary serialises"))
    }

    /// Sets `asset`'s picture: `width × height` premultiplied RGBA8, row-major and tight, in
    /// `colour` (`srgb` or `displayP3`, as `rasterImage` names it).
    #[wasm_bindgen(js_name = setPicture)]
    pub fn set_picture(
        &self,
        asset: String,
        width: u32,
        height: u32,
        colour: &str,
        rgba: Vec<u8>,
    ) -> Result<(), JsValue> {
        let colour = checks::picture_colour(colour).map_err(|e| throw(&e))?;
        checks::picture_size(width, height, rgba.len()).map_err(|e| throw(&e))?;
        let mut held = self.0.borrow_mut();
        let inner = held.as_mut().ok_or_else(busy)?;
        inner.pictures.0.insert(
            asset,
            Raster {
                size: Size::new(width, height),
                data: rgba,
                colour,
            },
        );
        Ok(())
    }

    /// Forgets every picture set.
    #[wasm_bindgen(js_name = clearPictures)]
    pub fn clear_pictures(&self) -> Result<(), JsValue> {
        let mut held = self.0.borrow_mut();
        let inner = held.as_mut().ok_or_else(busy)?;
        inner.pictures.0.clear();
        Ok(())
    }

    /// Renders `plan_json` (a `FramePlan`) at `width × height` onto opaque black and reads it
    /// back: a promise of `{width, height, skipped, readbackMicros, rgba}` (`rgba` a
    /// `Uint8Array`, 8-bit RGBA). One render at a time: another while one runs is `CONFLICT`.
    #[wasm_bindgen(js_name = renderReadback)]
    pub fn render_readback(&self, plan_json: String, width: u32, height: u32) -> Promise {
        let inner = Rc::clone(&self.0);
        future_to_promise(async move {
            let plan = checks::plan(&plan_json).map_err(|e| throw(&e))?;
            let mut taken = inner.borrow_mut().take().ok_or_else(busy)?;
            let out = Size::new(width, height);
            let rendered = taken
                .compositor
                .render_readback(&taken.gpu, &plan, &mut taken.pictures, out)
                .await;
            let micros = taken.compositor.last_readback_micros();
            *inner.borrow_mut() = Some(taken);
            let r = rendered.map_err(|e| throw(&e))?;
            answer(r.size, &r.skipped, micros, &r.rgba8)
        })
    }
}

/// `{width, height, skipped, readbackMicros, rgba}`.
fn answer(size: Size, skipped: &[Skipped], micros: u64, rgba: &[u8]) -> Result<JsValue, JsValue> {
    #[allow(clippy::cast_precision_loss)]
    let meta = json!({
        "width": size.width,
        "height": size.height,
        "skipped": skipped,
        "readbackMicros": micros as f64,
    });
    let o = js_sys::JSON::parse(&meta.to_string())?;
    Reflect::set(&o, &JsValue::from_str("rgba"), &Uint8Array::from(rgba))?;
    Ok(o)
}
