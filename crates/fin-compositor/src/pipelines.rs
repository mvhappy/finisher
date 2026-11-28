//! The render pipelines of the wgpu compositor (spec §5.1): one per (stage, blend mode), made
//! on first use from the shader modules built at start (a layer stage's module on first use,
//! keyed by its name; its pipeline by module and entry). Every module is `common.wgsl` followed
//! by its body; the ingest modules also carry `tonemap.wgsl` (the colour conversion, spec
//! §10.1) and, for video, their layout's fetch prefix.

use std::collections::HashMap;

use crate::blend;
use crate::gpu::{ACC, OUT};
use crate::ingest;
use crate::scale::gpu as scale;
use crate::stages::StageShader;
use crate::surface::BGRA;

const COMMON: &str = include_str!("shaders/common.wgsl");

/// A single-value pass target (a mask's alpha, choke and feather).
pub(crate) const SINGLE: wgpu::TextureFormat = wgpu::TextureFormat::R16Float;

/// A pipeline's identity: one per (stage, blend mode); every target format is fixed by stage.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Stage {
    /// Ingest of I420 (`IngestNv12`, `IngestP010`: of the platform decoders' layouts).
    Ingest,
    IngestNv12,
    IngestP010,
    /// Ingest of a premultiplied RGBA8 picture (`rgba_ingest.wgsl`).
    IngestRgba,
    /// Ingest of a straight-alpha RGBA8 texture picture, premultiplied in the shader
    /// (`rgba_ingest.wgsl`'s `fs_straight`, 6F Task 9).
    IngestStraight,
    /// A blended clip's mix of its two ingested frames (`blend_frames.wgsl`, 6D Decision 26).
    BlendFrames,
    Mip,
    /// The layer pass, fused with the blend of mode `Some(index)`, or to a scratch target.
    Layer(Option<u32>),
    /// `blend.wgsl` for mode `index` (`blend::index`).
    Blend(u32),
    /// A transition's closing mix of its two composites (`blend.wgsl`'s `fs_mix`,
    /// `transition.rs`).
    Mix,
    Output,
    /// The same output pass onto a `bgra8unorm` canvas (6F Decision 5, `surface.rs`): the
    /// values `Output` writes, stored blue first.
    OutputBgra,
    /// An adjustment layer's mix of its adjusted copy into the accumulation (`adjust.wgsl`,
    /// 6D Decision 10).
    Adjust,
    /// The same mix weighted by the layer's mask (`fs_adjust_masked`, 6D Task 16).
    AdjustMasked,
    /// Proxies and thumbnails (`scale.wgsl`): bilinear from one box level, then NV12's planes.
    Scale,
    Luma,
    Chroma,
    /// A frame feed's quantised `rgb8` and `gray8` of the scaled picture (`scale.wgsl`'s
    /// `fs_feed_rgb`, `fs_feed_gray`; 6B-2 Task 15).
    FeedRgb,
    FeedGray,
    /// A layer stage's pass (6D Decision 5): its WGSL module and entry
    /// ([`crate::stages::StageShader`]), writing the processed `rgba16float` picture.
    Effect(StageShader),
    /// The same pass writing a single value (`r16float`, [`crate::stages::PassFormat::Single`]).
    EffectSingle(StageShader),
    /// The 2×2 box into a single-value target (a mask's large feather).
    MipSingle,
}

pub(crate) struct Pipelines {
    /// By `ingest::SHADERS` index.
    ingest: [wgpu::ShaderModule; 3],
    rgba: wgpu::ShaderModule,
    mip: wgpu::ShaderModule,
    layer: wgpu::ShaderModule,
    blend: wgpu::ShaderModule,
    adjust: wgpu::ShaderModule,
    blend_frames: wgpu::ShaderModule,
    scale: wgpu::ShaderModule,
    /// Stage modules by name with their source, made on first use (each stage task adds only
    /// its own module).
    stages: HashMap<&'static str, (&'static str, wgpu::ShaderModule)>,
    pub(crate) map: HashMap<Stage, wgpu::RenderPipeline>,
    pub(crate) created: usize,
}

fn module(device: &wgpu::Device, label: &str, body: &str) -> wgpu::ShaderModule {
    device.create_shader_module(wgpu::ShaderModuleDescriptor {
        label: Some(label),
        source: wgpu::ShaderSource::Wgsl(format!("{COMMON}\n{body}").into()),
    })
}

