//! `Compositor::warm` (sp6 §26.7 answer 8): a few tiny synthetic renders and scales that build
//! and draw with every pipeline a look, a proxy or a thumbnail reaches with the default (fused)
//! blends: the video and RGBA ingests, the blend modes, a transition, the effect stages
//! (`colorAdjust`, `lut`, `blur`), masks (the matte stage), an adjustment layer (masked too),
//! a nested group and a blended clip (6D). `media.shaderCache` runs it with Mesa's single-file
//! shader cache pointed at its job's `out/`, so the driver's compiled pipelines (and the
//! draw-time variants a software rasteriser such as llvmpipe compiles) land in a Fossilize
//! database `finisherd` shares, read-only, with confined workers. Nothing it draws is kept.
//!
//! `Compositor::warm_web` (6F Task 9) is the browser player's: the same plans through the async
//! driver (read back and drawn onto a texture of the canvas's format, so the canvas's output
//! pass is built too) and a straight-alpha texture picture (a Lottie frame's ingest); no scales,
//! which the browser never makes.

use std::sync::Arc;

use fin_core::eval::{FramePlan, ItemKind, Layer, MaskPlan};
use fin_core::{CoreError, Rational};
use fin_media::{ColourTags, PixelFormat, Range, Rotation, Size};
use serde_json::{Value, json};

use crate::accum::Start;
use crate::blend;
use crate::device::Gpu;
use crate::gpu::Compositor;
use crate::picture::{
    FramePair, Picture, PictureProvider, RgbaColour, RgbaPicture, TexturePicture,
};
use crate::source::{LayerIssue, SourceFrame};
use crate::stages::{Lut3d, MattePicture};

/// The synthetic pictures' sizes. A software rasteriser (llvmpipe) keys some of the code it
/// compiles at draw time on the sizes of what it samples and draws into, so the warm draws at
/// the sizes the product does: a small source, and a 1080p one (originals and `1080` proxies).
const SRCS: [Size; 2] = [Size::new(320, 180), Size::new(1920, 1080)];
/// The renders' outputs: a thumbnail-sized one (the mip levels are built and sampled), a
/// preview's and a full-size look's.
const OUTS: [Size; 3] = [Size::new(16, 9), Size::new(640, 360), Size::new(1920, 1080)];
/// The scales' outputs (even, as NV12 wants): a thumbnail's and the `540` proxy's.
const SCALED: [Size; 2] = [Size::new(256, 144), Size::new(960, 540)];

/// The three 4:2:0 layouts the compositor ingests, by asset name.
const FORMATS: [(&str, PixelFormat); 3] = [
    ("i420", PixelFormat::I420),
    ("nv12", PixelFormat::Nv12),
    ("p010", PixelFormat::P010),
];

/// Flat mid-grey planes of one size in each layout, a raster of that size and a LUT.
struct Pictures {
    size: Size,
    i420: [Vec<u8>; 3],
    nv12: [Vec<u8>; 2],
    p010: [Vec<u8>; 2],
    /// Premultiplied RGBA8, half transparent.
    rgba: Vec<u8>,
    lut: Arc<Lut3d>,
    /// A matte of the picture's size, a horizontal ramp.
    matte: Arc<MattePicture>,
    /// When set, image layers get this straight-alpha texture of `rgba` (`warm_web`).
    straight: Option<wgpu::Texture>,
}

impl Pictures {
    fn new(size: Size) -> Pictures {
        let (w, h) = (size.width as usize, size.height as usize);
        let (cw, ch) = (w.div_ceil(2), h.div_ceil(2));
        // 10-bit codes in the high bits of little-endian words (P010).
        let word = |code: u16| (code << 6).to_le_bytes();
        Pictures {
            size,
            i420: [vec![126; w * h], vec![128; cw * ch], vec![128; cw * ch]],
            nv12: [vec![126; w * h], vec![128; 2 * cw * ch]],
            p010: [
                word(502).repeat(w * h),
                [word(512), word(512)].concat().repeat(cw * ch),
            ],
            rgba: [64, 64, 64, 128].repeat(w * h),
            lut: Arc::new(Lut3d {
                size: 2,
                domain: [[0.0; 3], [1.0; 3]],
                table: (0..8)
                    .map(|i| [0, 1, 2].map(|k| ((i >> k) & 1) as f32))
                    .collect(),
            }),
            matte: Arc::new(MattePicture {
                size,
                luma: (0..h)
                    .flat_map(|_| (0..w).map(|x| (x * 255 / w.max(1)) as u8))
                    .collect(),
                range: Range::Full,
            }),
            straight: None,
        }
    }

    fn frame(&self, format: PixelFormat) -> SourceFrame<'_> {
        let w = self.size.width as usize;
        let cw = w.div_ceil(2);
        let (planes, strides): ([&[u8]; 3], [usize; 3]) = match format {
            PixelFormat::Nv12 => ([&self.nv12[0], &self.nv12[1], &[]], [w, 2 * cw, 0]),
            PixelFormat::P010 => ([&self.p010[0], &self.p010[1], &[]], [2 * w, 4 * cw, 0]),
            _ => ([&self.i420[0], &self.i420[1], &self.i420[2]], [w, cw, cw]),
        };
        SourceFrame {
            format,
            size: self.size,
            planes,
            strides,
            colour: ColourTags::BT709,
            hdr: None,
            rotation: Rotation::R0,
            pixel_aspect: Rational::from_int(1),
            display: None,
        }
    }
}

