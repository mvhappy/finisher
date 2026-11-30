//! The compositor for the render worker (Task 8, Decision 3): `Compositor.open(canvasFormat)`
//! opens the browser's WebGPU device (`Gpu::open_web`: the browser picks the adapter) and a
//! compositor on it; `renderReadback(planJson, width, height)` draws a frame plan (the
//! `Session`'s `frameJson`) onto opaque black and reads it back, awaiting the GPU. Image layers'
//! pictures are premultiplied RGBA8 rasters set by asset id (`setPicture`); a layer whose
//! picture is not set is skipped as `LAYER_UNAVAILABLE {reason: notYet, asset}`.
//!
//! Task 9 (Decisions 4, 5): `attachCanvas(offscreenCanvas)` makes the worker's canvas the
//! compositor's surface (the open format, `alphaMode: opaque`) and `renderToCanvas(planJson)`
//! draws a plan onto it at the canvas's size and presents it. Pictures already on the GPU:
//! `importVideoFrame` and `importBitmap` copy a `VideoFrame` or an `ImageBitmap` with
//! `copyExternalImageToTexture` (the `external` ingest), `importTexture` takes a texture the page
//! made on `device()` and wrote (a Lottie frame, `lottie/upload.ts`: straight alpha, premultiplied
//! in the shader); `setFrame` takes `VideoFrame.copyTo`'s planes (the `planes` ingest, native's
//! YUV path). `warm()` builds every pipeline the player reaches (`Compositor::warm_web`). A
//! failure rejects with `{code, message, details, fix?}`; the argument checks and refusals are
//! [`crate::core::compositor`]'s.
//!
//! Composite GPU time (#860): `setGpuTiming(true)` where the adapter offers `timestamp-query`,
//! then `takeGpuTimes()` (fin-compositor `timing.rs`).
//!
//! Captions (#860): `setCaptionFonts(fonts)` gives the compositor the render worker's fetched
//! fonts, `setCaptions(requestsJson)` the drawn plan's caption requests (the session's
//! `captionRequestsJson(planJson)`); each measured caption layer is then drawn from them
//! ([`crate::core::captions`]).

use std::cell::RefCell;
use std::rc::Rc;

use fin_compositor::wgpu;
use fin_compositor::{Canvas, Gpu, RgbaColour, Skipped};
use fin_media::Size;
use js_sys::{Promise, Reflect, Uint8Array};
use serde_json::json;
use wasm_bindgen::prelude::*;
use wasm_bindgen_futures::future_to_promise;

use super::fonts::FetchedFonts;
use super::pictures::{Held, Pictures};
use super::session::throw;
use crate::core::captions;
use crate::core::compositor::{self as checks, CanvasFormat};