impl Pipelines {
    pub(crate) fn new(device: &wgpu::Device) -> Pipelines {
        Pipelines {
            ingest: ingest::SHADERS.map(|(l, fetch)| {
                module(device, l, &[ingest::TONEMAP, fetch, ingest::BODY].concat())
            }),
            rgba: module(
                device,
                "ingest rgba",
                &[ingest::TONEMAP, include_str!("shaders/rgba_ingest.wgsl")].concat(),
            ),
            mip: module(device, "mip", include_str!("shaders/mip.wgsl")),
            layer: module(device, "layer", include_str!("shaders/layer.wgsl")),
            blend: module(device, "blend", include_str!("shaders/blend.wgsl")),
            adjust: module(device, "adjust", include_str!("shaders/adjust.wgsl")),
            blend_frames: module(
                device,
                "blend frames",
                include_str!("shaders/blend_frames.wgsl"),
            ),
            scale: module(device, "scale", include_str!("shaders/scale.wgsl")),
            stages: HashMap::new(),
            map: HashMap::new(),
            created: 0,
        }
    }

    pub(crate) fn get(&mut self, device: &wgpu::Device, stage: Stage) -> wgpu::RenderPipeline {
        if let Some(p) = self.map.get(&stage) {
            return p.clone();
        }
        let (module, entry, format, blend, constants): (_, _, _, _, &[(&str, f64)]) = match stage {
            Stage::Ingest | Stage::IngestNv12 | Stage::IngestP010 => {
                let m = &self.ingest[ingest::shader_index(stage)];
                (m, "fs_main", ACC, None, &[])
            }
            Stage::IngestRgba => (&self.rgba, "fs_main", ACC, None, &[]),
            Stage::IngestStraight => (&self.rgba, "fs_straight", ACC, None, &[]),
            Stage::BlendFrames => (&self.blend_frames, "fs_blend_frames", ACC, None, &[]),
            Stage::Mip => (&self.mip, "fs_main", ACC, None, &[]),
            Stage::MipSingle => (&self.mip, "fs_main", SINGLE, None, &[]),
            Stage::Layer(fused) => (
                &self.layer,
                "fs_main",
                ACC,
                fused.and_then(|m| blend::fused(blend::MODES[m as usize])),
                &[],
            ),
            Stage::Blend(m) => (
                &self.blend,
                "fs_blend",
                ACC,
                None,
                &[("MODE", f64::from(m))],
            ),
            Stage::Output => (&self.blend, "fs_output", OUT, None, &[]),
            Stage::OutputBgra => (&self.blend, "fs_output", BGRA, None, &[]),
            Stage::Mix => (&self.blend, "fs_mix", ACC, None, &[]),
            Stage::Adjust => (&self.adjust, "fs_adjust", ACC, None, &[]),
            Stage::AdjustMasked => (&self.adjust, "fs_adjust_masked", ACC, None, &[]),
            Stage::Scale => (&self.scale, "fs_scale", scale::SCALED, None, &[]),
            Stage::Luma => (&self.scale, "fs_luma", scale::LUMA, None, &[]),
            Stage::Chroma => (&self.scale, "fs_chroma", scale::CHROMA, None, &[]),
            Stage::FeedRgb => (&self.scale, "fs_feed_rgb", scale::FEED_RGB, None, &[]),
            Stage::FeedGray => (&self.scale, "fs_feed_gray", scale::LUMA, None, &[]),
            Stage::Effect(s) | Stage::EffectSingle(s) => {
                let (source, m) = self
                    .stages
                    .entry(s.module)
                    .or_insert_with(|| (s.source, module(device, s.module, s.source)));
                debug_assert!(
                    *source == s.source,
                    "two stage shader modules are named {:?}",
                    s.module
                );
                let format = if matches!(stage, Stage::EffectSingle(_)) {
                    SINGLE
                } else {
                    ACC
                };
                (&*m, s.entry, format, None, &[])
            }
        };
        let p = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some(entry),
            layout: None,
            vertex: wgpu::VertexState {
                module,
                entry_point: Some("vs_main"),
                buffers: &[],
                compilation_options: Default::default(),
            },
            primitive: wgpu::PrimitiveState::default(),
            depth_stencil: None,
            multisample: wgpu::MultisampleState::default(),
            fragment: Some(wgpu::FragmentState {
                module,
                entry_point: Some(entry),
                targets: &[Some(wgpu::ColorTargetState {
                    format,
                    blend,
                    write_mask: wgpu::ColorWrites::ALL,
                })],
                compilation_options: wgpu::PipelineCompilationOptions {
                    constants,
                    ..Default::default()
                },
            }),
            multiview_mask: None,
            cache: None,
        });
        self.created += 1;
        self.map.insert(stage, p.clone());
        p
    }
}