impl PictureProvider for Pictures {
    fn picture(&mut self, layer: &Layer) -> Result<Picture<'_>, LayerIssue> {
        if let (ItemKind::Image, Some(texture)) = (layer.kind, &self.straight) {
            return Ok(Picture::Texture(TexturePicture {
                texture,
                size: self.size,
                display: self.size,
                colour: RgbaColour::Rec709Encoded,
                premultiplied: false,
            }));
        }
        if layer.kind == ItemKind::Image {
            return Ok(Picture::Rgba(RgbaPicture {
                size: self.size,
                data: &self.rgba,
                colour: RgbaColour::Rec709Encoded,
                display: self.size,
            }));
        }
        let asset = layer.source.as_ref().map(|s| s.asset.as_str());
        let format = FORMATS
            .iter()
            .find(|(name, _)| Some(*name) == asset)
            .map_or(PixelFormat::I420, |(_, f)| *f);
        Ok(Picture::Yuv(self.frame(format)))
    }

    /// A blended clip's pair (6D Decision 26): the picture twice, mixed half and half.
    fn frame_pair(&mut self, layer: &Layer) -> Result<FramePair<'_>, LayerIssue> {
        let p = self.picture(layer)?;
        Ok(FramePair { a: p, b: p, w: 0.5 })
    }

    fn lut(&mut self, _asset: &str) -> Result<Arc<Lut3d>, LayerIssue> {
        Ok(self.lut.clone())
    }

    fn matte(&mut self, _: &Layer, _: &MaskPlan) -> Result<Arc<MattePicture>, LayerIssue> {
        Ok(self.matte.clone())
    }
}

/// A full-frame clip layer of `asset`.
fn layer(n: usize, asset: &str, blend: Value, opacity: f64, transition: Option<Value>) -> Value {
    let mut l = json!({
        "item": format!("c{n}"),
        "kind": "clip",
        "track": format!("V{n}"),
        "local": "0",
        "source": { "asset": asset, "time": "0" },
        "transform": { "position": [0, 0], "scale": [1, 1], "rotation": 0, "anchor": [0.5, 0.5] },
        "crop": { "left": 0, "right": 0, "top": 0, "bottom": 0 },
        "opacity": opacity,
        "blend": blend,
    });
    if let Some(t) = transition {
        l["transition"] = t;
    }
    l
}

fn plan(size: Size, layers: Vec<Value>) -> FramePlan {
    serde_json::from_value(json!({
        "timeline": "warm",
        "t": "0",
        "resolution": { "width": size.width, "height": size.height },
        "layers": layers,
    }))
    .expect("the warm plans are well formed")
}

/// Every plan the warm renders: each layout alone (ingest, mip, the fused normal layer,
/// output); each blend mode over a base (the shader modes: the layer pass to a scratch target
/// and `blend.wgsl` for them); a transition between two clips (its closing mix, `fs_mix`); an
/// image (the RGBA ingest) with every effect stage (`colorAdjust`, `lut`, `blur`'s two
/// passes), then masked too (the matte stage: its alpha, choke and apply passes); an adjustment
/// layer (its effect on the accumulation, `adjust.wgsl`), then masked with a wide feather
/// (`fs_adjust_masked`; the single-value box of the alpha's mip); a nested group (its target
/// sampled by the layer pass); a blended clip (its frames' mix, `blend_frames.wgsl`).
fn plans(size: Size) -> Vec<FramePlan> {
    let plan = |layers| plan(size, layers);
    let mut out: Vec<FramePlan> = FORMATS
        .iter()
        .map(|(asset, _)| plan(vec![layer(1, asset, json!("normal"), 1.0, None)]))
        .collect();
    let base = layer(1, "i420", json!("normal"), 1.0, None);
    for mode in blend::MODES {
        out.push(plan(vec![
            base.clone(),
            layer(2, "i420", json!(mode), 0.5, None),
        ]));
    }
    let side = |role: &str| json!({ "id": "t1", "kind": "dissolve", "curve": "linear", "progress": 0.5, "role": role });
    out.push(plan(vec![
        layer(1, "i420", json!("normal"), 1.0, Some(side("out"))),
        layer(2, "nv12", json!("normal"), 1.0, Some(side("in"))),
    ]));
    let effects = json!([
        { "id": "fx1", "kind": "colorAdjust", "params": { "exposure": 0.5, "saturation": 0.8 } },
        { "id": "fx2", "kind": "lut", "params": { "asset": { "asset": "lut" }, "intensity": 0.9 } },
        { "id": "fx3", "kind": "blur", "params": { "radius": 2.0 } },
    ]);
    let mask =
        json!({ "matte": "matte", "feather": 3.0, "choke": 1.0, "invert": false, "time": "0" });
    let mut image = layer(2, "rgba", json!("normal"), 1.0, None);
    image["kind"] = json!("image");
    image["effects"] = effects.clone();
    out.push(plan(vec![base.clone(), image.clone()]));
    image["mask"] = mask.clone();
    out.push(plan(vec![base.clone(), image]));
    let mut adjustment = layer(2, "i420", json!("normal"), 0.8, None);
    adjustment["kind"] = json!("adjustment");
    adjustment["effects"] = effects;
    if let Some(o) = adjustment.as_object_mut() {
        o.remove("source");
    }
    out.push(plan(vec![base.clone(), adjustment.clone()]));
    // A feather wide enough to run on the alpha's box mip (the single-value box).
    let mut wide = mask;
    wide["feather"] = json!(400.0);
    adjustment["mask"] = wide;
    out.push(plan(vec![base.clone(), adjustment]));
    let mut nested = layer(2, "i420", json!("normal"), 1.0, None);
    nested["kind"] = json!("nested");
    if let Some(o) = nested.as_object_mut() {
        o.remove("source");
    }
    nested["nested"] = json!({
        "timeline": "warm-nested",
        "time": "0",
        "resolution": { "width": size.width, "height": size.height },
    });
    nested["children"] = json!([layer(3, "nv12", json!("normal"), 1.0, None)]);
    out.push(plan(vec![base.clone(), nested]));
    let mut blended = layer(2, "i420", json!("normal"), 1.0, None);
    blended["frameBlend"] = json!("blend");
    out.push(plan(vec![base, blended]));
    out
}

