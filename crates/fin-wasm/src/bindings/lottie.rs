//! The Lottie exports of the main build (Task 17, Decision 19): thin wrappers over
//! [`crate::core::lottie_frame`] for the Lottie worker, which hands their answers to
//! dotlottie-web. Plans and pins arrive as JSON (`Layer.graphic`, `project.fonts`); a size is a
//! plain `{width, height}`; a refusal is thrown as the core error's `{code, message, details,
//! fix?}`.

use std::collections::BTreeMap;

use fin_core::eval::GraphicPlan;
use fin_core::{CoreError, Fonts};
use fin_media::Size;
use fin_media::jobs::{TemplateChecked, TemplateSizeRefusal};
use js_sys::{Array, Object, Reflect, Uint8Array};
use serde_json::json;
use wasm_bindgen::prelude::*;

use super::fonts::FetchedFonts;
use super::session::throw;
use crate::core::lottie_frame;

fn parsed<T: serde::de::DeserializeOwned>(what: &str, text: &str) -> Result<T, JsValue> {
    serde_json::from_str(text).map_err(|e| {
        throw(
            &CoreError::new("INVALID_REQUEST", format!("the {what} is not valid: {e}"))
                .with_details(json!({ "field": what })),
        )
    })
}

fn size_obj(s: Size) -> Result<JsValue, JsValue> {
    let o = Object::new();
    Reflect::set(&o, &"width".into(), &s.width.into())?;
    Reflect::set(&o, &"height".into(), &s.height.into())?;
    Ok(o.into())
}

fn size_of(v: &JsValue) -> Result<Size, JsValue> {
    let side = |k: &str| -> Result<u32, JsValue> {
        let n = Reflect::get(v, &k.into())?.as_f64().unwrap_or(-1.0);
        if n >= 1.0 && n <= f64::from(u32::MAX) && n.fract() == 0.0 {
            Ok(n as u32)
        } else {
            Err(throw(
                &CoreError::new(
                    "INVALID_REQUEST",
                    "a raster size is whole pixels, at least 1",
                )
                .with_details(json!({ "field": "raster" })),
            ))
        }
    };
    Ok(Size::new(side("width")?, side("height")?))
}

/// A Lottie template, opened from its dotLottie file.
#[wasm_bindgen]
pub struct LottieTemplate(lottie_frame::LottieTemplate);

#[wasm_bindgen]
impl LottieTemplate {
    /// Opens the dotLottie file `bytes` (`UNSUPPORTED_CONTAINER`, `TEMPLATE_INVALID`,
    /// `MEDIA_LIMIT` refused).
    #[wasm_bindgen(constructor)]
    pub fn new(bytes: &[u8]) -> Result<LottieTemplate, JsValue> {
        lottie_frame::LottieTemplate::open(bytes)
            .map(LottieTemplate)
            .map_err(|e| throw(&e))
    }

    /// Whether a `media.templateVerdict` pass of `side` (the largest class with a kept pass) and
    /// `refused_side`/`refused_reason` (its smallest kept refusal, if any) covers `raster`; else
    /// throws the look's `TEMPLATE_INVALID {reason, side}` or `TEMPLATE_UNCHECKED {reason:
    /// sizeUnchecked, side}`.
    #[wasm_bindgen(js_name = sizeGate)]
    pub fn size_gate(
        &self,
        raster: JsValue,
        side: u32,
        refused_side: Option<u32>,
        refused_reason: Option<String>,
    ) -> Result<(), JsValue> {
        let checked = TemplateChecked {
            fingerprint: String::new(),
            blake3: String::new(),
            side,
            refused: refused_side.map(|side| TemplateSizeRefusal {
                side,
                reason: refused_reason.unwrap_or_default(),
            }),
        };
        lottie_frame::size_gate(size_of(&raster)?, &checked).map_err(|e| throw(&e))
    }

    /// The composition's size.
    pub fn intrinsic(&self) -> Result<JsValue, JsValue> {
        size_obj(self.0.intrinsic())
    }

    /// The ladder size of the layer's effective `scale`.
    #[wasm_bindgen(js_name = rasterSize)]
    pub fn raster_size(&self, scale: f64) -> Result<JsValue, JsValue> {
        size_obj(self.0.raster_size(scale))
    }

    /// The frame of `graphic` (JSON) in a template of `total` frames.
    pub fn frame(&self, graphic: &str, total: f64) -> Result<u32, JsValue> {
        let g: GraphicPlan = parsed("graphic", graphic)?;
        Ok(self.0.frame(&g, total as f32))
    }

    /// The image slots `graphic` sets: `[[slot, asset], …]`.
    #[wasm_bindgen(js_name = imageAssets)]
    pub fn image_assets(&self, graphic: &str) -> Result<Array, JsValue> {
        let g: GraphicPlan = parsed("graphic", graphic)?;
        Ok(self
            .0
            .image_assets(&g)
            .into_iter()
            .map(|(slot, asset)| Array::of2(&slot.into(), &asset.into()))
            .collect())
    }

    /// One frame of `graphic` at `raster` within one budget (`core::lottie_frame::prepare_frame`):
    /// `{load?: string, slots: "keep" | "clear" | {set: string}}`, or with `error` (the refusal,
    /// as thrown elsewhere) in place of `slots` when the frame is refused after `load`. A refusal
    /// before anything to load is thrown. `images` is a `Map` of asset id to bytes.
    #[wasm_bindgen(js_name = prepareFrame)]
    pub fn prepare_frame(
        &mut self,
        graphic: &str,
        raster: JsValue,
        pins: &str,
        fonts: &FetchedFonts,
        images: &js_sys::Map,
    ) -> Result<JsValue, JsValue> {
        let g: GraphicPlan = parsed("graphic", graphic)?;
        let pins: Fonts = parsed("pins", pins)?;
        let mut bytes = BTreeMap::new();
        for entry in images.entries() {
            let pair = Array::from(&entry?);
            if let Some(k) = pair.get(0).as_string() {
                bytes.insert(k, Uint8Array::new(&pair.get(1)).to_vec());
            }
        }
        let w = self
            .0
            .prepare_frame(&g, size_of(&raster)?, &pins, &fonts.0, &bytes)
            .map_err(|e| throw(&e))?;
        let o = Object::new();
        if let Some(body) = w.load {
            let text = std::str::from_utf8(&body).map_err(|_| {
                throw(&CoreError::new(
                    "INTERNAL",
                    "an instantiated template is not UTF-8",
                ))
            })?;
            Reflect::set(&o, &"load".into(), &text.into())?;
        }
        match w.slots {
            Ok(None) => Reflect::set(&o, &"slots".into(), &"keep".into())?,
            Ok(Some(None)) => Reflect::set(&o, &"slots".into(), &"clear".into())?,
            Ok(Some(Some(doc))) => {
                let set = Object::new();
                Reflect::set(&set, &"set".into(), &doc.into())?;
                Reflect::set(&o, &"slots".into(), &set)?
            }
            Err(e) => Reflect::set(&o, &"error".into(), &throw(&e))?,
        };
        Ok(o.into())
    }

    /// The template dotlottie-web holds is gone (its load failed): the next frame loads it again.
    pub fn forget(&mut self) {
        self.0.forget();
    }
}
