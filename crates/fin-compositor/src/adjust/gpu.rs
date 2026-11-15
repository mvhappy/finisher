//! Adjustment layers on the GPU (6D Decision 10, [`crate::adjust`]): the effect chain runs on
//! the current accumulation target as its input (the stage passes only read it, so it is the
//! copy below the layer), then `adjust.wgsl` mixes the result with the accumulation into the
//! other ping-pong target by the layer's weight (times its mask's weight, which a matte stage
//! writes from the same accumulation first: `fs_adjust_masked`).

use fin_core::CoreError;

use crate::adjust::Adjustment;
use crate::gpu::{Compositor, Stage, bind, pass, uniform, view};
use crate::gpu_pass::Frame;

impl Compositor {
    /// The chain's pass targets go back to the pool once the mix is recorded.
    pub(crate) fn adjust(&mut self, f: &mut Frame<'_>, a: &Adjustment) -> Result<(), CoreError> {
        let mark = self.pool.mark();
        let done = self.adjust_once(f, a);
        self.pool.release_since(mark);
        done
    }

    fn adjust_once(&mut self, f: &mut Frame<'_>, a: &Adjustment) -> Result<(), CoreError> {
        let below = f.acc[f.cur].clone();
        let mask = match &a.mask {
            Some(m) => Some(self.run_stages(f, below.clone(), m)?.0),
            None => None,
        };
        let (adjusted, delta) = self.run_stages(f, below, &a.chain)?;
        let device = f.gpu.device();
        let stage = if mask.is_some() {
            Stage::AdjustMasked
        } else {
            Stage::Adjust
        };
        let p = self.pipelines.get(device, stage);
        let sampled = if delta > 0 { 1.0 } else { 0.0 };
        let ub = uniform(f.gpu, &[a.weight, sampled, 0.0, 0.0]);
        let (bv, av) = (view(&f.acc[f.cur]), view(&adjusted));
        let mv = mask.as_ref().map(view);
        let mut res = vec![
            ub.as_entire_binding(),
            wgpu::BindingResource::TextureView(&bv),
            wgpu::BindingResource::TextureView(&av),
            wgpu::BindingResource::Sampler(&self.sampler),
        ];
        if let Some(mv) = &mv {
            res.push(wgpu::BindingResource::TextureView(mv));
        }
        let g = bind(device, &p, res);
        let next = 1 - f.cur;
        pass(
            &mut f.enc,
            &f.acc[next],
            wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
            &p,
            &g,
            None,
        );
        f.cur = next;
        Ok(())
    }
}