struct Inner {
    gpu: Gpu,
    compositor: fin_compositor::Compositor,
    pictures: Pictures,
    canvas: Option<Canvas>,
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
            canvas: None,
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
        inner.pictures.insert(
            asset,
            Held::Raster {
                size: Size::new(width, height),
                data: rgba,
                colour,
            },
        );
        Ok(())
    }

    /// Sets `asset`'s picture to a decoded frame's planes as `VideoFrame.copyTo` wrote them into
    /// `data` (`layout_json` its `PlaneLayout[]`): `format` `I420` or `NV12`, `width × height`
    /// coded, `colour_json` the proxy's `ColourTags`, shown at `display_width × display_height`
    /// (the original's display size; `0 × 0`: its own). The `planes` ingest: native's YUV path.
    #[wasm_bindgen(js_name = setFrame)]
    #[allow(clippy::too_many_arguments)]
    pub fn set_frame(
        &self,
        asset: String,
        format: &str,
        width: u32,
        height: u32,
        data: Vec<u8>,
        layout_json: &str,
        colour_json: &str,
        display_width: u32,
        display_height: u32,
    ) -> Result<(), JsValue> {
        let format = checks::pixel_format(format).map_err(|e| throw(&e))?;
        let size = checks::picture_dims("size", width, height).map_err(|e| throw(&e))?;
        let display =
            checks::display_or(size, display_width, display_height).map_err(|e| throw(&e))?;
        let planes =
            checks::planes(format, size, data.len(), layout_json).map_err(|e| throw(&e))?;
        let colour = checks::colour_tags(colour_json).map_err(|e| throw(&e))?;
        let mut held = self.0.borrow_mut();
        let inner = held.as_mut().ok_or_else(busy)?;
        inner.pictures.insert(
            asset,
            Held::Frame {
                format,
                size,
                display,
                data,
                planes,
                colour,
            },
        );
        Ok(())
    }

    /// Copies `frame` into `key`'s picture with `copyExternalImageToTexture` (the `external`
    /// ingest, Decision 4: the browser converts YUV to sRGB-encoded RGB; opaque), at its display
    /// size, shown at `display_width × display_height` (`0 × 0`: its own). A promise that settles
    /// once the copy's validation scope has answered: a copy the browser threw on or left invalid
    /// rejects with `INTERNAL {where: copyExternalImageToTexture, error}` and sets nothing. The
    /// caller closes the frame once it has settled.
    #[wasm_bindgen(js_name = importVideoFrame)]
    pub fn import_video_frame(
        &self,
        key: String,
        frame: web_sys::VideoFrame,
        display_width: u32,
        display_height: u32,
    ) -> Promise {
        let size = checks::picture_dims("size", frame.display_width(), frame.display_height());
        self.import_external(
            key,
            frame.into(),
            size,
            Ok(RgbaColour::Rec709Encoded),
            display_width,
            display_height,
        )
    }

    /// Copies `bitmap` into `key`'s picture with `copyExternalImageToTexture`, premultiplied
    /// (`premultipliedAlpha: true`) in `colour` (`srgb` or `displayP3`: the destination colour
    /// space), shown at `display_width × display_height` (`0 × 0`: its own); settles as
    /// [`Self::import_video_frame`] does.
    #[wasm_bindgen(js_name = importBitmap)]
    pub fn import_bitmap(
        &self,
        key: String,
        bitmap: web_sys::ImageBitmap,
        colour: &str,
        display_width: u32,
        display_height: u32,
    ) -> Promise {
        let colour = checks::picture_colour(colour);
        let size = checks::picture_dims("size", bitmap.width(), bitmap.height());
        self.import_external(
            key,
            bitmap.into(),
            size,
            colour,
            display_width,
            display_height,
        )
    }

    fn import_external(
        &self,
        key: String,
        source: JsValue,
        size: Result<Size, fin_core::CoreError>,
        colour: Result<RgbaColour, fin_core::CoreError>,
        display_width: u32,
        display_height: u32,
    ) -> Promise {
        let inner = Rc::clone(&self.0);
        future_to_promise(async move {
            let size = size.map_err(|e| throw(&e))?;
            let colour = colour.map_err(|e| throw(&e))?;
            let display =
                checks::display_or(size, display_width, display_height).map_err(|e| throw(&e))?;
            // Taken out while the scope is awaited, as a render is: no other call pushes a scope
            // between this one's push and pop.
            let mut taken = inner.borrow_mut().take().ok_or_else(busy)?;
            let texture = taken.pictures.external_target(taken.gpu.device(), size);
            let space = match colour {
                RgbaColour::Rec709Encoded => "srgb",
                RgbaColour::DisplayP3Encoded => "display-p3",
            };
            let scope = taken
                .gpu
                .device()
                .push_error_scope(wgpu::ErrorFilter::Validation);
            let thrown = copy_external(&taken.gpu, &source, &texture, size, space);
            let caught = scope.pop().await;
            let failed = match (thrown, caught) {
                (Err(why), _) => Some(why),
                (Ok(()), Some(e)) => Some(e.to_string()),
                (Ok(()), None) => None,
            };
            if let Some(why) = failed {
                texture.destroy();
                taken.pictures.remove(&key);
                *inner.borrow_mut() = Some(taken);
                return Err(throw(&checks::external_copy_failed(&why)));
            }
            taken.pictures.insert(
                key,
                Held::Texture {
                    texture,
                    size,
                    display,
                    colour,
                    premultiplied: true,
                    owned: true,
                },
            );
            *inner.borrow_mut() = Some(taken);
            Ok(JsValue::UNDEFINED)
        })
    }

    /// Sets `key`'s picture to `texture`, a `GPUTexture` the page made on [`Self::device`] and
    /// wrote: a Lottie frame (`lottie/upload.ts`), straight (`premultiplied: false`,
    /// premultiplied in the shader) and `srgb`. The texture itself must be `width × height`,
    /// `rgba8unorm` and sampled (`TEXTURE_BINDING`): read off the `GPUTexture`, since wgpu takes
    /// a wrapped texture's metadata from the descriptor it is given (`INVALID_ARGUMENT {field:
    /// texture, value}`, `UNSUPPORTED_PIXEL_FORMAT`; nothing is set). Shown at `display_width ×
    /// display_height` (`0 × 0`: its own). The page keeps the texture alive while it is set; it
    /// is never destroyed here.
    #[wasm_bindgen(js_name = importTexture)]
    #[allow(clippy::too_many_arguments)]
    pub fn import_texture(
        &self,
        key: String,
        texture: JsValue,
        width: u32,
        height: u32,
        display_width: u32,
        display_height: u32,
        colour: &str,
        premultiplied: bool,
    ) -> Result<(), JsValue> {
        let colour = checks::picture_colour(colour).map_err(|e| throw(&e))?;
        let size = checks::picture_dims("size", width, height).map_err(|e| throw(&e))?;
        let display =
            checks::display_or(size, display_width, display_height).map_err(|e| throw(&e))?;
        let number = |k: &str| {
            Reflect::get(&texture, &JsValue::from_str(k))
                .ok()
                .and_then(|v| v.as_f64())
                .unwrap_or(0.0)
        };
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        let (got_w, got_h, usage) = (
            number("width") as u32,
            number("height") as u32,
            number("usage") as u32,
        );
        let format = Reflect::get(&texture, &JsValue::from_str("format"))
            .ok()
            .and_then(|v| v.as_string())
            .unwrap_or_default();
        checks::page_texture(size, got_w, got_h, &format, usage).map_err(|e| throw(&e))?;
        let mut held = self.0.borrow_mut();
        let inner = held.as_mut().ok_or_else(busy)?;
        let texture = inner.gpu.device().create_texture_from_webgpu_handle(
            texture.unchecked_into(),
            &wgpu::TextureDescriptor {
                label: Some("page picture"),
                size: wgpu::Extent3d {
                    width,
                    height,
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: wgpu::TextureFormat::Rgba8Unorm,
                usage: wgpu::TextureUsages::from_bits_truncate(usage),
                view_formats: &[],
            },
            None,
        );
        inner.pictures.insert(
            key,
            Held::Texture {
                texture,
                size,
                display,
                colour,
                premultiplied,
                owned: false,
            },
        );
        Ok(())
    }

    /// Forgets `key`'s picture: the layer it was set for draws nothing (its skip, review B2).
    #[wasm_bindgen(js_name = removePicture)]
    pub fn remove_picture(&self, key: &str) -> Result<(), JsValue> {
        let mut held = self.0.borrow_mut();
        let inner = held.as_mut().ok_or_else(busy)?;
        inner.pictures.remove(key);
        Ok(())
    }

    /// The `GPUDevice` the compositor draws with: the page makes the textures it passes to
    /// [`Self::import_texture`] on it.
    pub fn device(&self) -> Result<JsValue, JsValue> {
        let held = self.0.borrow();
        let inner = held.as_ref().ok_or_else(busy)?;
        let device = inner.gpu.device().as_webgpu().ok_or_else(|| {
            throw(&fin_core::CoreError::new(
                "INTERNAL",
                "the compositor's device is not WebGPU's",
            ))
        })?;
        Ok(JsValue::from(device.clone()))
    }

    /// Makes `canvas` (the render worker's transferred `OffscreenCanvas`) the compositor's
    /// surface, in the format it was opened for, `alphaMode: opaque`. Its owner sizes it.
    #[wasm_bindgen(js_name = attachCanvas)]
    pub fn attach_canvas(&self, canvas: web_sys::OffscreenCanvas) -> Result<(), JsValue> {
        let mut held = self.0.borrow_mut();
        let inner = held.as_mut().ok_or_else(busy)?;
        inner.canvas = Some(Canvas::new(&inner.gpu, canvas).map_err(|e| throw(&e))?);
        Ok(())
    }

    /// Caption layers are shaped and drawn with `fonts` (the pinned files the render worker
    /// fetched) from now on; a copy is kept (the bytes are shared), so the JS object stays the
    /// caller's to add to and set again.
    #[wasm_bindgen(js_name = setCaptionFonts)]
    pub fn set_caption_fonts(&self, fonts: &FetchedFonts) -> Result<(), JsValue> {
        let mut held = self.0.borrow_mut();
        let inner = held.as_mut().ok_or_else(busy)?;
        inner.pictures.captions.set_fonts(fonts.0.clone());
        Ok(())
    }

    /// The caption requests of the plan drawn next, by item: the session's
    /// `captionRequestsJson(planJson)` for that plan (`INVALID_FORMAT {what: captionRequests}`;
    /// nothing changes). A measured caption with no request draws nothing (`LAYER_UNAVAILABLE
    /// {reason: notYet}`).
    #[wasm_bindgen(js_name = setCaptions)]
    pub fn set_captions(&self, requests_json: &str) -> Result<(), JsValue> {
        let requests = captions::parse_requests(requests_json).map_err(|e| throw(&e))?;
        let mut held = self.0.borrow_mut();
        let inner = held.as_mut().ok_or_else(busy)?;
        inner.pictures.captions.set_requests(requests);
        Ok(())
    }

    /// Times each frame's composite on the GPU from now on (`on`), or none (#860, spec §14):
    /// `undefined` once on, else why it cannot be (`noTimestampQuery`: the adapter offers no
    /// `timestamp-query`). Off by default: an untimed frame costs nothing more.
    #[wasm_bindgen(js_name = setGpuTiming)]
    pub fn set_gpu_timing(&self, on: bool) -> Result<Option<String>, JsValue> {
        let mut held = self.0.borrow_mut();
        let inner = held.as_mut().ok_or_else(busy)?;
        Ok(inner
            .compositor
            .set_gpu_timing(&inner.gpu, on)
            .err()
            .map(String::from))
    }

    /// The composite GPU times (ms) landed since the last call, as a `Float64Array`; the frames
    /// done since are resolved, their times landing for a later call.
    #[wasm_bindgen(js_name = takeGpuTimes)]
    pub fn take_gpu_times(&self) -> Result<Vec<f64>, JsValue> {
        let mut held = self.0.borrow_mut();
        let inner = held.as_mut().ok_or_else(busy)?;
        Ok(inner.compositor.take_gpu_times(&inner.gpu))
    }

    /// Forgets every picture set (and destroys the textures made for external copies).
    #[wasm_bindgen(js_name = clearPictures)]
    pub fn clear_pictures(&self) -> Result<(), JsValue> {
        let mut held = self.0.borrow_mut();
        let inner = held.as_mut().ok_or_else(busy)?;
        inner.pictures.clear();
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
            taken.pictures.captions.nest(plan.resolution, out);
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

    /// Draws `plan_json` onto the attached canvas at its size (opaque black first) and presents
    /// it: a promise of `{width, height, skipped, micros}`. `INVALID_ARGUMENT {field: canvas}`
    /// before `attachCanvas`; one render at a time (`CONFLICT`).
    #[wasm_bindgen(js_name = renderToCanvas)]
    pub fn render_to_canvas(&self, plan_json: String) -> Promise {
        let inner = Rc::clone(&self.0);
        future_to_promise(async move {
            let plan = checks::plan(&plan_json).map_err(|e| throw(&e))?;
            let mut taken = inner.borrow_mut().take().ok_or_else(busy)?;
            let rendered = draw_on_canvas(&mut taken, &plan).await;
            *inner.borrow_mut() = Some(taken);
            drawn(&rendered.map_err(|e| throw(&e))?)
        })
    }

    /// Builds and draws with every pipeline the player reaches (`Compositor::warm_web`): a
    /// promise of the number built so far.
    pub fn warm(&self) -> Promise {
        let inner = Rc::clone(&self.0);
        future_to_promise(async move {
            let mut taken = inner.borrow_mut().take().ok_or_else(busy)?;
            let format = taken
                .gpu
                .canvas_format()
                .unwrap_or(wgpu::TextureFormat::Bgra8Unorm);
            let warmed = taken.compositor.warm_web(&taken.gpu, format).await;
            *inner.borrow_mut() = Some(taken);
            #[allow(clippy::cast_precision_loss)]
            Ok(JsValue::from_f64(warmed.map_err(|e| throw(&e))? as f64))
        })
    }
}

/// `queue.copyExternalImageToTexture(source → texture, size)`, premultiplied, in `space`, called
/// on the browser's queue directly: wgpu's WebGPU backend unwraps the call's exception (a closed
/// frame, a source the browser refuses), which would abort the module; here it is the cause, as
/// text, for [`checks::external_copy_failed`].
fn copy_external(
    gpu: &Gpu,
    source: &JsValue,
    texture: &wgpu::Texture,
    size: Size,
    space: &str,
) -> Result<(), String> {
    let (Some(queue), Some(dest)) = (gpu.queue().as_webgpu(), texture.as_webgpu()) else {
        return Err("not WebGPU's queue".into());
    };
    let why = |e: JsValue| {
        Reflect::get(&e, &JsValue::from_str("message"))
            .ok()
            .and_then(|m| m.as_string())
            .unwrap_or_else(|| format!("{e:?}"))
    };
    let set = |o: &js_sys::Object, k: &str, v: &JsValue| {
        Reflect::set(o, &JsValue::from_str(k), v)
            .map(|_| ())
            .map_err(why)
    };
    let src = js_sys::Object::new();
    set(&src, "source", source)?;
    let dst = js_sys::Object::new();
    set(&dst, "texture", dest)?;
    set(&dst, "colorSpace", &JsValue::from_str(space))?;
    set(&dst, "premultipliedAlpha", &JsValue::TRUE)?;
    let extent = js_sys::Object::new();
    set(&extent, "width", &JsValue::from(size.width))?;
    set(&extent, "height", &JsValue::from(size.height))?;
    let call: js_sys::Function =
        Reflect::get(queue, &JsValue::from_str("copyExternalImageToTexture"))
            .map_err(why)?
            .dyn_into()
            .map_err(|_| "the queue has no copyExternalImageToTexture".to_string())?;
    call.call3(queue, &src, &dst, &extent).map_err(why)?;
    Ok(())
}

/// The canvas's next texture drawn and presented.
async fn draw_on_canvas(
    inner: &mut Inner,
    plan: &fin_core::eval::FramePlan,
) -> Result<fin_compositor::RenderReport, fin_core::CoreError> {
    let canvas = inner.canvas.as_mut().ok_or_else(checks::no_canvas)?;
    let target = canvas.current(&inner.gpu)?;
    let out = Size::new(target.texture.width(), target.texture.height());
    inner.pictures.captions.nest(plan.resolution, out);
    let report = inner
        .compositor
        .render_to_canvas(&inner.gpu, plan, &mut inner.pictures, &target)
        .await?;
    inner.gpu.queue().present(target);
    Ok(report)
}

/// `{width, height, skipped, micros}` of a frame drawn onto the canvas.
fn drawn(r: &fin_compositor::RenderReport) -> Result<JsValue, JsValue> {
    #[allow(clippy::cast_precision_loss)]
    let meta = json!({
        "width": r.size.width,
        "height": r.size.height,
        "skipped": r.skipped,
        "micros": r.micros as f64,
    });
    js_sys::JSON::parse(&meta.to_string())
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