impl Compositor {
    /// Renders and scales the synthetic set above; the number of pipelines built so far. The
    /// GPU's errors as [`Compositor::render`] maps them.
    pub fn warm(&mut self, gpu: &Gpu) -> Result<usize, CoreError> {
        for size in SRCS {
            let mut pictures = Pictures::new(size);
            for p in plans(size) {
                for out in OUTS {
                    self.render(gpu, &p, &mut pictures, out)?;
                }
            }
            for (_, format) in FORMATS {
                let src = pictures.frame(format);
                for out in SCALED {
                    self.scale_nv12(gpu, &src, out)?;
                    self.scale_rgba8(gpu, &src, out)?;
                }
            }
        }
        Ok(self.pipelines_created())
    }

    /// The browser's warm (6F Task 9): every plan above at the small source size, read back and
    /// drawn onto a texture of `canvas` (the canvas's format: its output pass) through the async
    /// driver, then an image layer from a straight-alpha texture (a Lottie frame's ingest); the
    /// number of pipelines built so far. No scales: the browser makes none. Awaited, never
    /// blocked on (a blocked worker never sees WebGPU's promises).
    pub async fn warm_web(
        &mut self,
        gpu: &Gpu,
        canvas: wgpu::TextureFormat,
    ) -> Result<usize, CoreError> {
        let size = SRCS[0];
        let mut pictures = Pictures::new(size);
        let outs = &OUTS[..2];
        let targets: Vec<wgpu::Texture> = outs.iter().map(|&o| surface(gpu, o, canvas)).collect();
        let plans = plans(size);
        let mut image = layer(2, "rgba", json!("normal"), 1.0, None);
        image["kind"] = json!("image");
        let straight = plan(size, vec![image]);
        for p in &plans {
            for (&out, target) in outs.iter().zip(&targets) {
                self.render_async(gpu, p, &mut pictures, out, Start::OpaqueBlack)
                    .await?;
                self.render_onto(gpu, p, &mut pictures, target).await?;
            }
        }
        pictures.straight = Some(texture_of(gpu, size, &pictures.rgba));
        for target in &targets {
            self.render_onto(gpu, &straight, &mut pictures, target)
                .await?;
        }
        Ok(self.pipelines_created())
    }
}

/// A texture of `format` and `size` standing in for a canvas's surface.
fn surface(gpu: &Gpu, size: Size, format: wgpu::TextureFormat) -> wgpu::Texture {
    gpu.device().create_texture(&wgpu::TextureDescriptor {
        label: Some("warm canvas"),
        size: wgpu::Extent3d {
            width: size.width,
            height: size.height,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
        view_formats: &[],
    })
}

/// An `rgba8unorm` texture of `size` holding `data` (a Lottie frame's upload, `lottie/upload.ts`).
fn texture_of(gpu: &Gpu, size: Size, data: &[u8]) -> wgpu::Texture {
    let extent = wgpu::Extent3d {
        width: size.width,
        height: size.height,
        depth_or_array_layers: 1,
    };
    let t = gpu.device().create_texture(&wgpu::TextureDescriptor {
        label: Some("warm straight picture"),
        size: extent,
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::Rgba8Unorm,
        usage: wgpu::TextureUsages::COPY_DST | wgpu::TextureUsages::TEXTURE_BINDING,
        view_formats: &[],
    });
    gpu.queue().write_texture(
        t.as_image_copy(),
        data,
        wgpu::TexelCopyBufferLayout {
            offset: 0,
            bytes_per_row: Some(4 * size.width),
            rows_per_image: Some(size.height),
        },
        extent,
    );
    t
}
