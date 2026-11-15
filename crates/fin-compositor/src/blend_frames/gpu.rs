//! Frame blending on the GPU (6D Decision 26, [`crate::blend_frames`]): each frame of a blended
//! pair is ingested into its own pooled `rgba16float` target, and `blend_frames.wgsl` mixes the
//! two into the draw's level 0. One frame alone is ingested straight into level 0, as before.
//! The two ingested frames are the draw's intermediates (back to the pool with its other
//! targets); the second frame's upload stays out until the frame ends, as the first's.

use fin_core::CoreError;

use crate::gpu::{Compositor, Stage, bind, pass, uniform, view};
use crate::gpu_pass::Frame;
use crate::picture::FramePair;

/// `blend_frames.wgsl`'s uniform block: the weight, padded to a `vec4f`.
fn uniforms(w: f32) -> [f32; 4] {
    [w, 0.0, 0.0, 0.0]
}

impl Compositor {
    /// `pair` into `level0`: its one frame ingested, or its two frames ingested and mixed.
    pub(crate) fn ingest_pair(
        &mut self,
        f: &mut Frame<'_>,
        pair: &FramePair,
        level0: &wgpu::Texture,
    ) -> Result<(), CoreError> {
        if !pair.blends() {
            return self.ingest(f, &pair.a, level0);
        }
        let device = f.gpu.device();
        let (w, h) = (level0.width(), level0.height());
        let a = self.scratch(device, w, h)?;
        let b = self.scratch(device, w, h)?;
        self.ingest(f, &pair.a, &a)?;
        self.ingest(f, &pair.b, &b)?;
        let p = self.pipelines.get(device, Stage::BlendFrames);
        let ub = uniform(f.gpu, &uniforms(pair.w));
        let (av, bv) = (view(&a), view(&b));
        let g = bind(
            device,
            &p,
            vec![
                ub.as_entire_binding(),
                wgpu::BindingResource::TextureView(&av),
                wgpu::BindingResource::TextureView(&bv),
            ],
        );
        pass(
            &mut f.enc,
            level0,
            wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
            &p,
            &g,
            None,
        );
        Ok(())
    }
}
