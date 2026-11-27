//! The wgpu compositor's pass helpers (spec §5.1): uniform buffers, views, bind groups, one
//! full-target draw, the texture-limit error, and the per-frame state the layer passes share.

use fin_core::{CoreError, Resolution};
use fin_media::Size;
use serde_json::json;

use crate::device::Gpu;
use crate::pool::Key;

pub(crate) const ACC: wgpu::TextureFormat = wgpu::TextureFormat::Rgba16Float;
pub(crate) const OUT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8Unorm;
pub(crate) fn floats(v: &[f32]) -> Vec<u8> {
    v.iter().flat_map(|f| f.to_ne_bytes()).collect()
}

/// A uniform buffer holding `v` (written through the queue: `create_buffer_init` maps at
/// creation, which panics on a lost device).
pub(crate) fn uniform(gpu: &Gpu, v: &[f32]) -> wgpu::Buffer {
    let bytes = floats(v);
    let b = gpu.device().create_buffer(&wgpu::BufferDescriptor {
        label: Some("fin-compositor uniforms"),
        size: bytes.len() as u64,
        usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    });
    gpu.queue().write_buffer(&b, 0, &bytes);
    b
}

pub(crate) fn view(t: &wgpu::Texture) -> wgpu::TextureView {
    t.create_view(&wgpu::TextureViewDescriptor::default())
}

/// A bind group of `resources` at bindings `first`, `first + 1`, …
pub(crate) fn bind_from(
    device: &wgpu::Device,
    pipeline: &wgpu::RenderPipeline,
    first: u32,
    resources: Vec<wgpu::BindingResource<'_>>,
) -> wgpu::BindGroup {
    let entries: Vec<wgpu::BindGroupEntry<'_>> = resources
        .into_iter()
        .enumerate()
        .map(|(i, resource)| wgpu::BindGroupEntry {
            binding: first + i as u32,
            resource,
        })
        .collect();
    device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: None,
        layout: &pipeline.get_bind_group_layout(0),
        entries: &entries,
    })
}

pub(crate) fn bind(
    device: &wgpu::Device,
    pipeline: &wgpu::RenderPipeline,
    resources: Vec<wgpu::BindingResource<'_>>,
) -> wgpu::BindGroup {
    bind_from(device, pipeline, 0, resources)
}

/// One full-target draw (limited to `scissor`, `[x, y, w, h]`, when given).
pub(crate) fn pass(
    enc: &mut wgpu::CommandEncoder,
    target: &wgpu::Texture,
    load: wgpu::LoadOp<wgpu::Color>,
    pipeline: &wgpu::RenderPipeline,
    group: &wgpu::BindGroup,
    scissor: Option<[u32; 4]>,
) {
    let v = view(target);
    let mut rp = enc.begin_render_pass(&wgpu::RenderPassDescriptor {
        label: None,
        color_attachments: &[Some(wgpu::RenderPassColorAttachment {
            view: &v,
            depth_slice: None,
            resolve_target: None,
            ops: wgpu::Operations {
                load,
                store: wgpu::StoreOp::Store,
            },
        })],
        depth_stencil_attachment: None,
        timestamp_writes: None,
        occlusion_query_set: None,
        multiview_mask: None,
    });
    rp.set_pipeline(pipeline);
    rp.set_bind_group(0, group, &[]);
    if let Some([x, y, w, h]) = scissor {
        rp.set_scissor_rect(x, y, w, h);
    }
    rp.draw(0..3, 0..1);
}

/// Clears `target` to `colour`.
pub(crate) fn clear(enc: &mut wgpu::CommandEncoder, target: &wgpu::Texture, colour: wgpu::Color) {
    let v = view(target);
    enc.begin_render_pass(&wgpu::RenderPassDescriptor {
        label: Some("clear"),
        color_attachments: &[Some(wgpu::RenderPassColorAttachment {
            view: &v,
            depth_slice: None,
            resolve_target: None,
            ops: wgpu::Operations {
                load: wgpu::LoadOp::Clear(colour),
                store: wgpu::StoreOp::Store,
            },
        })],
        depth_stencil_attachment: None,
        timestamp_writes: None,
        occlusion_query_set: None,
        multiview_mask: None,
    });
}

pub(crate) fn too_large(what: &str, size: Size, max: u32) -> CoreError {
    CoreError::new(
        "MEDIA_LIMIT",
        format!("the {what} is larger than the GPU's {max}-pixel texture limit"),
    )
    .with_details(json!({ "limit": "gpuTexture", "what": what, "width": size.width, "height": size.height, "max": max }))
}

/// The per-frame state the layer passes share: the current accumulation (the frame's or the
/// innermost open group's), its frame and size.
pub(crate) struct Frame<'a> {
    pub(crate) gpu: &'a Gpu,
    pub(crate) enc: wgpu::CommandEncoder,
    pub(crate) acc: [wgpu::Texture; 2],
    pub(crate) cur: usize,
    /// The open transition's upper accumulation (a ping-pong pair and its current target).
    pub(crate) upper: Option<([wgpu::Texture; 2], usize)>,
    pub(crate) acc_key: Key,
    pub(crate) resolution: Resolution,
    pub(crate) out: Size,
    /// The levels below the innermost open group (6D Decision 11): an explicit stack.
    pub(crate) parents: Vec<Parent>,
    /// The frame's track matte composites (arch D47), kept until the frame ends.
    pub(crate) mattes: Vec<(crate::MatteKey, wgpu::Texture)>,
}

/// What a group keeps of its parent's level while it is open (`group/gpu.rs`).
pub(crate) struct Parent {
    pub(crate) acc: [wgpu::Texture; 2],
    pub(crate) cur: usize,
    pub(crate) upper: Option<([wgpu::Texture; 2], usize)>,
    pub(crate) acc_key: Key,
    pub(crate) resolution: Resolution,
    pub(crate) out: Size,
}
