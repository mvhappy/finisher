//! Scratch targets in source space (6D Decision 5): a layer with stages is ingested and boxed
//! down to its processed level `ℓ`, each stage pass then renders the picture into a fresh
//! premultiplied `rgba16float` target of the same size from the texture pool, and the result
//! gets its own box chain for the layer pass. The pool recycles the targets when the frame
//! ends, so a steady sequence of frames allocates nothing after its first.

use crate::gpu::Compositor;
use crate::gpu_pass::{Frame, bind, bind_from, pass, uniform, view};
use crate::ingest::level_key;
use crate::pipelines::Stage;
use crate::stages::StageChain;

impl Compositor {
    /// A scratch picture of `width × height` texels (premultiplied `rgba16float`, rendered to
    /// and sampled), from the pool.
    pub(crate) fn scratch(
        &mut self,
        device: &wgpu::Device,
        width: u32,
        height: u32,
    ) -> wgpu::Texture {
        self.pool.acquire(device, level_key(width, height))
    }

    /// Levels `1…` of `levels` from level 0, each the exact 2×2 box of the one above
    /// (`mip.wgsl`).
    pub(crate) fn box_levels(&mut self, f: &mut Frame<'_>, levels: &[wgpu::Texture]) {
        let device = f.gpu.device();
        for k in 1..levels.len() {
            let pm = self.pipelines.get(device, Stage::Mip);
            let above = view(&levels[k - 1]);
            let g = bind(
                device,
                &pm,
                vec![wgpu::BindingResource::TextureView(&above)],
            );
            pass(
                &mut f.enc,
                &levels[k],
                wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
                &pm,
                &g,
                None,
            );
        }
    }

    /// `input` (the processed level) through every pass of `chain`, each into a new scratch
    /// target of its size (the stage ABI of [`crate::stages`]: uniforms at binding 0, padded
    /// to whole `vec4f`s, the picture at binding 1); the processed picture.
    pub(crate) fn run_stages(
        &mut self,
        f: &mut Frame<'_>,
        input: wgpu::Texture,
        chain: &StageChain,
    ) -> wgpu::Texture {
        let device = f.gpu.device();
        let (w, h) = (input.width(), input.height());
        let mut cur = input;
        for p in chain.stages.iter().flat_map(|s| &s.passes) {
            let pl = self.pipelines.get(device, Stage::Effect(p.shader));
            let target = self.scratch(device, w, h);
            let iv = view(&cur);
            let g = if p.uniforms.is_empty() {
                bind_from(
                    device,
                    &pl,
                    1,
                    vec![wgpu::BindingResource::TextureView(&iv)],
                )
            } else {
                let mut u = p.uniforms.clone();
                u.resize(u.len().div_ceil(4) * 4, 0.0);
                let ub = uniform(f.gpu, &u);
                bind(
                    device,
                    &pl,
                    vec![
                        ub.as_entire_binding(),
                        wgpu::BindingResource::TextureView(&iv),
                    ],
                )
            };
            pass(
                &mut f.enc,
                &target,
                wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
                &pl,
                &g,
                None,
            );
            cur = target;
        }
        cur
    }
}
